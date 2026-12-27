use crate::cache;
use crate::config::{self, AppConfig, YtCookiesBrowser};
use crate::tools::ytdlp_browsers;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

const YTDLP_HISTORY_FILE: &str = "ytdlp-history.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaLinkKind {
    YouTube,
    YouTubeMusic,
}

/// Detects whether a pasted string is a YouTube or YouTube Music URL.
pub fn detect_media_link_kind(input: &str) -> Option<MediaLinkKind> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.contains(' ') {
        return None;
    }
    let with_scheme = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else if trimmed.starts_with("youtube.com/")
        || trimmed.starts_with("www.youtube.com/")
        || trimmed.starts_with("m.youtube.com/")
        || trimmed.starts_with("music.youtube.com/")
        || trimmed.starts_with("youtu.be/")
    {
        format!("https://{trimmed}")
    } else {
        return None;
    };
    let parsed = reqwest::Url::parse(&with_scheme).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    if host == "music.youtube.com" {
        return Some(MediaLinkKind::YouTubeMusic);
    }
    if host == "youtube.com"
        || host == "www.youtube.com"
        || host == "m.youtube.com"
        || host == "youtu.be"
        || host == "youtube-nocookie.com"
        || host == "www.youtube-nocookie.com"
    {
        return Some(MediaLinkKind::YouTube);
    }
    None
}

/// Extracts a stable media ID for deduplication (YouTube 11-char ID or canonical URL hash).
pub fn extract_media_id(url: &str) -> String {
    let trimmed = url.trim();
    let with_scheme = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };
    if let Ok(parsed) = reqwest::Url::parse(&with_scheme) {
        let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
        let is_yt = host.contains("youtube.com")
            || host.contains("youtube-nocookie.com")
            || host == "youtu.be";
        if is_yt {
            if host == "youtu.be" {
                if let Some(seg) = parsed.path_segments().and_then(|mut s| s.next()) {
                    if !seg.is_empty() {
                        return format!("yt:{seg}");
                    }
                }
            }
            if let Some((_, v)) = parsed.query_pairs().find(|(k, v)| k == "v" && !v.is_empty()) {
                return format!("yt:{v}");
            }
            let segs: Vec<&str> = parsed.path_segments().map(|s| s.collect()).unwrap_or_default();
            if segs.len() >= 2 && matches!(segs[0], "shorts" | "embed" | "live" | "v") && !segs[1].is_empty() {
                return format!("yt:{}", segs[1]);
            }
        }
    }
    let h = cache::sha256_hex(trimmed.as_bytes());
    format!("url:{}", &h[..16])
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YtHistoryRecord {
    pub id: String,
    #[serde(default)]
    pub media_id: String,
    #[serde(default)]
    pub source_url: String,
    pub title: String,
    pub path: String,
    pub ext: String,
    pub is_audio: bool,
    pub byte_size: u64,
    pub duration_secs: Option<f64>,
    #[serde(default)]
    pub downloaded_at: u64,
    #[serde(default)]
    pub failed: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub audio_format: Option<String>,
    #[serde(default)]
    pub video_quality: Option<String>,
    #[serde(default)]
    pub video_container: Option<String>,
    #[serde(default)]
    pub log_tail: Vec<String>,
    #[serde(default)]
    pub probe: Option<YtMediaProbe>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YtMediaProbe {
    #[serde(default)]
    pub container: Option<String>,
    #[serde(default)]
    pub overall_bitrate_bps: Option<u64>,
    #[serde(default)]
    pub video_codec: Option<String>,
    #[serde(default)]
    pub video_profile: Option<String>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub fps: Option<f64>,
    #[serde(default)]
    pub pix_fmt: Option<String>,
    #[serde(default)]
    pub video_bitrate_bps: Option<u64>,
    #[serde(default)]
    pub audio_codec: Option<String>,
    #[serde(default)]
    pub audio_profile: Option<String>,
    #[serde(default)]
    pub sample_rate_hz: Option<u32>,
    #[serde(default)]
    pub channels: Option<u16>,
    #[serde(default)]
    pub bits_per_sample: Option<u16>,
    #[serde(default)]
    pub audio_bitrate_bps: Option<u64>,
}

pub fn history_path(override_root: Option<&str>) -> PathBuf {
    cache::app_data_root(override_root).join(YTDLP_HISTORY_FILE)
}

pub fn load_history(override_root: Option<&str>) -> Vec<YtFinishedItem> {
    let mut items: Vec<YtFinishedItem> = std::fs::read_to_string(history_path(override_root))
        .ok()
        .and_then(|raw| serde_json::from_str::<Vec<YtHistoryRecord>>(&raw).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|r| {
            let p = PathBuf::from(&r.path);
            let cover_bytes = if p.is_file() {
                load_cover_art_from_file(&p)
            } else {
                None
            };
            let media_id = if r.media_id.is_empty() {
                extract_media_id(&r.source_url)
            } else {
                r.media_id
            };
            YtFinishedItem {
                id: r.id,
                media_id,
                source_url: r.source_url,
                title: r.title,
                path: p,
                ext: r.ext,
                is_audio: r.is_audio,
                byte_size: r.byte_size,
                duration_secs: r.duration_secs,
                cover_bytes,
                failed: r.failed,
                error: r.error,
                audio_format: r.audio_format.as_deref().and_then(YtAudioFormat::from_cli),
                video_quality: r.video_quality.as_deref().and_then(YtVideoQuality::from_label_loose),
                video_container: r.video_container.as_deref().and_then(YtVideoContainer::from_cli),
                log_tail: r.log_tail,
                probe: r.probe,
            }
        })
        .collect();

    // Backfill any previously downloaded files in Audio / Video folders that aren't in history yet.
    let mut known_paths: std::collections::HashSet<String> = items
        .iter()
        .map(|it| it.path.to_string_lossy().to_lowercase())
        .collect();
    let mut discovered: Vec<(std::time::SystemTime, YtFinishedItem)> = Vec::new();
    for (mode, is_audio) in [(YtMode::Audio, true), (YtMode::Video, false)] {
        let dir = ytdlp_output_dir(mode, override_root);
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let key = path.to_string_lossy().to_lowercase();
            if known_paths.contains(&key) {
                continue;
            }
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let valid_ext = if is_audio {
                matches!(ext.as_str(), "mp3" | "m4a" | "wav" | "flac" | "opus" | "ogg" | "aac")
            } else {
                matches!(ext.as_str(), "mp4" | "mkv" | "webm" | "mov")
            };
            if !valid_ext {
                continue;
            }
            let meta = entry.metadata().ok();
            let byte_size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
            let mtime = meta
                .and_then(|m| m.modified().ok())
                .unwrap_or(std::time::UNIX_EPOCH);
            let title = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Downloaded media")
                .to_string();
            let hash = cache::sha256_hex(key.as_bytes());
            let id = format!("disk_{}", &hash[..12]);
            let cover_bytes = load_cover_art_from_file(&path);
            let duration_secs = if is_audio {
                std::fs::read(&path)
                    .ok()
                    .and_then(|b| crate::tools::sfx::estimate_mp3_duration_ms(&b))
                    .map(|ms| ms as f64 / 1000.0)
            } else {
                None
            };
            known_paths.insert(key);
            discovered.push((
                mtime,
                YtFinishedItem {
                    id,
                    media_id: format!("disk:{}", &hash[..16]),
                    source_url: String::new(),
                    title,
                    path,
                    ext: ext.to_ascii_uppercase(),
                    is_audio,
                    byte_size,
                    duration_secs,
                    cover_bytes,
                    failed: false,
                    error: None,
                    audio_format: None,
                    video_quality: None,
                    video_container: None,
                    log_tail: Vec::new(),
                    probe: None,
                },
            ));
        }
    }
    discovered.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, it) in discovered {
        items.push(it);
    }
    if items.len() > 50 {
        items.truncate(50);
    }
    items
}

pub fn save_history(items: &[(YtFinishedItem, Option<rune::Image>)], override_root: Option<&str>) {
    let recs: Vec<YtHistoryRecord> = items
        .iter()
        .take(50)
        .map(|(it, _)| YtHistoryRecord {
            id: it.id.clone(),
            media_id: it.media_id.clone(),
            source_url: it.source_url.clone(),
            title: it.title.clone(),
            path: it.path.to_string_lossy().to_string(),
            ext: it.ext.clone(),
            is_audio: it.is_audio,
            byte_size: it.byte_size,
            duration_secs: it.duration_secs,
            downloaded_at: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
            failed: it.failed,
            error: it.error.clone(),
            audio_format: it.audio_format.map(|f| f.cli().to_string()),
            video_quality: it.video_quality.map(|q| q.label().to_lowercase()),
            video_container: it.video_container.map(|c| c.cli().to_string()),
            log_tail: it.log_tail.clone(),
            probe: it.probe.clone(),
        })
        .collect();
    let path = history_path(override_root);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(&recs) {
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, &json).is_ok() {
            if std::fs::rename(&tmp, &path).is_err() {
                let _ = std::fs::write(&path, &json);
                let _ = std::fs::remove_file(&tmp);
            }
        } else {
            let _ = std::fs::write(&path, &json);
        }
    }
}

