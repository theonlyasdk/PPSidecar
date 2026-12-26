use crate::cache;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VideoFormat {
    #[default]
    Mp4,
    Mov,
    Webm,
    Mkv,
    Gif,
    Mp3,
    Wav,
}

impl VideoFormat {
    pub const ALL: [Self; 7] = [
        Self::Mp4,
        Self::Mov,
        Self::Webm,
        Self::Mkv,
        Self::Gif,
        Self::Mp3,
        Self::Wav,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Mp4 => "MP4",
            Self::Mov => "MOV",
            Self::Webm => "WebM",
            Self::Mkv => "MKV",
            Self::Gif => "GIF",
            Self::Mp3 => "MP3",
            Self::Wav => "WAV",
        }
    }

    pub fn ext(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Mov => "mov",
            Self::Webm => "webm",
            Self::Mkv => "mkv",
            Self::Gif => "gif",
            Self::Mp3 => "mp3",
            Self::Wav => "wav",
        }
    }

    pub fn is_audio_only(self) -> bool {
        matches!(self, Self::Mp3 | Self::Wav)
    }

    pub fn is_video_container(self) -> bool {
        matches!(self, Self::Mp4 | Self::Mov | Self::Webm | Self::Mkv)
    }

    #[allow(dead_code)]
    pub fn from_label(label: &str) -> Self {
        match label {
            "MOV" => Self::Mov,
            "WebM" => Self::Webm,
            "MKV" => Self::Mkv,
            "GIF" => Self::Gif,
            "MP3" => Self::Mp3,
            "WAV" => Self::Wav,
            _ => Self::Mp4,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VideoCodec {
    #[default]
    H264,
    H265,
    ProRes,
    Copy,
}

impl VideoCodec {
    pub const ALL: [Self; 4] = [Self::H264, Self::H265, Self::ProRes, Self::Copy];

    pub fn label(self) -> &'static str {
        match self {
            Self::H264 => "H.264",
            Self::H265 => "H.265",
            Self::ProRes => "ProRes",
            Self::Copy => "Copy",
        }
    }

    #[allow(dead_code)]
    pub fn from_label(label: &str) -> Self {
        match label {
            "H.265" => Self::H265,
            "ProRes" => Self::ProRes,
            "Copy" => Self::Copy,
            _ => Self::H264,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VideoResolution {
    #[default]
    Source,
    Uhd4k,
    Fhd1080,
    Hd720,
    Sd480,
}

impl VideoResolution {
    pub const ALL: [Self; 5] = [
        Self::Source,
        Self::Uhd4k,
        Self::Fhd1080,
        Self::Hd720,
        Self::Sd480,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Source => "Source",
            Self::Uhd4k => "4K",
            Self::Fhd1080 => "1080p",
            Self::Hd720 => "720p",
            Self::Sd480 => "480p",
        }
    }

    pub fn height(self) -> Option<u32> {
        match self {
            Self::Source => None,
            Self::Uhd4k => Some(2160),
            Self::Fhd1080 => Some(1080),
            Self::Hd720 => Some(720),
            Self::Sd480 => Some(480),
        }
    }

    #[allow(dead_code)]
    pub fn from_label(label: &str) -> Self {
        match label {
            "4K" => Self::Uhd4k,
            "1080p" => Self::Fhd1080,
            "720p" => Self::Hd720,
            "480p" => Self::Sd480,
            _ => Self::Source,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VideoQuality {
    High,
    #[default]
    Balanced,
    Small,
}

#[allow(dead_code)]
impl VideoQuality {
    pub const ALL: [Self; 3] = [Self::High, Self::Balanced, Self::Small];

    pub fn label(self) -> &'static str {
        match self {
            Self::High => "High",
            Self::Balanced => "Balanced",
            Self::Small => "Small",
        }
    }

    #[allow(dead_code)]
    pub fn from_label(label: &str) -> Self {
        match label {
            "High" => Self::High,
            "Small" => Self::Small,
            _ => Self::Balanced,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VideoFps {
    #[default]
    Source,
    Fps60,
    Fps30,
    Fps24,
    Fps15,
}

impl VideoFps {
    pub const ALL: [Self; 5] = [
        Self::Source,
        Self::Fps60,
        Self::Fps30,
        Self::Fps24,
        Self::Fps15,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Source => "Source",
            Self::Fps60 => "60",
            Self::Fps30 => "30",
            Self::Fps24 => "24",
            Self::Fps15 => "15",
        }
    }

    pub fn value(self) -> Option<u32> {
        match self {
            Self::Source => None,
            Self::Fps60 => Some(60),
            Self::Fps30 => Some(30),
            Self::Fps24 => Some(24),
            Self::Fps15 => Some(15),
        }
    }

    #[allow(dead_code)]
    pub fn from_label(label: &str) -> Self {
        match label {
            "60" => Self::Fps60,
            "30" => Self::Fps30,
            "24" => Self::Fps24,
            "15" => Self::Fps15,
            _ => Self::Source,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ConvertOptions {
    pub format: VideoFormat,
    pub codec: VideoCodec,
    pub resolution: VideoResolution,
    pub quality: VideoQuality,
    pub fps: VideoFps,
    pub mute: bool,
}

impl Default for ConvertOptions {
    fn default() -> Self {
        Self {
            format: VideoFormat::Mp4,
            codec: VideoCodec::H264,
            resolution: VideoResolution::Source,
            quality: VideoQuality::Balanced,
            fps: VideoFps::Source,
            mute: false,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct MediaProbe {
    pub width: u32,
    pub height: u32,
    pub fps: f32,
    pub duration_secs: f64,
    pub video_codec: String,
    pub byte_size: u64,
}

impl MediaProbe {
    pub fn duration_label(&self) -> String {
        let total = self.duration_secs.max(0.0).round() as u64;
        let h = total / 3600;
        let m = (total % 3600) / 60;
        let s = total % 60;
        if h > 0 {
            format!("{h}:{m:02}:{s:02}")
        } else {
            format!("{m:02}:{s:02}")
        }
    }
}

pub fn detect_ffmpeg() -> Option<(String, Option<String>)> {
    let ff = find_binary("ffmpeg")?;
    let fp = find_binary("ffprobe");
    Some((ff, fp))
}

fn find_binary(name: &str) -> Option<String> {
    let exe_name = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };

    // Check shared ASDK bin directory first.
    let shared = cache::shared_bin_dir().join(&exe_name);
    if shared.is_file() {
        return Some(shared.to_string_lossy().to_string());
    }

    // Check alongside our own executable.
    if let Ok(cur) = std::env::current_exe() {
        if let Some(dir) = cur.parent() {
            let local = dir.join(&exe_name);
            if local.is_file() {
                return Some(local.to_string_lossy().to_string());
            }
        }
    }

    // Check PATH via `-version`.
    let mut c = std::process::Command::new(name);
    c.arg("-version").stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    if c.status().map(|s| s.success()).unwrap_or(false) {
        return Some(name.to_string());
    }

    // Common Windows package-manager paths.
    #[cfg(windows)]
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let winget = PathBuf::from(&local)
            .join("Microsoft")
            .join("WinGet")
            .join("Links")
            .join(&exe_name);
        if winget.is_file() {
            return Some(winget.to_string_lossy().to_string());
        }
    }
    None
}

pub async fn probe_media(ffprobe_cmd: Option<&str>, path: &Path) -> MediaProbe {
    let byte_size = tokio::fs::metadata(path).await.map(|m| m.len()).unwrap_or(0);
    let mut info = MediaProbe {
        byte_size,
        ..Default::default()
    };
    let Some(fp) = ffprobe_cmd else {
        return info;
    };

    let mut cmd = Command::new(fp);
    cmd.args([
        "-v",
        "quiet",
        "-print_format",
        "json",
        "-show_format",
        "-show_streams",
        &path.to_string_lossy(),
    ])
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);

    let Ok(out) = cmd.output().await else {
        return info;
    };
    if !out.status.success() {
        return info;
    }
    let Ok(val) = serde_json::from_slice::<serde_json::Value>(&out.stdout) else {
        return info;
    };
    if let Some(dur) = val
        .get("format")
        .and_then(|f| f.get("duration"))
        .and_then(|d| d.as_str())
        .and_then(|s| s.parse::<f64>().ok())
    {
        info.duration_secs = dur;
    }
    if let Some(streams) = val.get("streams").and_then(|s| s.as_array()) {
        for st in streams {
            if st.get("codec_type").and_then(|v| v.as_str()) == Some("video") {
                info.width = st.get("width").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                info.height = st.get("height").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                info.video_codec = st
                    .get("codec_name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                if let Some(rate) = st.get("r_frame_rate").and_then(|v| v.as_str()) {
                    if let Some((num, den)) = rate.split_once('/') {
                        if let (Ok(n), Ok(d)) = (num.parse::<f32>(), den.parse::<f32>()) {
                            if d > 0.0 {
                                info.fps = n / d;
                            }
                        }
                    }
                }
                break;
            }
        }
    }
    info
}

pub fn output_path_for(input: &Path, format: VideoFormat, override_root: Option<&str>) -> PathBuf {
    let dir = cache::resolve_downloads_dir(override_root).join("Converted");
    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("video");
    cache::unique_download_path(&dir, &format!("{stem}.{}", format.ext()))
}

pub fn build_ffmpeg_args(input: &Path, output: &Path, opts: &ConvertOptions) -> Vec<String> {
    let mut args = vec![
        "-y".into(),
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-progress".into(),
        "pipe:1".into(),
        "-nostats".into(),
        "-i".into(),
        input.to_string_lossy().to_string(),
    ];

    match opts.format {
        VideoFormat::Mp3 => {
            let br = match opts.quality {
                VideoQuality::High => "320k",
                VideoQuality::Balanced => "192k",
                VideoQuality::Small => "128k",
            };
            args.extend(["-vn".into(), "-c:a".into(), "libmp3lame".into(), "-b:a".into(), br.into()]);
        }
        VideoFormat::Wav => {
            args.extend([
                "-vn".into(),
                "-c:a".into(),
                "pcm_s16le".into(),
                "-ar".into(),
                "48000".into(),
            ]);
        }
        VideoFormat::Gif => {
            let fps = opts.fps.value().unwrap_or(15).min(30);
            let scale = match opts.resolution.height() {
                Some(h) => format!("scale=-1:{h}:flags=lanczos"),
                None => "scale='min(720,iw)':-1:flags=lanczos".into(),
            };
            let colors = match opts.quality {
                VideoQuality::High => 256,
                VideoQuality::Balanced => 128,
                VideoQuality::Small => 64,
            };
            let vf = format!(
                "fps={fps},{scale},split[s0][s1];[s0]palettegen=max_colors={colors}[p];[s1][p]paletteuse=dither=bayer"
            );
            args.extend(["-vf".into(), vf, "-loop".into(), "0".into()]);
        }
        VideoFormat::Webm => {
            let mut vf = Vec::new();
            if let Some(h) = opts.resolution.height() {
                vf.push(format!("scale=-2:{h}"));
            }
            if let Some(f) = opts.fps.value() {
                vf.push(format!("fps={f}"));
            }
            if !vf.is_empty() {
                args.extend(["-vf".into(), vf.join(",")]);
            }
            let crf = match opts.quality {
                VideoQuality::High => "24",
                VideoQuality::Balanced => "32",
                VideoQuality::Small => "38",
            };
            args.extend([
                "-c:v".into(),
                "libvpx-vp9".into(),
                "-crf".into(),
                crf.into(),
                "-b:v".into(),
                "0".into(),
                "-row-mt".into(),
                "1".into(),
            ]);
            if opts.mute {
                args.push("-an".into());
            } else {
                args.extend(["-c:a".into(), "libopus".into(), "-b:a".into(), "128k".into()]);
            }
        }
        VideoFormat::Mp4 | VideoFormat::Mov | VideoFormat::Mkv => {
            if opts.codec == VideoCodec::Copy {
                args.extend(["-c:v".into(), "copy".into()]);
            } else {
                let mut vf = Vec::new();
                if let Some(h) = opts.resolution.height() {
                    vf.push(format!("scale=-2:{h}"));
                }
                if let Some(f) = opts.fps.value() {
                    vf.push(format!("fps={f}"));
                }
                if !vf.is_empty() {
                    args.extend(["-vf".into(), vf.join(",")]);
                }

                match opts.codec {
                    VideoCodec::H264 => {
                        let crf = match opts.quality {
                            VideoQuality::High => "18",
                            VideoQuality::Balanced => "23",
                            VideoQuality::Small => "28",
                        };
                        args.extend([
                            "-c:v".into(),
                            "libx264".into(),
                            "-preset".into(),
                            "medium".into(),
                            "-crf".into(),
                            crf.into(),
                            "-pix_fmt".into(),
                            "yuv420p".into(),
                        ]);
                    }
                    VideoCodec::H265 => {
                        let crf = match opts.quality {
                            VideoQuality::High => "20",
                            VideoQuality::Balanced => "25",
                            VideoQuality::Small => "30",
                        };
                        args.extend([
                            "-c:v".into(),
                            "libx265".into(),
                            "-preset".into(),
                            "medium".into(),
                            "-crf".into(),
                            crf.into(),
                            "-pix_fmt".into(),
                            "yuv420p".into(),
                        ]);
                    }
                    VideoCodec::ProRes => {
                        let profile = match opts.quality {
                            VideoQuality::High => "3",     // 422 HQ
                            VideoQuality::Balanced => "2", // 422 Standard
                            VideoQuality::Small => "0",    // Proxy
                        };
                        args.extend([
                            "-c:v".into(),
                            "prores_ks".into(),
                            "-profile:v".into(),
                            profile.into(),
                            "-pix_fmt".into(),
                            "yuv422p10le".into(),
                        ]);
                    }
                    VideoCodec::Copy => {}
                }
            }

            if opts.mute {
                args.push("-an".into());
            } else if opts.codec == VideoCodec::ProRes && opts.format == VideoFormat::Mov {
                args.extend(["-c:a".into(), "pcm_s16le".into()]);
            } else if opts.codec == VideoCodec::Copy {
                args.extend(["-c:a".into(), "copy".into()]);
            } else {
                args.extend(["-c:a".into(), "aac".into(), "-b:a".into(), "192k".into()]);
            }

            if opts.format == VideoFormat::Mp4 || opts.format == VideoFormat::Mov {
                args.extend(["-movflags".into(), "+faststart".into()]);
            }
        }
    }

    args.push(output.to_string_lossy().to_string());
    args
}

pub fn parse_progress_line(line: &str, total_duration_secs: f64) -> Option<(Option<f32>, Option<String>)> {
    if let Some(val) = line.strip_prefix("out_time_us=") {
        if let Ok(us) = val.trim().parse::<i64>() {
            if total_duration_secs > 0.05 && us >= 0 {
                let frac = ((us as f64 / 1_000_000.0) / total_duration_secs).clamp(0.0, 0.999) as f32;
                return Some((Some(frac), None));
            }
        }
    } else if let Some(val) = line.strip_prefix("speed=") {
        let s = val.trim();
        if !s.is_empty() && s != "N/A" {
            return Some((None, Some(s.to_string())));
        }
    }
    None
}

pub async fn run_conversion(
    ffmpeg_cmd: &str,
    input: &Path,
    output: &Path,
    opts: &ConvertOptions,
    duration_secs: f64,
    cancel: Arc<AtomicBool>,
    on_progress: impl Fn(f32, Option<String>) + Send + Sync,
) -> Result<u64, String> {
    if let Some(parent) = output.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| e.to_string())?;
    }
    let args = build_ffmpeg_args(input, output, opts);
    let mut cmd = Command::new(ffmpeg_cmd);
    cmd.args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);

    let mut child = cmd.spawn().map_err(|e| format!("FFmpeg failed: {e}"))?;
    let stdout = child.stdout.take();

    if let Some(out) = stdout {
        let mut lines = BufReader::new(out).lines();
        let mut cur_frac = 0.0f32;
        let mut cur_speed: Option<String> = None;
        while let Ok(Some(line)) = lines.next_line().await {
            if cancel.load(Ordering::Relaxed) {
                let _ = child.kill().await;
                let _ = tokio::fs::remove_file(output).await;
                return Err("Cancelled".into());
            }
            if let Some((frac, speed)) = parse_progress_line(&line, duration_secs) {
                if let Some(f) = frac {
                    cur_frac = f;
                }
                if speed.is_some() {
                    cur_speed = speed;
                }
                on_progress(cur_frac, cur_speed.clone());
            }
        }
    }

    let out = child.wait_with_output().await.map_err(|e| e.to_string())?;
    if cancel.load(Ordering::Relaxed) {
        let _ = tokio::fs::remove_file(output).await;
        return Err("Cancelled".into());
    }
    if !out.status.success() {
        let _ = tokio::fs::remove_file(output).await;
        let err = String::from_utf8_lossy(&out.stderr);
        let tail = err.lines().last().unwrap_or("Conversion failed").trim();
        return Err(if tail.is_empty() {
            "Conversion failed".into()
        } else {
            tail.chars().take(110).collect()
        });
    }
    let size = tokio::fs::metadata(output).await.map(|m| m.len()).unwrap_or(0);
    on_progress(1.0, None);
    Ok(size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_expected_ffmpeg_commands() {
        let opts = ConvertOptions {
            format: VideoFormat::Mp4,
            codec: VideoCodec::H264,
            resolution: VideoResolution::Fhd1080,
            quality: VideoQuality::High,
            fps: VideoFps::Fps30,
            mute: true,
        };
        let args = build_ffmpeg_args(Path::new("a.mov"), Path::new("b.mp4"), &opts);
        assert!(args.contains(&"libx264".to_string()));
        assert!(args.contains(&"18".to_string()));
        assert!(args.contains(&"scale=-2:1080,fps=30".to_string()));
        assert!(args.contains(&"-an".to_string()));
        assert!(args.contains(&"+faststart".to_string()));

        let gif_opts = ConvertOptions {
            format: VideoFormat::Gif,
            ..Default::default()
        };
        let gargs = build_ffmpeg_args(Path::new("a.mp4"), Path::new("b.gif"), &gif_opts);
        assert!(gargs.iter().any(|a| a.contains("palettegen")));

        let wav_opts = ConvertOptions {
            format: VideoFormat::Wav,
            ..Default::default()
        };
        let wargs = build_ffmpeg_args(Path::new("a.mp4"), Path::new("b.wav"), &wav_opts);
        assert!(wargs.contains(&"pcm_s16le".to_string()));
        assert!(wargs.contains(&"48000".to_string()));
    }

    #[test]
    fn parses_ffmpeg_progress_and_duration_label() {
        assert_eq!(
            parse_progress_line("out_time_us=5000000", 10.0),
            Some((Some(0.5), None))
        );
        assert_eq!(
            parse_progress_line("speed=2.4x", 10.0),
            Some((None, Some("2.4x".into())))
        );
        let p = MediaProbe {
            duration_secs: 125.0,
            ..Default::default()
        };
        assert_eq!(p.duration_label(), "02:05");
    }
}
