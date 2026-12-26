use crate::cache;
use crate::tools::{removebg, video_convert, ytdlp};
use reqwest::Client;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolId {
    YtDlp,
    Ffmpeg,
    Ffprobe,
    Deno,
    Rembg,
}

impl ToolId {
    pub const ALL: [Self; 5] = [
        Self::YtDlp,
        Self::Ffmpeg,
        Self::Ffprobe,
        Self::Deno,
        Self::Rembg,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::YtDlp => "yt-dlp",
            Self::Ffmpeg => "FFmpeg",
            Self::Ffprobe => "FFprobe",
            Self::Deno => "Deno",
            Self::Rembg => "Python / rembg",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::YtDlp => "ytdlp",
            Self::Ffmpeg => "ffmpeg",
            Self::Ffprobe => "ffprobe",
            Self::Deno => "deno",
            Self::Rembg => "rembg",
        }
    }

    pub fn can_update(self) -> bool {
        matches!(self, Self::YtDlp | Self::Ffmpeg | Self::Deno | Self::Rembg)
    }

    pub fn update_action_label(self) -> &'static str {
        match self {
            Self::Ffprobe => "Updates with FFmpeg",
            _ => "Update",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ToolInfo {
    pub id: ToolId,
    pub installed: bool,
    pub version: Option<String>,
    pub path: Option<String>,
    pub byte_size: u64,
}

impl ToolInfo {
    pub fn missing(id: ToolId) -> Self {
        Self {
            id,
            installed: false,
            version: None,
            path: None,
            byte_size: 0,
        }
    }
}

fn hidden_cmd(program: &str) -> Command {
    let mut cmd = Command::new(program);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn first_line_version(program: &str, args: &[&str]) -> Option<String> {
    let out = hidden_cmd(program).args(args).output().ok()?;
    if !out.status.success() && out.stdout.is_empty() && out.stderr.is_empty() {
        return None;
    }
    let text = if !out.stdout.is_empty() {
        String::from_utf8_lossy(&out.stdout).to_string()
    } else {
        String::from_utf8_lossy(&out.stderr).to_string()
    };
    let line = text.lines().map(str::trim).find(|l| !l.is_empty())?;
    let cleaned = if let Some(rest) = line.strip_prefix("ffmpeg version ") {
        rest.split_whitespace().next().unwrap_or(rest).to_string()
    } else if let Some(rest) = line.strip_prefix("ffprobe version ") {
        rest.split_whitespace().next().unwrap_or(rest).to_string()
    } else if let Some(rest) = line.strip_prefix("deno ") {
        rest.split_whitespace().next().unwrap_or(rest).to_string()
    } else {
        line.to_string()
    };
    Some(cleaned.chars().take(48).collect())
}

fn file_size_of(path: &str) -> u64 {
    std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

fn detect_deno() -> Option<String> {
    let shared = cache::shared_bin_dir().join(if cfg!(windows) { "deno.exe" } else { "deno" });
    if shared.is_file() {
        return Some(shared.to_string_lossy().to_string());
    }
    let out = hidden_cmd("deno").arg("--version").output().ok()?;
    if out.status.success() {
        return Some("deno".to_string());
    }
    None
}

pub fn probe_all_tools(override_root: Option<&str>) -> Vec<ToolInfo> {
    let mut out = Vec::with_capacity(ToolId::ALL.len());

    // yt-dlp
    if let Some(p) = ytdlp::detect_ytdlp(override_root) {
        let ver = first_line_version(&p, &["--version"]);
        out.push(ToolInfo {
            id: ToolId::YtDlp,
            installed: true,
            version: ver,
            byte_size: file_size_of(&p),
            path: Some(p),
        });
    } else {
        out.push(ToolInfo::missing(ToolId::YtDlp));
    }

    // ffmpeg / ffprobe
    if let Some((ff, fp)) = video_convert::detect_ffmpeg() {
        let ff_ver = first_line_version(&ff, &["-version"]);
        out.push(ToolInfo {
            id: ToolId::Ffmpeg,
            installed: true,
            version: ff_ver,
            byte_size: file_size_of(&ff),
            path: Some(ff),
        });
        if let Some(fp_path) = fp {
            let fp_ver = first_line_version(&fp_path, &["-version"]);
            out.push(ToolInfo {
                id: ToolId::Ffprobe,
                installed: true,
                version: fp_ver,
                byte_size: file_size_of(&fp_path),
                path: Some(fp_path),
            });
        } else {
            out.push(ToolInfo::missing(ToolId::Ffprobe));
        }
    } else {
        out.push(ToolInfo::missing(ToolId::Ffmpeg));
        out.push(ToolInfo::missing(ToolId::Ffprobe));
    }

    // deno
    if let Some(p) = detect_deno() {
        let ver = first_line_version(&p, &["--version"]);
        out.push(ToolInfo {
            id: ToolId::Deno,
            installed: true,
            version: ver,
            byte_size: file_size_of(&p),
            path: Some(p),
        });
    } else {
        out.push(ToolInfo::missing(ToolId::Deno));
    }

    // python / rembg
    if let Some(py) = removebg::detect_rembg_python() {
        let ver = first_line_version(
            &py,
            &["-c", "import importlib.metadata as m; print(m.version('rembg'))"],
        )
        .or_else(|| first_line_version(&py, &["--version"]));
        out.push(ToolInfo {
            id: ToolId::Rembg,
            installed: true,
            version: ver,
            byte_size: 0,
            path: Some(py),
        });
    } else {
        out.push(ToolInfo::missing(ToolId::Rembg));
    }

    out
}

async fn download_to_file(
    http: &Client,
    url: &str,
    dest: &Path,
    mut on_progress: impl FnMut(f32, &str),
) -> Result<u64, String> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("Failed to create dir: {e}"))?;
    }
    let mut resp = http
        .get(url)
        .header("User-Agent", crate::providers::BROWSER_UA)
        .send()
        .await
        .map_err(|e| format!("Download failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Server returned HTTP {}", resp.status()));
    }
    let total = resp.content_length().unwrap_or(0);
    let mut file = std::fs::File::create(dest).map_err(|e| format!("Create file failed: {e}"))?;
    use std::io::Write;
    let mut got: u64 = 0;
    let mut last_pct: i32 = -1;
    while let Some(bytes) = resp.chunk().await.map_err(|e| format!("Stream error: {e}"))? {
        file.write_all(&bytes).map_err(|e| format!("Write failed: {e}"))?;
        got += bytes.len() as u64;
        if total > 0 {
            let frac = (got as f32 / total as f32).clamp(0.0, 1.0);
            let pct = (frac * 100.0).round() as i32;
            if pct != last_pct {
                last_pct = pct;
                on_progress(frac, &format!("Downloading… {pct}%"));
            }
        }
    }
    Ok(got)
}