const YTDLP_RELEASE_URL: &str =
    "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum YtMode {
    #[default]
    Audio,
    Video,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum YtAudioFormat {
    #[default]
    Mp3,
    M4a,
    Wav,
    Flac,
    Opus,
}

impl YtAudioFormat {
    pub const ALL: [Self; 5] = [Self::Mp3, Self::M4a, Self::Wav, Self::Flac, Self::Opus];

    pub fn label(self) -> &'static str {
        match self {
            Self::Mp3 => "MP3",
            Self::M4a => "M4A",
            Self::Wav => "WAV",
            Self::Flac => "FLAC",
            Self::Opus => "OPUS",
        }
    }

    pub fn cli(self) -> &'static str {
        match self {
            Self::Mp3 => "mp3",
            Self::M4a => "m4a",
            Self::Wav => "wav",
            Self::Flac => "flac",
            Self::Opus => "opus",
        }
    }

    pub fn supports_embedded_cover(self) -> bool {
        !matches!(self, Self::Wav)
    }

    pub fn from_cli(s: &str) -> Option<Self> {
        let low = s.trim().to_ascii_lowercase();
        Self::ALL.iter().copied().find(|f| f.cli() == low)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum YtVideoQuality {
    #[default]
    Best,
    Q2160,
    Q1440,
    Q1080,
    Q720,
    Q480,
}

impl YtVideoQuality {
    pub const ALL: [Self; 6] = [
        Self::Best,
        Self::Q2160,
        Self::Q1440,
        Self::Q1080,
        Self::Q720,
        Self::Q480,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Best => "Best",
            Self::Q2160 => "4K",
            Self::Q1440 => "1440p",
            Self::Q1080 => "1080p",
            Self::Q720 => "720p",
            Self::Q480 => "480p",
        }
    }

    pub fn from_label_loose(s: &str) -> Option<Self> {
        let low = s.trim().to_ascii_lowercase();
        Self::ALL
            .iter()
            .copied()
            .find(|q| q.label().to_ascii_lowercase() == low)
    }

    pub fn format_expr(self, prefer_mp4_compat: bool) -> &'static str {
        if prefer_mp4_compat {
            match self {
                Self::Best => "bv*[vcodec^=avc1]+ba[acodec^=mp4a]/bv*+ba/b",
                Self::Q2160 => "bv*[vcodec^=avc1][height<=2160]+ba[acodec^=mp4a]/bv*[height<=2160]+ba/b[height<=2160]/bv*+ba/b",
                Self::Q1440 => "bv*[vcodec^=avc1][height<=1440]+ba[acodec^=mp4a]/bv*[height<=1440]+ba/b[height<=1440]/bv*+ba/b",
                Self::Q1080 => "bv*[vcodec^=avc1][height<=1080]+ba[acodec^=mp4a]/bv*[height<=1080]+ba/b[height<=1080]/bv*+ba/b",
                Self::Q720 => "bv*[vcodec^=avc1][height<=720]+ba[acodec^=mp4a]/bv*[height<=720]+ba/b[height<=720]/bv*+ba/b",
                Self::Q480 => "bv*[vcodec^=avc1][height<=480]+ba[acodec^=mp4a]/bv*[height<=480]+ba/b[height<=480]/bv*+ba/b",
            }
        } else {
            match self {
                Self::Best => "bv*+ba/b",
                Self::Q2160 => "bv*[height<=2160]+ba/b[height<=2160]/bv*+ba/b",
                Self::Q1440 => "bv*[height<=1440]+ba/b[height<=1440]/bv*+ba/b",
                Self::Q1080 => "bv*[height<=1080]+ba/b[height<=1080]/bv*+ba/b",
                Self::Q720 => "bv*[height<=720]+ba/b[height<=720]/bv*+ba/b",
                Self::Q480 => "bv*[height<=480]+ba/b[height<=480]/bv*+ba/b",
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum YtVideoContainer {
    #[default]
    Mp4,
    Mkv,
    Webm,
}

impl YtVideoContainer {
    pub const ALL: [Self; 3] = [Self::Mp4, Self::Mkv, Self::Webm];

    pub fn label(self) -> &'static str {
        match self {
            Self::Mp4 => "MP4",
            Self::Mkv => "MKV",
            Self::Webm => "WebM",
        }
    }

    pub fn cli(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Mkv => "mkv",
            Self::Webm => "webm",
        }
    }

    pub fn from_cli(s: &str) -> Option<Self> {
        let low = s.trim().to_ascii_lowercase();
        Self::ALL.iter().copied().find(|c| c.cli() == low)
    }
}

#[derive(Debug, Clone)]
pub struct YtOptions {
    pub mode: YtMode,
    pub audio_format: YtAudioFormat,
    pub audio_quality: String,
    pub video_quality: YtVideoQuality,
    pub video_container: YtVideoContainer,
    pub prefer_mp4_compat: bool,
    pub cookies_browser: YtCookiesBrowser,
    pub cookies_profile: String,
    pub cookies_file: String,
    pub cookies_container: String,
    pub filename_template: String,
    pub embed_metadata: bool,
    pub embed_thumbnail: bool,
    pub write_subtitles: bool,
    pub sub_langs: String,
    pub split_chapters: bool,
    pub sponsorblock: String,
    pub no_playlist: bool,
    pub use_deno_js: bool,
    pub remote_ejs: bool,
    pub force_ipv4: bool,
    pub rate_limit: String,
    pub retries: u32,
    pub proxy: String,
    pub extra_args: String,
}

impl YtOptions {
    pub fn from_config(
        cfg: &AppConfig,
        mode: YtMode,
        audio_format: YtAudioFormat,
        video_quality: YtVideoQuality,
        video_container: YtVideoContainer,
    ) -> Self {
        let filename_template = if cfg.ytdlp_filename_template == "custom"
            && !cfg.ytdlp_custom_template.trim().is_empty()
        {
            cfg.ytdlp_custom_template.trim().to_string()
        } else {
            config::YT_FILENAME_PRESETS
                .iter()
                .find(|(k, _, _)| *k == cfg.ytdlp_filename_template)
                .map(|(_, _, tpl)| (*tpl).to_string())
                .unwrap_or_else(|| "%(title).120s.%(ext)s".into())
        };
        Self {
            mode,
            audio_format,
            audio_quality: cfg.ytdlp_audio_quality.clone(),
            video_quality,
            video_container,
            prefer_mp4_compat: cfg.ytdlp_prefer_mp4_compat,
            cookies_browser: cfg.ytdlp_cookies_browser,
            cookies_profile: cfg.ytdlp_cookies_profile.clone(),
            cookies_file: cfg.ytdlp_cookies_file.clone(),
            cookies_container: cfg.ytdlp_cookies_container.clone(),
            filename_template,
            embed_metadata: cfg.ytdlp_embed_metadata,
            embed_thumbnail: cfg.ytdlp_embed_thumbnail,
            write_subtitles: cfg.ytdlp_write_subtitles,
            sub_langs: cfg.ytdlp_sub_langs.clone(),
            split_chapters: cfg.ytdlp_split_chapters,
            sponsorblock: cfg.ytdlp_sponsorblock.clone(),
            no_playlist: cfg.ytdlp_no_playlist,
            use_deno_js: cfg.ytdlp_use_deno_js,
            remote_ejs: cfg.ytdlp_remote_ejs,
            force_ipv4: cfg.ytdlp_force_ipv4,
            rate_limit: cfg.ytdlp_rate_limit.clone(),
            retries: cfg.ytdlp_retries,
            proxy: cfg.ytdlp_proxy.clone(),
            extra_args: cfg.ytdlp_extra_args.clone(),
        }
    }
}

/// Safe quote-aware argument splitter for user extra yt-dlp arguments (no shell invoked).
pub fn parse_extra_args(input: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut in_token = false;

    for ch in input.chars() {
        match (quote, ch) {
            (Some(q), c) if c == q => {
                quote = None;
            }
            (Some(_), c) => {
                cur.push(c);
            }
            (None, '"' | '\'') => {
                quote = Some(ch);
                in_token = true;
            }
            (None, c) if c.is_whitespace() => {
                if in_token {
                    args.push(std::mem::take(&mut cur));
                    in_token = false;
                }
            }
            (None, c) => {
                cur.push(c);
                in_token = true;
            }
        }
    }
    if in_token {
        args.push(cur);
    }
    args
}

pub fn detect_deno() -> Option<String> {
    let shared = cache::shared_bin_dir().join(if cfg!(windows) { "deno.exe" } else { "deno" });
    if shared.is_file() {
        return Some(shared.to_string_lossy().to_string());
    }
    let mut c = std::process::Command::new("deno");
    c.arg("--version").stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c.status().ok().filter(|s| s.success()).map(|_| "deno".into())
}

/// Resolves a `YtCookiesBrowser` setting into a yt-dlp `--cookies-from-browser` value (for preview/display).
#[allow(dead_code)]
pub fn resolve_cookies_arg(browser: YtCookiesBrowser) -> Result<Option<String>, String> {
    if browser == YtCookiesBrowser::None {
        return Ok(None);
    }
    if browser == YtCookiesBrowser::CookiesFile {
        return Ok(None);
    }
    let profile = ytdlp_browsers::pick_profile(browser, "")?;
    let native = ytdlp_browsers::ytdlp_native_browser_name(browser).unwrap_or("firefox");
    Ok(Some(format!("{native}:{}", profile.profile_dir.display())))
}

/// Generates a concise, readable command preview string for `Settings → yt-dlp`.
pub fn build_preview_command(cfg: &AppConfig, mode: YtMode) -> String {
    let afmt = YtAudioFormat::from_cli(&cfg.ytdlp_default_audio_format).unwrap_or_default();
    let vq = YtVideoQuality::from_label_loose(&cfg.ytdlp_default_video_quality).unwrap_or_default();
    let vc = YtVideoContainer::from_cli(&cfg.ytdlp_default_video_container).unwrap_or_default();
    let opts = YtOptions::from_config(cfg, mode, afmt, vq, vc);
    let out_dir = ytdlp_output_dir_with_override(mode, cfg.override_root_opt(), Some(cfg.ytdlp_output_dir.as_str()));
    let cookie_args: Vec<String> = match cfg.ytdlp_cookies_browser {
        YtCookiesBrowser::None => Vec::new(),
        YtCookiesBrowser::CookiesFile => {
            if cfg.ytdlp_cookies_file.trim().is_empty() {
                vec!["--cookies".into(), "<cookies.txt>".into()]
            } else {
                vec!["--cookies".into(), cfg.ytdlp_cookies_file.trim().into()]
            }
        }
        b => vec!["--cookies".into(), format!("<temp export from {}>", b.label())],
    };
    let mut parts = vec!["yt-dlp".to_string()];
    parts.extend(cookie_args);
    let raw_args = build_ytdlp_args("https://...", &opts, &out_dir, None, &[], detect_deno().as_deref());
    // Skip verbose internal progress/print templates in the human-friendly preview.
    let mut i = 0;
    while i < raw_args.len() {
        let a = &raw_args[i];
        if matches!(
            a.as_str(),
            "--no-color" | "--newline" | "--no-quiet" | "--progress" | "--windows-filenames" | "--encoding"
        ) {
            if a == "--encoding" {
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if matches!(a.as_str(), "--progress-template" | "--print") {
            i += 2;
            continue;
        }
        if a.contains(' ') {
            parts.push(format!("\"{a}\""));
        } else {
            parts.push(a.clone());
        }
        i += 1;
    }
    parts.join(" ")
}

/// Strips verbose `See https://github.com/yt-dlp/...` wiki hints from bot-check messages.
fn strip_ytdlp_wiki_noise(s: &str) -> String {
    let mut out = s.to_string();
    for marker in [
        " See  https://github.com/yt-dlp/",
        " See https://github.com/yt-dlp/",
        " Also see  https://github.com/yt-dlp/",
        " Also see https://github.com/yt-dlp/",
    ] {
        if let Some(idx) = out.find(marker) {
            out.truncate(idx);
        }
    }
    out.trim().trim_end_matches('.').trim().to_string()
}

pub fn is_cookie_or_auth_error(msg: &str) -> bool {
    let low = msg.to_ascii_lowercase();
    low.contains("sign in to confirm")
        || low.contains("not a bot")
        || low.contains("cookies")
        || low.contains("age-restricted")
        || low.contains("confirm your age")
        || low.contains("app-bound")
        || low.contains("v20")
        || low.contains("members-only")
        || low.contains("private video")
        || low.contains("failed to decrypt")
}

/// Turns raw yt-dlp error lines into clear, concise, actionable messages.
pub fn format_friendly_ytdlp_error(
    raw: Option<&str>,
    exit_code: Option<i32>,
    cookies_browser: YtCookiesBrowser,
) -> String {
    let base = raw
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            s.strip_prefix("ERROR:")
                .or_else(|| s.strip_prefix("error:"))
                .unwrap_or(s)
                .trim()
                .to_string()
        })
        .unwrap_or_else(|| match exit_code {
            Some(code) => format!("yt-dlp failed (exit {code})"),
            None => "yt-dlp failed unexpectedly".into(),
        });

    let lower = base.to_ascii_lowercase();
    let cleaned = strip_ytdlp_wiki_noise(&base);
    let short = if cleaned.chars().count() > 200 {
        let mut s: String = cleaned.chars().take(197).collect();
        s.push('…');
        s
    } else if cleaned.is_empty() {
        base
    } else {
        cleaned
    };

    if lower.contains("sign in to confirm") || lower.contains("not a bot") {
        return if cookies_browser == YtCookiesBrowser::None {
            format!("{short}. Enable browser cookies in Settings → yt-dlp.")
        } else {
            format!("{short}. Refresh your {} login, switch to Firefox/Waterfox, or import cookies.txt in Settings → yt-dlp.", cookies_browser.label())
        };
    }
    if lower.contains("app-bound")
        || lower.contains("v20")
        || lower.contains("failed to decrypt")
        || lower.contains("dpapi")
    {
        return format!(
            "{short}. Windows App-Bound Encryption blocks this browser. Use Firefox/Waterfox or cookies.txt in Settings → yt-dlp."
        );
    }
    if lower.contains("could not copy chrome cookie")
        || lower.contains("database is locked")
        || (lower.contains("permission denied") && lower.contains("cookie"))
    {
        return format!(
            "{short}. Close that browser first, or switch to Firefox/Waterfox in Settings → yt-dlp."
        );
    }
    if lower.contains("http error 429") || lower.contains("too many requests") {
        return format!(
            "{short}. Rate limited; enable cookies in Settings → yt-dlp or wait a moment."
        );
    }
    if lower.contains("signature extraction") || lower.contains("n challenge") || lower.contains("ejs") {
        return format!(
            "{short}. Update yt-dlp and enable Deno JS runtime in Settings → yt-dlp."
        );
    }
    if lower.contains("ffmpeg") && (lower.contains("not found") || lower.contains("missing")) {
        return format!("{short}. Install FFmpeg in Settings → Tools.");
    }
    if lower.contains("confirm your age") || lower.contains("age-restricted") {
        return format!("{short}. Sign-in cookies required in Settings → yt-dlp.");
    }
    if lower.contains("no space left") {
        return format!("{short}. Not enough disk space in the output folder.");
    }
    short
}

#[derive(Debug, Clone)]
pub enum YtStreamEvent {
    Log(String),
    Meta {
        title: String,
        thumbnail_url: Option<String>,
        duration_secs: Option<f64>,
    },
    Progress {
        frac: f32,
        speed: Option<String>,
        eta: Option<String>,
    },
    Phase(String),
    FileReady(PathBuf),
}

#[derive(Debug, Clone)]
pub struct YtFinishedItem {
    pub id: String,
    pub media_id: String,
    pub source_url: String,
    pub title: String,
    pub path: PathBuf,
    pub ext: String,
    pub is_audio: bool,
    pub byte_size: u64,
    pub duration_secs: Option<f64>,
    pub cover_bytes: Option<Vec<u8>>,
    pub failed: bool,
    pub error: Option<String>,
    pub audio_format: Option<YtAudioFormat>,
    pub video_quality: Option<YtVideoQuality>,
    pub video_container: Option<YtVideoContainer>,
    pub log_tail: Vec<String>,
    pub probe: Option<YtMediaProbe>,
}

fn find_ffprobe_bin() -> Option<String> {
    let exe = if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" };
    let local = cache::shared_bin_dir().join(exe);
    if local.is_file() {
        return Some(local.to_string_lossy().to_string());
    }
    Some(exe.to_string())
}

fn parse_ffprobe_rate(s: &str) -> Option<f64> {
    let t = s.trim();
    if let Some((num, den)) = t.split_once('/') {
        let n: f64 = num.trim().parse().ok()?;
        let d: f64 = den.trim().parse().ok()?;
        if d > 0.0 && n > 0.0 {
            return Some(n / d);
        }
        return None;
    }
    t.parse::<f64>().ok().filter(|&v| v > 0.0)
}

/// Runs `ffprobe` on a local media file to extract container, video, and audio codec/quality details.
pub fn probe_media_info(path: &Path) -> Option<YtMediaProbe> {
    if !path.is_file() {
        return None;
    }
    let ffprobe = find_ffprobe_bin()?;
    let mut cmd = std::process::Command::new(&ffprobe);
    cmd.args([
        "-v",
        "quiet",
        "-print_format",
        "json",
        "-show_format",
        "-show_streams",
    ])
    .arg(path)
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let mut probe = YtMediaProbe::default();
    if let Some(fmt) = v.get("format") {
        probe.container = fmt
            .get("format_long_name")
            .or_else(|| fmt.get("format_name"))
            .and_then(|x| x.as_str())
            .map(str::to_string);
        probe.overall_bitrate_bps = fmt
            .get("bit_rate")
            .and_then(|x| x.as_str())
            .and_then(|s| s.parse::<u64>().ok());
    }
    if let Some(streams) = v.get("streams").and_then(|s| s.as_array()) {
        for st in streams {
            let kind = st.get("codec_type").and_then(|x| x.as_str()).unwrap_or("");
            let codec = st.get("codec_name").and_then(|x| x.as_str()).unwrap_or("");
            let attached_pic = st
                .get("disposition")
                .and_then(|d| d.get("attached_pic"))
                .and_then(|x| x.as_i64())
                .unwrap_or(0)
                == 1;
            if kind == "video"
                && !attached_pic
                && !matches!(codec, "mjpeg" | "png" | "webp" | "bmp")
                && probe.video_codec.is_none()
            {
                probe.video_codec = (!codec.is_empty()).then(|| codec.to_string());
                probe.video_profile = st
                    .get("profile")
                    .and_then(|x| x.as_str())
                    .filter(|s| !s.is_empty() && *s != "unknown")
                    .map(str::to_string);
                probe.width = st.get("width").and_then(|x| x.as_u64()).map(|n| n as u32);
                probe.height = st.get("height").and_then(|x| x.as_u64()).map(|n| n as u32);
                probe.fps = st
                    .get("avg_frame_rate")
                    .and_then(|x| x.as_str())
                    .and_then(parse_ffprobe_rate)
                    .or_else(|| {
                        st.get("r_frame_rate")
                            .and_then(|x| x.as_str())
                            .and_then(parse_ffprobe_rate)
                    });
                probe.pix_fmt = st
                    .get("pix_fmt")
                    .and_then(|x| x.as_str())
                    .map(str::to_string);
                probe.video_bitrate_bps = st
                    .get("bit_rate")
                    .and_then(|x| x.as_str())
                    .and_then(|s| s.parse::<u64>().ok());
            } else if kind == "audio" && probe.audio_codec.is_none() {
                probe.audio_codec = (!codec.is_empty()).then(|| codec.to_string());
                probe.audio_profile = st
                    .get("profile")
                    .and_then(|x| x.as_str())
                    .filter(|s| !s.is_empty() && *s != "unknown")
                    .map(str::to_string);
                probe.sample_rate_hz = st
                    .get("sample_rate")
                    .and_then(|x| x.as_str())
                    .and_then(|s| s.parse::<u32>().ok());
                probe.channels = st.get("channels").and_then(|x| x.as_u64()).map(|n| n as u16);
                probe.bits_per_sample = st
                    .get("bits_per_raw_sample")
                    .and_then(|x| x.as_str())
                    .and_then(|s| s.parse::<u16>().ok())
                    .filter(|&b| b > 0)
                    .or_else(|| {
                        st.get("bits_per_sample")
                            .and_then(|x| x.as_u64())
                            .map(|n| n as u16)
                            .filter(|&b| b > 0)
                    });
                probe.audio_bitrate_bps = st
                    .get("bit_rate")
                    .and_then(|x| x.as_str())
                    .and_then(|s| s.parse::<u64>().ok());
            }
        }
    }
    Some(probe)
}

fn friendly_video_codec(raw: &str, profile: Option<&str>) -> String {
    let base = match raw.to_ascii_lowercase().as_str() {
        "h264" | "avc" | "avc1" => "H.264 (AVC)",
        "hevc" | "h265" | "hvc1" | "hev1" => "H.265 (HEVC)",
        "vp9" => "VP9",
        "vp8" => "VP8",
        "av1" | "av01" => "AV1",
        "prores" => "Apple ProRes",
        other => return other.to_ascii_uppercase(),
    };
    match profile {
        Some(p) if !p.eq_ignore_ascii_case(base) => format!("{base} {p}"),
        _ => base.to_string(),
    }
}

fn friendly_audio_codec(raw: &str, profile: Option<&str>) -> String {
    let low = raw.to_ascii_lowercase();
    let base = match low.as_str() {
        "mp3" | "mp3float" => "MP3 (MPEG-1 Audio Layer 3)",
        "aac" => "AAC (Advanced Audio Coding)",
        "opus" => "Opus (Xiph.Org)",
        "flac" => "FLAC (Free Lossless Audio Codec)",
        "vorbis" => "Vorbis (Xiph.Org)",
        "alac" => "ALAC (Apple Lossless)",
        "pcm_s16le" => "PCM 16-bit Signed LE",
        "pcm_s24le" => "PCM 24-bit Signed LE",
        "pcm_s32le" => "PCM 32-bit Signed LE",
        "pcm_f32le" => "PCM 32-bit Float LE",
        other if other.starts_with("pcm_") => "PCM Uncompressed",
        other => return other.to_ascii_uppercase(),
    };
    match profile {
        Some(p) if !p.eq_ignore_ascii_case(base) && !low.starts_with("pcm_") => {
            format!("{base} ({p})")
        }
        _ => base.to_string(),
    }
}

fn format_bitrate(bps: u64) -> String {
    if bps >= 1_000_000 {
        format!("{:.2} Mbps", bps as f64 / 1_000_000.0)
    } else {
        format!("{} kbps", (bps + 500) / 1000)
    }
}

fn format_channels(ch: u16) -> &'static str {
    match ch {
        1 => "Mono",
        2 => "Stereo",
        6 => "5.1 Surround",
        8 => "7.1 Surround",
        _ => "Multi-channel",
    }
}

