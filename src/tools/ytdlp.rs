use crate::cache;
use crate::config::YtCookiesBrowser;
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum YtVideoQuality {
    #[default]
    Best,
    Q1080,
    Q720,
    Q480,
}

impl YtVideoQuality {
    pub const ALL: [Self; 4] = [Self::Best, Self::Q1080, Self::Q720, Self::Q480];

    pub fn label(self) -> &'static str {
        match self {
            Self::Best => "Best",
            Self::Q1080 => "1080p",
            Self::Q720 => "720p",
            Self::Q480 => "480p",
        }
    }

    pub fn format_expr(self) -> &'static str {
        match self {
            Self::Best => "bv*+ba/b",
            Self::Q1080 => "bv*[height<=1080]+ba/b[height<=1080]/bv*+ba/b",
            Self::Q720 => "bv*[height<=720]+ba/b[height<=720]/bv*+ba/b",
            Self::Q480 => "bv*[height<=480]+ba/b[height<=480]/bv*+ba/b",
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
}

#[derive(Debug, Clone)]
pub struct YtOptions {
    pub mode: YtMode,
    pub audio_format: YtAudioFormat,
    pub video_quality: YtVideoQuality,
    pub video_container: YtVideoContainer,
    pub cookies_browser: YtCookiesBrowser,
}

/// Resolves a `YtCookiesBrowser` setting into a yt-dlp `--cookies-from-browser` value.
pub fn resolve_cookies_arg(browser: YtCookiesBrowser) -> Result<Option<String>, String> {
    match browser {
        YtCookiesBrowser::None => Ok(None),
        YtCookiesBrowser::Chrome => Ok(Some("chrome".into())),
        YtCookiesBrowser::Edge => Ok(Some("edge".into())),
        YtCookiesBrowser::Firefox => Ok(Some("firefox".into())),
        YtCookiesBrowser::Brave => Ok(Some("brave".into())),
        YtCookiesBrowser::Opera => Ok(Some("opera".into())),
        YtCookiesBrowser::Vivaldi => Ok(Some("vivaldi".into())),
        YtCookiesBrowser::Chromium => Ok(Some("chromium".into())),
        YtCookiesBrowser::Waterfox => {
            if let Some(profile) = find_gecko_profile("Waterfox") {
                Ok(Some(format!("firefox:{}", profile.display())))
            } else {
                Err("Waterfox profile not found — open Waterfox once or pick another browser in Settings".into())
            }
        }
        YtCookiesBrowser::Thorium => {
            if let Some(dir) = find_chromium_user_data(&[r"Thorium\User Data"]) {
                Ok(Some(format!("chromium:{}", dir.display())))
            } else {
                Err("Thorium profile not found — install Thorium or pick another browser in Settings".into())
            }
        }
        YtCookiesBrowser::Helium => {
            if let Some(dir) =
                find_chromium_user_data(&[r"imput\Helium\User Data", r"Helium\User Data"])
            {
                Ok(Some(format!("chromium:{}", dir.display())))
            } else {
                Err("Helium profile not found — install Helium or pick another browser in Settings".into())
            }
        }
    }
}

fn find_gecko_profile(app_dir_name: &str) -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA").map(PathBuf::from)?;
    let root = appdata.join(app_dir_name);
    let profiles_dir = root.join("Profiles");
    if !profiles_dir.is_dir() {
        return root.join("cookies.sqlite").is_file().then_some(root);
    }
    let mut best: Option<(bool, std::time::SystemTime, PathBuf)> = None;
    if let Ok(rd) = std::fs::read_dir(&profiles_dir) {
        for ent in rd.flatten() {
            let p = ent.path();
            let db = p.join("cookies.sqlite");
            if !p.is_dir() || !db.is_file() {
                continue;
            }
            let is_default_release = p
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.to_ascii_lowercase().contains("default-release"))
                .unwrap_or(false);
            let mtime = std::fs::metadata(&db)
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            let better = match &best {
                None => true,
                Some((prev_def, prev_t, _)) => {
                    (is_default_release && !*prev_def)
                        || (is_default_release == *prev_def && mtime > *prev_t)
                }
            };
            if better {
                best = Some((is_default_release, mtime, p));
            }
        }
    }
    best.map(|(_, _, p)| p)
}

fn find_chromium_user_data(rel_paths: &[&str]) -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
    for rel in rel_paths {
        let dir = local.join(rel);
        if dir.is_dir() {
            return Some(dir);
        }
    }
    None
}