fn extract_zip_exe(zip_path: &Path, extract_dir: &Path, exe_names: &[&str], out_dir: &Path) -> Result<Vec<PathBuf>, String> {
    let _ = std::fs::remove_dir_all(extract_dir);
    std::fs::create_dir_all(extract_dir).map_err(|e| format!("Create temp dir failed: {e}"))?;
    std::fs::create_dir_all(out_dir).map_err(|e| format!("Create bin dir failed: {e}"))?;
    let ps_cmd = format!(
        "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
        zip_path.to_string_lossy().replace('\'', "''"),
        extract_dir.to_string_lossy().replace('\'', "''"),
    );
    let out = hidden_cmd("powershell")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &ps_cmd])
        .output()
        .map_err(|e| format!("Failed to extract archive: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("Extract failed: {}", err.trim()));
    }

    let mut copied = Vec::new();
    let mut stack = vec![extract_dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                if exe_names.iter().any(|want| name.eq_ignore_ascii_case(want)) {
                    let target = out_dir.join(name);
                    let tmp = out_dir.join(format!("{name}.new"));
                    std::fs::copy(&p, &tmp).map_err(|e| format!("Copy failed: {e}"))?;
                    if std::fs::rename(&tmp, &target).is_err() {
                        let _ = std::fs::remove_file(&target);
                        std::fs::rename(&tmp, &target)
                            .map_err(|e| format!("Replace {name} failed (is it in use?): {e}"))?;
                    }
                    copied.push(target);
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(extract_dir);
    let _ = std::fs::remove_file(zip_path);
    if copied.is_empty() {
        return Err("Archive did not contain expected executables".into());
    }
    Ok(copied)
}

pub async fn update_tool(
    id: ToolId,
    http: &Client,
    override_root: Option<&str>,
    on_progress: impl Fn(f32, String) + Send + Sync,
) -> Result<String, String> {
    let bin_dir = cache::shared_bin_dir();
    match id {
        ToolId::YtDlp => {
            on_progress(0.05, "Downloading latest yt-dlp…".into());
            let path = ytdlp::install_ytdlp_binary(http, override_root, |frac, msg| {
                on_progress(frac, msg);
            })
            .await?;
            let ver = first_line_version(&path, &["--version"]).unwrap_or_else(|| "latest".into());
            Ok(format!("yt-dlp updated to {ver}"))
        }
        ToolId::Ffmpeg | ToolId::Ffprobe => {
            on_progress(0.03, "Downloading FFmpeg essentials…".into());
            let zip = std::env::temp_dir().join("ppsidecar_ffmpeg.zip");
            let ext_dir = std::env::temp_dir().join("ppsidecar_ffmpeg_extract");
            download_to_file(
                http,
                "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip",
                &zip,
                |frac, msg| on_progress(frac * 0.85, msg.to_string()),
            )
            .await?;
            on_progress(0.9, "Extracting ffmpeg.exe & ffprobe.exe…".into());
            extract_zip_exe(&zip, &ext_dir, &["ffmpeg.exe", "ffprobe.exe"], &bin_dir)?;
            let ff = bin_dir.join("ffmpeg.exe");
            let ver = first_line_version(&ff.to_string_lossy(), &["-version"])
                .unwrap_or_else(|| "latest".into());
            Ok(format!("FFmpeg updated to {ver}"))
        }
        ToolId::Deno => {
            on_progress(0.03, "Downloading latest Deno…".into());
            let zip = std::env::temp_dir().join("ppsidecar_deno.zip");
            let ext_dir = std::env::temp_dir().join("ppsidecar_deno_extract");
            download_to_file(
                http,
                "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-pc-windows-msvc.zip",
                &zip,
                |frac, msg| on_progress(frac * 0.88, msg.to_string()),
            )
            .await?;
            on_progress(0.92, "Extracting deno.exe…".into());
            extract_zip_exe(&zip, &ext_dir, &["deno.exe"], &bin_dir)?;
            let deno = bin_dir.join("deno.exe");
            let ver = first_line_version(&deno.to_string_lossy(), &["--version"])
                .unwrap_or_else(|| "latest".into());
            Ok(format!("Deno updated to {ver}"))
        }
        ToolId::Rembg => {
            let py = removebg::detect_rembg_python()
                .ok_or_else(|| "Python not found on this machine".to_string())?;
            on_progress(0.25, "Upgrading rembg via pip…".into());
            let out = hidden_cmd(&py)
                .args(["-m", "pip", "install", "--upgrade", "rembg"])
                .output()
                .map_err(|e| format!("Failed to run pip: {e}"))?;
            if !out.status.success() {
                let err = String::from_utf8_lossy(&out.stderr);
                return Err(format!("pip upgrade failed: {}", err.trim()));
            }
            let ver = first_line_version(
                &py,
                &["-c", "import importlib.metadata as m; print(m.version('rembg'))"],
            )
            .unwrap_or_else(|| "latest".into());
            Ok(format!("rembg updated to {ver}"))
        }
    }
}