/// Returns format-specific codec and quality rows for the item details modal across all formats.
pub fn format_codec_and_quality_rows(item: &YtFinishedItem) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    let ext_low = item.ext.trim().to_ascii_lowercase();
    let probe = item.probe.as_ref();

    if item.is_audio || matches!(ext_low.as_str(), "mp3" | "m4a" | "wav" | "flac" | "opus" | "ogg" | "aac") {
        let codec_str = if let Some(c) = probe.and_then(|p| p.audio_codec.as_deref()) {
            friendly_audio_codec(c, probe.and_then(|p| p.audio_profile.as_deref()))
        } else {
            match ext_low.as_str() {
                "mp3" => "MP3 (MPEG-1 Audio Layer 3)".into(),
                "m4a" | "aac" => "AAC-LC (MPEG-4 Audio)".into(),
                "wav" => "PCM Uncompressed (RIFF WAVE)".into(),
                "flac" => "FLAC (Free Lossless Audio Codec)".into(),
                "opus" => "Opus (Xiph.Org)".into(),
                "ogg" => "Vorbis / Opus (Ogg)".into(),
                _ => item.ext.clone(),
            }
        };
        out.push(("Codec", codec_str));

        let mut qual_parts: Vec<String> = Vec::new();
        let is_lossless = matches!(ext_low.as_str(), "wav" | "flac")
            || probe
                .and_then(|p| p.audio_codec.as_deref())
                .is_some_and(|c| c.eq_ignore_ascii_case("flac") || c.starts_with("pcm_"));
        if is_lossless {
            qual_parts.push("Lossless".into());
        }
        if let Some(bits) = probe.and_then(|p| p.bits_per_sample) {
            qual_parts.push(format!("{bits}-bit"));
        }
        let br = probe
            .and_then(|p| p.audio_bitrate_bps.or(p.overall_bitrate_bps))
            .or_else(|| {
                match (item.duration_secs, item.byte_size) {
                    (Some(d), sz) if d > 0.5 && sz > 0 => {
                        Some(((sz as f64 * 8.0) / d).round() as u64)
                    }
                    _ => None,
                }
            });
        if let Some(bps) = br.filter(|&b| b > 0) {
            qual_parts.push(format_bitrate(bps));
        } else if !is_lossless {
            match ext_low.as_str() {
                "mp3" => qual_parts.push("VBR/CBR Best".into()),
                "m4a" | "aac" => qual_parts.push("High Quality VBR".into()),
                "opus" => qual_parts.push("Transparent VBR".into()),
                _ => {}
            }
        }
        if let Some(sr) = probe.and_then(|p| p.sample_rate_hz) {
            qual_parts.push(format!("{:.1} kHz", sr as f64 / 1000.0));
        } else {
            let default_sr = if ext_low == "opus" { "48.0 kHz" } else { "44.1 / 48 kHz" };
            qual_parts.push(default_sr.into());
        }
        if let Some(ch) = probe.and_then(|p| p.channels) {
            qual_parts.push(format_channels(ch).into());
        }
        if !qual_parts.is_empty() {
            out.push(("Quality", qual_parts.join(" · ")));
        }
    } else {
        // Video container formats (MP4, MKV, WEBM, MOV, etc.)
        let mut vid_parts: Vec<String> = Vec::new();
        if let Some(vc) = probe.and_then(|p| p.video_codec.as_deref()) {
            vid_parts.push(friendly_video_codec(
                vc,
                probe.and_then(|p| p.video_profile.as_deref()),
            ));
        } else {
            let default_vc = match ext_low.as_str() {
                "webm" => "VP9 / AV1",
                "mov" => "H.264 / ProRes",
                "mkv" => "H.264 / VP9 / AV1",
                _ => "H.264 (AVC) / VP9",
            };
            vid_parts.push(default_vc.into());
        }
        if let (Some(w), Some(h)) = (
            probe.and_then(|p| p.width),
            probe.and_then(|p| p.height),
        ) {
            vid_parts.push(format!("{w}x{h}"));
        } else if let Some(q) = item.video_quality {
            vid_parts.push(q.label().into());
        }
        if let Some(fps) = probe.and_then(|p| p.fps) {
            if (fps - fps.round()).abs() < 0.05 {
                vid_parts.push(format!("{} fps", fps.round() as u32));
            } else {
                vid_parts.push(format!("{fps:.2} fps"));
            }
        }
        out.push(("Video", vid_parts.join(" · ")));

        let mut aud_parts: Vec<String> = Vec::new();
        if let Some(ac) = probe.and_then(|p| p.audio_codec.as_deref()) {
            aud_parts.push(friendly_audio_codec(
                ac,
                probe.and_then(|p| p.audio_profile.as_deref()),
            ));
        } else {
            let default_ac = match ext_low.as_str() {
                "webm" => "Opus (Xiph.Org)",
                _ => "AAC-LC / Opus",
            };
            aud_parts.push(default_ac.into());
        }
        if let Some(sr) = probe.and_then(|p| p.sample_rate_hz) {
            aud_parts.push(format!("{:.1} kHz", sr as f64 / 1000.0));
        }
        if let Some(ch) = probe.and_then(|p| p.channels) {
            aud_parts.push(format_channels(ch).into());
        }
        if let Some(abr) = probe.and_then(|p| p.audio_bitrate_bps).filter(|&b| b > 0) {
            aud_parts.push(format_bitrate(abr));
        }
        out.push(("Audio", aud_parts.join(" · ")));

        let mut qual_parts: Vec<String> = Vec::new();
        if let Some(h) = probe.and_then(|p| p.height) {
            let tier = match h {
                2160.. => "4K UHD (2160p)",
                1440..=2159 => "QHD (1440p)",
                1080..=1439 => "Full HD (1080p)",
                720..=1079 => "HD (720p)",
                480..=719 => "SD (480p)",
                _ => "Standard",
            };
            qual_parts.push(tier.into());
        } else if let Some(q) = item.video_quality {
            qual_parts.push(q.label().into());
        }
        let vbr = probe
            .and_then(|p| p.video_bitrate_bps.or(p.overall_bitrate_bps))
            .or_else(|| match (item.duration_secs, item.byte_size) {
                (Some(d), sz) if d > 0.5 && sz > 0 => {
                    Some(((sz as f64 * 8.0) / d).round() as u64)
                }
                _ => None,
            });
        if let Some(bps) = vbr.filter(|&b| b > 0) {
            qual_parts.push(format_bitrate(bps));
        }
        if let Some(pf) = probe.and_then(|p| p.pix_fmt.as_deref()) {
            qual_parts.push(pf.into());
        }
        if !qual_parts.is_empty() {
            out.push(("Quality", qual_parts.join(" · ")));
        }
    }

    out
}