/// Lossless byte-to-String decoder for yt-dlp stdout/stderr.
/// Avoids aborting line readers on Windows-1252 smart quotes (e.g. `0x92` in `you're`).
pub fn decode_ytdlp_bytes(bytes: &[u8]) -> String {
    let trimmed = bytes
        .strip_suffix(b"\n")
        .unwrap_or(bytes);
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

/// Turns raw yt-dlp error lines into clear, actionable messages.
pub fn format_friendly_ytdlp_error(
    raw: Option<&str>,
    exit_code: Option<i32>,
    cookies_browser: YtCookiesBrowser,
) -> String {
    let base = raw
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.strip_prefix("ERROR:").or_else(|| s.strip_prefix("error:")).unwrap_or(s).trim().to_string())
        .unwrap_or_else(|| match exit_code {
            Some(code) => format!("yt-dlp failed (exit {code})"),
            None => "yt-dlp failed unexpectedly".into(),
        });

    let lower = base.to_ascii_lowercase();
    let short = if base.chars().count() > 260 {
        let mut s: String = base.chars().take(257).collect();
        s.push('…');
        s
    } else {
        base
    };

    if (lower.contains("sign in to confirm") || lower.contains("not a bot"))
        && cookies_browser == YtCookiesBrowser::None
    {
        return format!(
            "{short} — Enable browser cookies in Settings → Browser → yt-dlp."
        );
    }
    if lower.contains("could not copy chrome cookie")
        || lower.contains("permission denied") && lower.contains("cookie")
        || lower.contains("app-bound")
        || lower.contains("failed to decrypt")
    {
        return format!(
            "{short} — Close that browser first, or switch yt-dlp cookies to Firefox or Waterfox."
        );
    }
    if lower.contains("http error 429") || lower.contains("too many requests") {
        return format!("{short} — Rate limited; try browser cookies in Settings or wait a moment.");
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
}

pub fn managed_ytdlp_path(_override_root: Option<&str>) -> PathBuf {
    let exe = if cfg!(windows) { "yt-dlp.exe" } else { "yt-dlp" };
    cache::shared_bin_dir().join(exe)
}

pub fn ytdlp_output_dir(mode: YtMode, override_root: Option<&str>) -> PathBuf {
    let base = cache::resolve_downloads_dir(override_root);
    match mode {
        YtMode::Audio => base.join("Audio"),
        YtMode::Video => base.join("Video"),
    }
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
    cookies_spec: Option<&str>,
) -> Vec<String> {
    let mut args = vec![
        "--no-color".into(),
        "--newline".into(),
        "--no-quiet".into(),
        "--progress".into(),
        "--windows-filenames".into(),
        "--no-playlist".into(),
        "--embed-metadata".into(),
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
        "%(title).120s.%(ext)s".into(),
    ];

    if let Some(cs) = cookies_spec.filter(|s| !s.trim().is_empty()) {
        args.push("--cookies-from-browser".into());
        args.push(cs.to_string());
    }

    if let Some(ff) = ffmpeg_path {
        let p = Path::new(ff);
        if let Some(parent) = p.parent().filter(|d| !d.as_os_str().is_empty()) {
            args.push("--ffmpeg-location".into());
            args.push(parent.to_string_lossy().to_string());
        }
    }

    match opts.mode {
        YtMode::Audio => {
            args.extend([
                "-x".into(),
                "--audio-format".into(),
                opts.audio_format.cli().into(),
                "--audio-quality".into(),
                "0".into(),
            ]);
            if opts.audio_format.supports_embedded_cover() {
                args.push("--embed-thumbnail".into());
            }
        }
        YtMode::Video => {
            args.extend([
                "-f".into(),
                opts.video_quality.format_expr().into(),
                "--merge-output-format".into(),
                opts.video_container.cli().into(),
            ]);
        }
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
    let cookies_spec = resolve_cookies_arg(opts.cookies_browser)?;
    let args = build_ytdlp_args(url, opts, out_dir, ffmpeg_path, cookies_spec.as_deref());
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
        let a = build_ytdlp_args(
            "https://example.com/watch?v=1",
            &YtOptions {
                mode: YtMode::Audio,
                audio_format: YtAudioFormat::Wav,
                video_quality: YtVideoQuality::Best,
                video_container: YtVideoContainer::Mp4,
                cookies_browser: YtCookiesBrowser::Firefox,
            },
            out,
            Some("C:\\ffmpeg\\bin\\ffmpeg.exe"),
            Some("firefox"),
        );
        assert!(a.contains(&"-x".to_string()));
        assert!(a.contains(&"wav".to_string()));
        assert!(!a.contains(&"--embed-thumbnail".to_string()));
        assert!(a.contains(&"--ffmpeg-location".to_string()));
        assert!(a.contains(&"--cookies-from-browser".to_string()));
        assert!(a.contains(&"firefox".to_string()));
        assert!(a.contains(&"--encoding".to_string()));

        let v = build_ytdlp_args(
            "https://example.com/watch?v=2",
            &YtOptions {
                mode: YtMode::Video,
                audio_format: YtAudioFormat::Mp3,
                video_quality: YtVideoQuality::Q1080,
                video_container: YtVideoContainer::Mp4,
                cookies_browser: YtCookiesBrowser::None,
            },
            out,
            None,
            None,
        );
        assert!(v.contains(&"--merge-output-format".to_string()));
        assert!(v.iter().any(|x| x.contains("height<=1080")));
        assert!(!v.contains(&"--cookies-from-browser".to_string()));
    }

    #[test]
    fn decodes_win1252_and_formats_helpful_errors() {
        let raw = b"ERROR: [youtube] abc: Sign in to confirm you\x92re not a bot.\r\n";
        let decoded = decode_ytdlp_bytes(raw);
        assert!(decoded.contains("you're not a bot."));
        let friendly =
            format_friendly_ytdlp_error(Some(&decoded), Some(1), YtCookiesBrowser::None);
        assert!(!friendly.contains("Some(1)"));
        assert!(friendly.contains("Settings"));

        let fallback = format_friendly_ytdlp_error(None, Some(1), YtCookiesBrowser::Chrome);
        assert_eq!(fallback, "yt-dlp failed (exit 1)");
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
