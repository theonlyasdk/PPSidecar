use crate::cache;
use crate::tools::{python_env, video_convert, ytdlp};
use reqwest::Client;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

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

    // python / rembg (checks ASDK venv, ASDK Shared Python, and local Pythons)
    if let Some(info) = python_env::detect_rembg_python() {
        out.push(ToolInfo {
            id: ToolId::Rembg,
            installed: true,
            version: Some(format!("{} · {}", info.version, info.source)),
            byte_size: file_size_of(&info.exe),
            path: Some(info.exe),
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

    // Fast path: Windows built-in bsdtar
    let tar_ok = hidden_cmd("tar.exe")
        .arg("-xf")
        .arg(zip_path)
        .arg("-C")
        .arg(extract_dir)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);

    if !tar_ok {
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

#[derive(Debug, Clone)]
pub struct VersionCheck {
    pub installed: Option<String>,
    pub latest: Option<String>,
    pub up_to_date: bool,
}

pub fn normalize_version_tag(v: &str) -> String {
    v.trim()
        .trim_start_matches('v')
        .trim_start_matches('V')
        .trim()
        .to_string()
}

pub fn versions_match(installed: &str, latest: &str) -> bool {
    let a = normalize_version_tag(installed);
    let b = normalize_version_tag(latest);
    !a.is_empty() && !b.is_empty() && a.eq_ignore_ascii_case(&b)
}

async fn fetch_github_latest_tag(http: &Client, repo: &str) -> Option<String> {
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let resp = http
        .get(&url)
        .header("User-Agent", "PPSidecar/0.4.0")
        .header("Accept", "application/vnd.github+json")
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let json: serde_json::Value = resp.json().await.ok()?;
    json.get("tag_name")
        .and_then(|v| v.as_str())
        .map(normalize_version_tag)
        .filter(|s| !s.is_empty())
}

pub async fn check_latest_version(
    id: ToolId,
    http: &Client,
    override_root: Option<&str>,
) -> VersionCheck {
    match id {
        ToolId::YtDlp => {
            let installed = ytdlp::detect_ytdlp(override_root)
                .and_then(|p| first_line_version(&p, &["--version"]));
            let latest = fetch_github_latest_tag(http, "yt-dlp/yt-dlp").await;
            let up_to_date = matches!((&installed, &latest), (Some(a), Some(b)) if versions_match(a, b));
            VersionCheck { installed, latest, up_to_date }
        }
        ToolId::Deno => {
            let installed = detect_deno().and_then(|p| first_line_version(&p, &["--version"]));
            let latest = fetch_github_latest_tag(http, "denoland/deno").await;
            let up_to_date = matches!((&installed, &latest), (Some(a), Some(b)) if versions_match(a, b));
            VersionCheck { installed, latest, up_to_date }
        }
        ToolId::Ffmpeg | ToolId::Ffprobe => {
            let installed = video_convert::detect_ffmpeg()
                .and_then(|(ff, _)| first_line_version(&ff, &["-version"]));
            let latest = match http
                .get("https://www.gyan.dev/ffmpeg/builds/release-version")
                .header("User-Agent", "PPSidecar/0.4.0")
                .timeout(std::time::Duration::from_secs(10))
                .send()
                .await
            {
                Ok(r) if r.status().is_success() => r
                    .text()
                    .await
                    .ok()
                    .map(|s| normalize_version_tag(&s))
                    .filter(|s| !s.is_empty()),
                _ => None,
            };
            let up_to_date = matches!((&installed, &latest), (Some(a), Some(b)) if versions_match(a, b));
            VersionCheck { installed, latest, up_to_date }
        }
        ToolId::Rembg => {
            let installed = python_env::detect_rembg_python().map(|info| info.version);
            VersionCheck {
                installed,
                latest: None,
                up_to_date: false,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_tool_versions_cleanly() {
        assert!(versions_match("2026.12.12", "2026.12.12"));
        assert!(versions_match("2.9.10", "v2.9.10"));
        assert!(versions_match("V2.9.10", "2.9.10"));
        assert!(!versions_match("2026.12.01", "2026.12.12"));
        assert!(!versions_match("N-130772-g8f210b5753-20261225", "9.1"));
        assert!(!versions_match("", "2026.12.12"));
    }
}

#[derive(Debug, Clone)]
pub struct ToolUpdateProgress {
    pub frac: f32,
    pub step: String,
    pub detail: String,
    pub log_line: Option<String>,
}

pub async fn update_tool(
    id: ToolId,
    http: &Client,
    override_root: Option<&str>,
    cancel: Arc<AtomicBool>,
    on_progress: impl Fn(ToolUpdateProgress) + Send + Sync,
) -> Result<String, String> {
    let bin_dir = cache::shared_bin_dir();
    match id {
        ToolId::YtDlp => {
            on_progress(ToolUpdateProgress {
                frac: 0.05,
                step: "Step 1/2 · Downloading yt-dlp".into(),
                detail: "Fetching latest release from GitHub…".into(),
                log_line: Some("Downloading official yt-dlp.exe from GitHub Releases…".into()),
            });
            let path = ytdlp::install_ytdlp_binary(http, override_root, |frac, msg| {
                on_progress(ToolUpdateProgress {
                    frac,
                    step: "Step 1/2 · Downloading yt-dlp".into(),
                    detail: msg,
                    log_line: None,
                });
            })
            .await?;
            if cancel.load(Ordering::Relaxed) {
                return Err("Cancelled".into());
            }
            let ver = first_line_version(&path, &["--version"]).unwrap_or_else(|| "latest".into());
            let done = format!("yt-dlp updated to {ver}");
            on_progress(ToolUpdateProgress {
                frac: 1.0,
                step: "Done".into(),
                detail: done.clone(),
                log_line: Some(format!("Installed {path} ({ver})")),
            });
            Ok(done)
        }
        ToolId::Ffmpeg | ToolId::Ffprobe => {
            on_progress(ToolUpdateProgress {
                frac: 0.03,
                step: "Step 1/2 · Downloading FFmpeg".into(),
                detail: "Fetching essentials build…".into(),
                log_line: Some("Downloading ffmpeg-release-essentials.zip…".into()),
            });
            let zip = std::env::temp_dir().join("ppsidecar_ffmpeg.zip");
            let ext_dir = std::env::temp_dir().join("ppsidecar_ffmpeg_extract");
            download_to_file(
                http,
                "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip",
                &zip,
                |frac, msg| {
                    on_progress(ToolUpdateProgress {
                        frac: frac * 0.85,
                        step: "Step 1/2 · Downloading FFmpeg".into(),
                        detail: msg.to_string(),
                        log_line: None,
                    });
                },
            )
            .await?;
            if cancel.load(Ordering::Relaxed) {
                let _ = std::fs::remove_file(&zip);
                return Err("Cancelled".into());
            }
            on_progress(ToolUpdateProgress {
                frac: 0.9,
                step: "Step 2/2 · Extracting".into(),
                detail: "Extracting ffmpeg.exe & ffprobe.exe…".into(),
                log_line: Some(format!("Extracting to {}", bin_dir.display())),
            });
            extract_zip_exe(&zip, &ext_dir, &["ffmpeg.exe", "ffprobe.exe"], &bin_dir)?;
            let ff = bin_dir.join("ffmpeg.exe");
            let ver = first_line_version(&ff.to_string_lossy(), &["-version"])
                .unwrap_or_else(|| "latest".into());
            let done = format!("FFmpeg updated to {ver}");
            on_progress(ToolUpdateProgress {
                frac: 1.0,
                step: "Done".into(),
                detail: done.clone(),
                log_line: Some(done.clone()),
            });
            Ok(done)
        }
        ToolId::Deno => {
            on_progress(ToolUpdateProgress {
                frac: 0.03,
                step: "Step 1/2 · Downloading Deno".into(),
                detail: "Fetching latest release from GitHub…".into(),
                log_line: Some("Downloading deno-x86_64-pc-windows-msvc.zip…".into()),
            });
            let zip = std::env::temp_dir().join("ppsidecar_deno.zip");
            let ext_dir = std::env::temp_dir().join("ppsidecar_deno_extract");
            download_to_file(
                http,
                "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-pc-windows-msvc.zip",
                &zip,
                |frac, msg| {
                    on_progress(ToolUpdateProgress {
                        frac: frac * 0.88,
                        step: "Step 1/2 · Downloading Deno".into(),
                        detail: msg.to_string(),
                        log_line: None,
                    });
                },
            )
            .await?;
            if cancel.load(Ordering::Relaxed) {
                let _ = std::fs::remove_file(&zip);
                return Err("Cancelled".into());
            }
            on_progress(ToolUpdateProgress {
                frac: 0.92,
                step: "Step 2/2 · Extracting".into(),
                detail: "Extracting deno.exe…".into(),
                log_line: Some(format!("Extracting to {}", bin_dir.display())),
            });
            extract_zip_exe(&zip, &ext_dir, &["deno.exe"], &bin_dir)?;
            let deno = bin_dir.join("deno.exe");
            let ver = first_line_version(&deno.to_string_lossy(), &["--version"])
                .unwrap_or_else(|| "latest".into());
            let done = format!("Deno updated to {ver}");
            on_progress(ToolUpdateProgress {
                frac: 1.0,
                step: "Done".into(),
                detail: done.clone(),
                log_line: Some(done.clone()),
            });
            Ok(done)
        }
        ToolId::Rembg => {
            let (_, msg) = python_env::ensure_python_and_rembg(http, cancel, |ev| {
                on_progress(ToolUpdateProgress {
                    frac: ev.progress,
                    step: ev.step_label,
                    detail: ev.detail,
                    log_line: ev.log_line,
                });
            })
            .await?;
            Ok(msg)
        }
    }
}