pub fn managed_ytdlp_path(_override_root: Option<&str>) -> PathBuf {
    let exe = if cfg!(windows) { "yt-dlp.exe" } else { "yt-dlp" };
    cache::shared_bin_dir().join(exe)
}

pub fn ytdlp_output_dir(mode: YtMode, override_root: Option<&str>) -> PathBuf {
    ytdlp_output_dir_with_override(mode, override_root, None)
}

pub fn ytdlp_output_dir_with_override(
    mode: YtMode,
    override_root: Option<&str>,
    custom_dir: Option<&str>,
) -> PathBuf {
    if let Some(raw) = custom_dir.map(str::trim).filter(|s| !s.is_empty()) {
        return PathBuf::from(raw);
    }
    let base = cache::resolve_downloads_dir(override_root);
    match mode {
        YtMode::Audio => base.join("Audio"),
        YtMode::Video => base.join("Video"),
    }
}

/// Lossless byte-to-String decoder for yt-dlp stdout/stderr.
/// Avoids aborting line readers on Windows-1252 smart quotes (e.g. `0x92` in `you're`).
pub fn decode_ytdlp_bytes(bytes: &[u8]) -> String {
    let trimmed = bytes.strip_suffix(b"\n").unwrap_or(bytes);
    let trimmed = trimmed.strip_suffix(b"\r").unwrap_or(trimmed);
    if let Ok(s) = std::str::from_utf8(trimmed) {
        return s.to_string();
    }
    let mut out = String::with_capacity(trimmed.len());
    for &b in trimmed {
        match b {
            0x00..=0x7f => out.push(b as char),
            0x91 | 0x92 => out.push('\''),
            0x93 | 0x94 => out.push('"'),
            0x96 | 0x97 => out.push('-'),
            0x85 => out.push_str("..."),
            0xa0 => out.push(' '),
            _ => out.push(b as char),
        }
    }
    out
}

pub fn detect_ytdlp(override_root: Option<&str>) -> Option<String> {
    let managed = managed_ytdlp_path(override_root);
    if managed.is_file() {
        return Some(managed.to_string_lossy().to_string());
    }

    let exe_name = if cfg!(windows) { "yt-dlp.exe" } else { "yt-dlp" };
    let legacy = cache::app_data_root(override_root).join("bin").join(exe_name);
    if legacy.is_file() {
        return Some(legacy.to_string_lossy().to_string());
    }
    if let Ok(cur) = std::env::current_exe() {
        if let Some(dir) = cur.parent() {
            let local = dir.join(exe_name);
            if local.is_file() {
                return Some(local.to_string_lossy().to_string());
            }
        }
    }

    let mut c = std::process::Command::new("yt-dlp");
    c.arg("--version").stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    if c.status().map(|s| s.success()).unwrap_or(false) {
        return Some("yt-dlp".into());
    }

    #[cfg(windows)]
    {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let winget = PathBuf::from(&local)
                .join("Microsoft")
                .join("WinGet")
                .join("Links")
                .join(exe_name);
            if winget.is_file() {
                return Some(winget.to_string_lossy().to_string());
            }
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            let candidates = [
                PathBuf::from(&profile).join("scoop").join("shims").join(exe_name),
                PathBuf::from(&profile).join(".local").join("bin").join(exe_name),
            ];
            for p in candidates {
                if p.is_file() {
                    return Some(p.to_string_lossy().to_string());
                }
            }
        }
    }
    None
}

pub async fn install_ytdlp_binary(
    http: &Client,
    override_root: Option<&str>,
    on_progress: impl Fn(f32, String) + Send + Sync,
) -> Result<String, String> {
    if !cfg!(windows) {
        return Err("Auto-install is Windows only; install yt-dlp via package manager".into());
    }
    let dest = managed_ytdlp_path(override_root);
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| e.to_string())?;
    }
    let tmp = dest.with_extension("exe.tmp");
    on_progress(0.05, "Downloading yt-dlp…".into());

    let mut resp = http
        .get(YTDLP_RELEASE_URL)
        .header("User-Agent", "PPSidecar/0.3.0")
        .timeout(std::time::Duration::from_secs(120))
        .send()
        .await
        .map_err(|e| format!("Download failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub returned HTTP {}", resp.status().as_u16()));
    }
    let total = resp.content_length().unwrap_or(0);
    let mut bytes = Vec::with_capacity(if total > 0 { total as usize } else { 18 * 1024 * 1024 });
    let mut last_pct = 0u32;
    while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
        bytes.extend_from_slice(&chunk);
        if total > 0 {
            let frac = (bytes.len() as f32 / total as f32).clamp(0.0, 0.99);
            let pct = (frac * 100.0) as u32;
            if pct >= last_pct + 2 {
                last_pct = pct;
                on_progress(frac, format!("Downloading yt-dlp ({pct}%)"));
            }
        }
    }
    if bytes.len() < 1024 * 1024 || &bytes[0..2] != b"MZ" {
        return Err("Downloaded yt-dlp binary looks invalid".into());
    }
    tokio::fs::write(&tmp, &bytes)
        .await
        .map_err(|e| e.to_string())?;
    if tokio::fs::rename(&tmp, &dest).await.is_err() {
        tokio::fs::write(&dest, &bytes)
            .await
            .map_err(|e| e.to_string())?;
        let _ = tokio::fs::remove_file(&tmp).await;
    }
    on_progress(1.0, "yt-dlp ready".into());
    Ok(dest.to_string_lossy().to_string())
}

pub fn build_ytdlp_args(
    url: &str,
    opts: &YtOptions,
    out_dir: &Path,
    ffmpeg_path: Option<&str>,
    cookie_args: &[String],
    deno_path: Option<&str>,
) -> Vec<String> {
    let template = if opts.filename_template.trim().is_empty() {
        "%(title).120s.%(ext)s"
    } else {
        opts.filename_template.trim()
    };

    let mut args = vec![
        "--no-color".into(),
        "--newline".into(),
        "--no-quiet".into(),
        "--progress".into(),
        "--windows-filenames".into(),
        "--encoding".into(),
        "utf-8".into(),
        "--progress-template".into(),
        "download:PPS_PROG|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress._percent_str)s|%(progress._speed_str)s|%(progress._eta_str)s".into(),
        "--print".into(),
        "before_dl:PPS_META|%(title)s|%(thumbnail)s|%(duration)s".into(),
        "--print".into(),
        "after_move:PPS_FILE|%(filepath)s".into(),
        "-P".into(),
        out_dir.to_string_lossy().to_string(),
        "-o".into(),
        template.to_string(),
    ];

    if opts.no_playlist {
        args.push("--no-playlist".into());
    }
    if opts.embed_metadata {
        args.push("--embed-metadata".into());
    }
    if opts.retries > 0 {
        let r = opts.retries.clamp(1, 50).to_string();
        args.push("--retries".into());
        args.push(r.clone());
        args.push("--fragment-retries".into());
        args.push(r);
    }
    if opts.force_ipv4 {
        args.push("-4".into());
    }
    let rl = opts.rate_limit.trim();
    if !rl.is_empty() {
        args.push("--limit-rate".into());
        args.push(rl.to_string());
    }
    let proxy = opts.proxy.trim();
    if !proxy.is_empty() {
        args.push("--proxy".into());
        args.push(proxy.to_string());
    }
    if opts.use_deno_js {
        if let Some(deno) = deno_path.filter(|s| !s.trim().is_empty()) {
            args.push("--js-runtimes".into());
            args.push(format!("deno:{deno}"));
        }
    }
    if opts.remote_ejs {
        args.push("--remote-components".into());
        args.push("ejs:github".into());
    }

    if !cookie_args.is_empty() {
        args.extend(cookie_args.iter().cloned());
    }

    if let Some(ff) = ffmpeg_path {
        let p = Path::new(ff);
        if let Some(parent) = p.parent().filter(|d| !d.as_os_str().is_empty()) {
            args.push("--ffmpeg-location".into());
            args.push(parent.to_string_lossy().to_string());
        }
    }

    if opts.write_subtitles {
        args.push("--write-subs".into());
        args.push("--write-auto-subs".into());
        args.push("--convert-subs".into());
        args.push("srt".into());
        let langs = opts.sub_langs.trim();
        args.push("--sub-langs".into());
        args.push(if langs.is_empty() { "en".into() } else { langs.to_string() });
    }
    if opts.split_chapters {
        args.push("--split-chapters".into());
    }
    match opts.sponsorblock.as_str() {
        "remove" => {
            args.push("--sponsorblock-remove".into());
            args.push("sponsor".into());
        }
        "mark" => {
            args.push("--sponsorblock-mark".into());
            args.push("all".into());
        }
        _ => {}
    }

    match opts.mode {
        YtMode::Audio => {
            args.extend([
                "-x".into(),
                "--audio-format".into(),
                opts.audio_format.cli().into(),
                "--audio-quality".into(),
                match opts.audio_quality.trim().to_ascii_lowercase().as_str() {
                    "320k" | "256k" | "192k" | "128k" => opts.audio_quality.trim().to_ascii_uppercase(),
                    _ => "0".into(),
                },
            ]);
            if opts.embed_thumbnail && opts.audio_format.supports_embedded_cover() {
                args.push("--embed-thumbnail".into());
            }
        }
        YtMode::Video => {
            args.extend([
                "-f".into(),
                opts.video_quality.format_expr(opts.prefer_mp4_compat).into(),
                "--merge-output-format".into(),
                opts.video_container.cli().into(),
            ]);
            if opts.embed_thumbnail {
                args.push("--embed-thumbnail".into());
            }
        }
    }

    if !opts.extra_args.trim().is_empty() {
        args.extend(parse_extra_args(&opts.extra_args));
    }

    args.push("--".into());
    args.push(url.trim().to_string());
    args
}

pub fn parse_ytdlp_line(line: &str) -> Option<YtStreamEvent> {
    let trimmed = line.trim();
    if let Some(rest) = trimmed.strip_prefix("PPS_PROG|") {
        let mut parts = rest.split('|');
        let dl = parts.next().and_then(|s| s.trim().parse::<f64>().ok());
        let tot = parts.next().and_then(|s| s.trim().parse::<f64>().ok());
        let est = parts.next().and_then(|s| s.trim().parse::<f64>().ok());
        let pct_str = parts.next().unwrap_or("").trim();
        let speed = parts
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "NA" && *s != "Unknown" && !s.contains("Unknown"))
            .map(String::from);
        let eta = parts
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "NA" && *s != "Unknown" && !s.contains("Unknown"))
            .map(String::from);

        let frac = if let (Some(d), Some(t)) = (dl, tot.or(est)) {
            if t > 0.0 {
                (d / t).clamp(0.0, 0.999) as f32
            } else {
                parse_percent(pct_str).unwrap_or(0.0)
            }
        } else {
            parse_percent(pct_str).unwrap_or(0.0)
        };
        return Some(YtStreamEvent::Progress { frac, speed, eta });
    }
    if let Some(rest) = trimmed.strip_prefix("PPS_META|") {
        let mut parts = rest.splitn(3, '|');
        let title = parts.next().unwrap_or("").trim().to_string();
        let thumb = parts
            .next()
            .map(str::trim)
            .filter(|s| s.starts_with("http://") || s.starts_with("https://"))
            .map(String::from);
        let dur = parts
            .next()
            .and_then(|s| s.trim().parse::<f64>().ok())
            .filter(|d| d.is_finite() && *d > 0.0);
        if !title.is_empty() {
            return Some(YtStreamEvent::Meta {
                title,
                thumbnail_url: thumb,
                duration_secs: dur,
            });
        }
    }
    if let Some(rest) = trimmed.strip_prefix("PPS_FILE|") {
        let p = rest.trim();
        if !p.is_empty() && p != "NA" {
            return Some(YtStreamEvent::FileReady(PathBuf::from(p)));
        }
    }

    // Standard yt-dlp progress/phase fallbacks across versions.
    if trimmed.starts_with("[download]") {
        if let Some(pct) = trimmed
            .split_whitespace()
            .find(|tok| tok.ends_with('%'))
            .and_then(parse_percent)
        {
            let speed = trimmed
                .split(" at ")
                .nth(1)
                .and_then(|s| s.split_whitespace().next())
                .filter(|s| *s != "Unknown")
                .map(String::from);
            let eta = trimmed
                .split(" ETA ")
                .nth(1)
                .and_then(|s| s.split_whitespace().next())
                .filter(|s| *s != "Unknown")
                .map(String::from);
            return Some(YtStreamEvent::Progress {
                frac: pct,
                speed,
                eta,
            });
        }
    } else if trimmed.starts_with("[ExtractAudio]") {
        return Some(YtStreamEvent::Phase("Extracting audio".into()));
    } else if trimmed.starts_with("[Merger]") {
        return Some(YtStreamEvent::Phase("Merging streams".into()));
    } else if trimmed.starts_with("[EmbedThumbnail]") || trimmed.starts_with("[ThumbnailsConvertor]") {
        return Some(YtStreamEvent::Phase("Embedding cover".into()));
    } else if trimmed.starts_with("[Metadata]") {
        return Some(YtStreamEvent::Phase("Writing metadata".into()));
    }
    None
}

fn parse_percent(s: &str) -> Option<f32> {
    let clean = s.trim().trim_end_matches('%').trim();
    let v = clean.parse::<f32>().ok()?;
    if v.is_finite() {
        Some((v / 100.0).clamp(0.0, 1.0))
    } else {
        None
    }
}

pub async fn run_ytdlp(
    ytdlp_cmd: &str,
    url: &str,
    opts: &YtOptions,
    out_dir: &Path,
    ffmpeg_path: Option<&str>,
    cancel: Arc<AtomicBool>,
    on_event: impl Fn(YtStreamEvent) + Send + Sync + Clone + 'static,
) -> Result<Option<PathBuf>, String> {
    tokio::fs::create_dir_all(out_dir)
        .await
        .map_err(|e| e.to_string())?;
    // Hold `prepared` alive across child execution so any RAII TempCookieFile stays on disk until exit.
    let prepared = ytdlp_browsers::prepare_cookies_for_ytdlp(
        opts.cookies_browser,
        &opts.cookies_profile,
        &opts.cookies_file,
        &opts.cookies_container,
    )?;
    if let Some(summary) = prepared.summary() {
        on_event(YtStreamEvent::Log(format!("[cookies] {summary}")));
    }
    let cookie_args = prepared.cli_args();
    let deno_path = if opts.use_deno_js { detect_deno() } else { None };
    if let Some(ref d) = deno_path {
        on_event(YtStreamEvent::Log(format!("[js-runtime] Using Deno at {d}")));
    }
    let args = build_ytdlp_args(url, opts, out_dir, ffmpeg_path, &cookie_args, deno_path.as_deref());
    on_event(YtStreamEvent::Log(format!("$ yt-dlp {}", args.join(" "))));
    on_event(YtStreamEvent::Phase("Fetching info".into()));

    let mut cmd = Command::new(ytdlp_cmd);
    cmd.args(&args)
        .env("PYTHONUTF8", "1")
        .env("PYTHONIOENCODING", "utf-8")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to start yt-dlp: {e}"))?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let (ev_tx, mut ev_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    if let Some(out) = stdout {
        let tx = ev_tx.clone();
        tokio::spawn(async move {
            let mut reader = BufReader::new(out);
            let mut buf = Vec::with_capacity(512);
            loop {
                buf.clear();
                match reader.read_until(b'\n', &mut buf).await {
                    Ok(0) => break,
                    Ok(_) => {
                        let line = decode_ytdlp_bytes(&buf);
                        if !line.is_empty() {
                            let _ = tx.send(line);
                        }
                    }
                    Err(_) => break,
                }
            }
        });
    }
    if let Some(err) = stderr {
        let tx = ev_tx.clone();
        tokio::spawn(async move {
            let mut reader = BufReader::new(err);
            let mut buf = Vec::with_capacity(512);
            loop {
                buf.clear();
                match reader.read_until(b'\n', &mut buf).await {
                    Ok(0) => break,
                    Ok(_) => {
                        let line = decode_ytdlp_bytes(&buf);
                        if !line.is_empty() {
                            let _ = tx.send(line);
                        }
                    }
                    Err(_) => break,
                }
            }
        });
    }
    drop(ev_tx);

    let mut final_file: Option<PathBuf> = None;
    let mut last_err_line: Option<String> = None;
    let mut last_fallback_line: Option<String> = None;
    while let Some(line) = ev_rx.recv().await {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill().await;
            return Err("Cancelled".into());
        }
        if let Some(ev) = parse_ytdlp_line(&line) {
            match &ev {
                YtStreamEvent::FileReady(p) => {
                    final_file = Some(p.clone());
                }
                YtStreamEvent::Log(_) => {}
                _ => {}
            }
            if !line.starts_with("PPS_PROG|") {
                on_event(YtStreamEvent::Log(line.clone()));
            }
            on_event(ev);
        } else {
            let lower = line.to_ascii_lowercase();
            if lower.contains("error:") || lower.starts_with("error ") {
                last_err_line = Some(line.clone());
            } else if !line.trim().is_empty() && !line.starts_with("[download]") {
                last_fallback_line = Some(line.clone());
            }
            on_event(YtStreamEvent::Log(line));
        }
    }

    let status = child.wait().await.map_err(|e| e.to_string())?;
    if cancel.load(Ordering::Relaxed) {
        return Err("Cancelled".into());
    }
    if !status.success() {
        let best_raw = last_err_line.as_deref().or(last_fallback_line.as_deref());
        let msg = format_friendly_ytdlp_error(best_raw, status.code(), opts.cookies_browser);
        return Err(msg);
    }
    Ok(final_file)
}

/// Extracts embedded cover art image bytes (`APIC` frame) from an MP3 file's ID3v2 tag.
pub fn extract_mp3_cover_art(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.len() < 10 || &bytes[0..3] != b"ID3" {
        return None;
    }
    let version = bytes[3];
    let tag_size = ((bytes[6] as usize & 0x7f) << 21)
        | ((bytes[7] as usize & 0x7f) << 14)
        | ((bytes[8] as usize & 0x7f) << 7)
        | (bytes[9] as usize & 0x7f);
    let end = 10usize.saturating_add(tag_size).min(bytes.len());
    let mut i = 10usize;
    while i + 10 <= end {
        let id = &bytes[i..i + 4];
        if id[0] == 0 {
            break;
        }
        let frame_size = if version == 4 {
            ((bytes[i + 4] as usize & 0x7f) << 21)
                | ((bytes[i + 5] as usize & 0x7f) << 14)
                | ((bytes[i + 6] as usize & 0x7f) << 7)
                | (bytes[i + 7] as usize & 0x7f)
        } else {
            u32::from_be_bytes([bytes[i + 4], bytes[i + 5], bytes[i + 6], bytes[i + 7]]) as usize
        };
        if frame_size == 0 || i + 10 + frame_size > end {
            break;
        }
        let payload = &bytes[i + 10..i + 10 + frame_size];
        if id == b"APIC" && payload.len() > 4 {
            let enc = payload[0];
            let mut p = 1usize;
            while p < payload.len() && payload[p] != 0 {
                p += 1;
            }
            p = p.saturating_add(2); // skip NUL + picture type byte
            if enc == 1 || enc == 2 {
                // UTF-16 NUL-terminated description (two zero bytes aligned)
                while p + 1 < payload.len() {
                    if payload[p] == 0 && payload[p + 1] == 0 {
                        p += 2;
                        break;
                    }
                    p += 2;
                }
            } else {
                while p < payload.len() && payload[p] != 0 {
                    p += 1;
                }
                p = p.saturating_add(1);
            }
            if p < payload.len() {
                let img = &payload[p..];
                if cache::sniff_real_image(img).is_some() {
                    return Some(img.to_vec());
                }
            }
        }
        i += 10 + frame_size;
    }
    None
}

pub fn load_cover_art_from_file(path: &Path) -> Option<Vec<u8>> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext == "mp3" {
        // Read up to 4 MB header region to extract embedded ID3v2 APIC cover art cheaply.
        use std::io::Read;
        let mut f = std::fs::File::open(path).ok()?;
        let mut buf = vec![0u8; 4 * 1024 * 1024];
        let n = f.read(&mut buf).ok()?;
        buf.truncate(n);
        return extract_mp3_cover_art(&buf);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_audio_and_video_ytdlp_args() {
        let out = Path::new("C:\\Downloads\\Audio");
        let base_opts = YtOptions {
            mode: YtMode::Audio,
            audio_format: YtAudioFormat::Wav,
            audio_quality: "best".into(),
            video_quality: YtVideoQuality::Best,
            video_container: YtVideoContainer::Mp4,
            prefer_mp4_compat: true,
            cookies_browser: YtCookiesBrowser::Firefox,
            cookies_profile: String::new(),
            cookies_file: String::new(),
            cookies_container: String::new(),
            filename_template: "%(title).120s.%(ext)s".into(),
            embed_metadata: true,
            embed_thumbnail: true,
            write_subtitles: false,
            sub_langs: "en".into(),
            split_chapters: false,
            sponsorblock: "off".into(),
            no_playlist: true,
            use_deno_js: true,
            remote_ejs: false,
            force_ipv4: false,
            rate_limit: String::new(),
            retries: 5,
            proxy: String::new(),
            extra_args: String::new(),
        };
        let a = build_ytdlp_args(
            "https://example.com/watch?v=1",
            &base_opts,
            out,
            Some("C:\\ffmpeg\\bin\\ffmpeg.exe"),
            &["--cookies-from-browser".into(), "firefox".into()],
            Some("C:\\ASDK\\Shared\\bin\\deno.exe"),
        );
        assert!(a.contains(&"-x".to_string()));
        assert!(a.contains(&"wav".to_string()));
        assert!(!a.contains(&"--embed-thumbnail".to_string()));
        assert!(a.contains(&"--ffmpeg-location".to_string()));
        assert!(a.contains(&"--cookies-from-browser".to_string()));
        assert!(a.contains(&"firefox".to_string()));
        assert!(a.contains(&"--js-runtimes".to_string()));
        assert!(a.contains(&"--encoding".to_string()));

        let v_opts = YtOptions {
            mode: YtMode::Video,
            audio_format: YtAudioFormat::Mp3,
            video_quality: YtVideoQuality::Q1080,
            cookies_browser: YtCookiesBrowser::None,
            write_subtitles: true,
            sponsorblock: "remove".into(),
            force_ipv4: true,
            extra_args: r#"--sleep-interval 2 --output-na-placeholder "unknown""#.into(),
            ..base_opts
        };
        let v = build_ytdlp_args(
            "https://example.com/watch?v=2",
            &v_opts,
            out,
            None,
            &[],
            None,
        );
        assert!(v.contains(&"--merge-output-format".to_string()));
        assert!(v.iter().any(|x| x.contains("avc1") && x.contains("height<=1080")));
        assert!(v.contains(&"--write-subs".to_string()));
        assert!(v.contains(&"--sponsorblock-remove".to_string()));
        assert!(v.contains(&"-4".to_string()));
        assert!(v.contains(&"--sleep-interval".to_string()));
        assert!(v.contains(&"unknown".to_string()));
        assert!(!v.contains(&"--cookies-from-browser".to_string()));
    }

    #[test]
    fn decodes_win1252_and_formats_helpful_errors() {
        let raw = b"ERROR: [youtube] Bf6b-TwhF3A: Sign in to confirm you\x92re not a bot. Use --cookies-from-browser or --cookies for the authentication. See  https://github.com/yt-dlp/yt-dlp/wiki/FAQ#how-do-i-pass-cookies-to-yt-dlp\r\n";
        let decoded = decode_ytdlp_bytes(raw);
        assert!(decoded.contains("you're not a bot."));
        let friendly =
            format_friendly_ytdlp_error(Some(&decoded), Some(1), YtCookiesBrowser::None);
        assert!(!friendly.contains("github.com/yt-dlp"));
        assert!(friendly.contains("Settings → yt-dlp"));
        assert!(is_cookie_or_auth_error(&friendly));

        let v20 = format_friendly_ytdlp_error(
            Some("ERROR: Failed to decrypt with DPAPI / v20 app-bound"),
            Some(1),
            YtCookiesBrowser::Chrome,
        );
        assert!(v20.contains("App-Bound Encryption"));
        assert!(v20.contains("Firefox/Waterfox"));

        let fallback = format_friendly_ytdlp_error(None, Some(1), YtCookiesBrowser::Chrome);
        assert_eq!(fallback, "yt-dlp failed (exit 1)");
    }

    #[test]
    fn parses_quoted_extra_args_safely() {
        assert_eq!(
            parse_extra_args(r#"--foo "bar baz" --x 'hello world' -k"#),
            vec!["--foo", "bar baz", "--x", "hello world", "-k"]
        );
        assert!(parse_extra_args("   ").is_empty());
    }

    #[test]
    fn detects_youtube_links_and_extracts_media_id() {
        assert_eq!(
            detect_media_link_kind("https://www.youtube.com/watch?v=ILfAsRV7jPU"),
            Some(MediaLinkKind::YouTube)
        );
        assert_eq!(
            detect_media_link_kind("https://music.youtube.com/watch?v=ILfAsRV7jPU&si=xyz"),
            Some(MediaLinkKind::YouTubeMusic)
        );
        assert_eq!(
            detect_media_link_kind("https://youtu.be/ILfAsRV7jPU"),
            Some(MediaLinkKind::YouTube)
        );
        assert_eq!(detect_media_link_kind("neon rain wallpaper"), None);

        assert_eq!(
            extract_media_id("https://www.youtube.com/watch?v=ILfAsRV7jPU"),
            "yt:ILfAsRV7jPU"
        );
        assert_eq!(
            extract_media_id("https://music.youtube.com/watch?v=ILfAsRV7jPU&list=RD1"),
            "yt:ILfAsRV7jPU"
        );
        assert_eq!(extract_media_id("https://youtu.be/ILfAsRV7jPU"), "yt:ILfAsRV7jPU");
    }

    #[test]
    fn parses_structured_and_classic_ytdlp_lines() {
        match parse_ytdlp_line("PPS_PROG|500|1000|NA|50.0%|2.5MiB/s|00:05") {
            Some(YtStreamEvent::Progress { frac, speed, eta }) => {
                assert!((frac - 0.5).abs() < 0.01);
                assert_eq!(speed.as_deref(), Some("2.5MiB/s"));
                assert_eq!(eta.as_deref(), Some("00:05"));
            }
            other => panic!("unexpected {other:?}"),
        }
        match parse_ytdlp_line("PPS_META|Song Title|https://img.example.com/a.jpg|215.5") {
            Some(YtStreamEvent::Meta {
                title,
                thumbnail_url,
                duration_secs,
            }) => {
                assert_eq!(title, "Song Title");
                assert_eq!(thumbnail_url.as_deref(), Some("https://img.example.com/a.jpg"));
                assert_eq!(duration_secs, Some(215.5));
            }
            other => panic!("unexpected {other:?}"),
        }
        match parse_ytdlp_line("PPS_FILE|C:\\Music\\song.mp3") {
            Some(YtStreamEvent::FileReady(p)) => assert_eq!(p, PathBuf::from("C:\\Music\\song.mp3")),
            other => panic!("unexpected {other:?}"),
        }
        match parse_ytdlp_line("[download]  42.3% of   5.20MiB at  1.23MiB/s ETA 00:02") {
            Some(YtStreamEvent::Progress { frac, speed, eta }) => {
                assert!((frac - 0.423).abs() < 0.005);
                assert_eq!(speed.as_deref(), Some("1.23MiB/s"));
                assert_eq!(eta.as_deref(), Some("00:02"));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn extracts_embedded_id3_apic_cover() {
        let mut png = vec![0x89u8, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        png.extend_from_slice(&[0u8; 8]);
        let mut apic_payload = Vec::new();
        apic_payload.push(0); // UTF-8/ISO-8859-1
        apic_payload.extend_from_slice(b"image/png\0");
        apic_payload.push(3); // front cover
        apic_payload.push(0); // empty description
        apic_payload.extend_from_slice(&png);

        let frame_len = apic_payload.len() as u32;
        let total_len = 10 + apic_payload.len();
        let mut mp3 = Vec::new();
        mp3.extend_from_slice(b"ID3");
        mp3.push(3); // v2.3
        mp3.push(0);
        mp3.push(0);
        mp3.extend_from_slice(&[
            ((total_len >> 21) & 0x7f) as u8,
            ((total_len >> 14) & 0x7f) as u8,
            ((total_len >> 7) & 0x7f) as u8,
            (total_len & 0x7f) as u8,
        ]);
        mp3.extend_from_slice(b"APIC");
        mp3.extend_from_slice(&frame_len.to_be_bytes());
        mp3.extend_from_slice(&[0, 0]);
        mp3.extend_from_slice(&apic_payload);

        let extracted = extract_mp3_cover_art(&mp3).expect("should extract cover");
        assert_eq!(extracted, png);
    }
}
