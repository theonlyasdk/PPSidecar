use crate::cache;
use reqwest::Client;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const MANAGED_PYTHON_VERSION: &str = "3.12.10";
const PYTHON_EMBED_URL: &str =
    "https://www.python.org/ftp/python/3.12.10/python-3.12.10-embed-amd64.zip";
const GET_PIP_URL: &str = "https://bootstrap.pypa.io/get-pip.py";
const MIN_PY_ZIP_BYTES: usize = 5 * 1024 * 1024;
const MIN_GET_PIP_BYTES: usize = 100 * 1024;

#[derive(Debug, Clone)]
pub struct PythonInstallEvent {
    pub progress: f32,
    pub step_label: String,
    pub detail: String,
    pub log_line: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PythonInfo {
    pub exe: String,
    pub version: String,
    pub source: &'static str,
}

#[derive(Debug, Clone)]
struct LocalPythonCandidate {
    exe: String,
    major: u32,
    minor: u32,
    version_str: String,
}

pub fn managed_python_exe() -> PathBuf {
    cache::shared_python_dir().join(if cfg!(windows) { "python.exe" } else { "python3" })
}

pub fn managed_rembg_venv_dir() -> PathBuf {
    cache::shared_venvs_dir().join("rembg")
}

pub fn managed_rembg_venv_python() -> PathBuf {
    let dir = managed_rembg_venv_dir();
    if cfg!(windows) {
        dir.join("Scripts").join("python.exe")
    } else {
        dir.join("bin").join("python")
    }
}

pub fn is_windows_apps_stub(path: &str) -> bool {
    let lower = path.to_ascii_lowercase().replace('/', "\\");
    lower.contains("\\microsoft\\windowsapps\\")
}

pub fn parse_python_version(output: &str) -> Option<(u32, u32, u32)> {
    let tok = output
        .split_whitespace()
        .find(|t| t.chars().next().is_some_and(|c| c.is_ascii_digit()) && t.contains('.'))?;
    let mut parts = tok.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next()?.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse::<u32>().ok()?;
    let patch = parts
        .next()
        .map(|p| p.chars().take_while(|c| c.is_ascii_digit()).collect::<String>())
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0);
    Some((major, minor, patch))
}

/// `rembg` / `onnxruntime` wheels are rock-solid on 64-bit CPython 3.10..=3.13.
/// Python 3.14+ frequently lacks wheels or is explicitly excluded by `rembg`.
pub fn is_rembg_compatible_version(major: u32, minor: u32) -> bool {
    major == 3 && (10..=13).contains(&minor)
}

fn hidden_std_cmd(program: &str) -> std::process::Command {
    let mut c = std::process::Command::new(program);
    c.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

fn probe_python_executable(cmd: &str, prefix_args: &[&str]) -> Option<LocalPythonCandidate> {
    if is_windows_apps_stub(cmd) {
        return None;
    }
    let script = "import sys; print(sys.executable); print(f'{sys.version_info[0]}.{sys.version_info[1]}.{sys.version_info[2]}'); print('64' if sys.maxsize > 2**32 else '32')";
    let mut c = hidden_std_cmd(cmd);
    c.args(prefix_args).args(["-c", script]);
    let out = c.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let exe = lines.next()?.to_string();
    let ver_str = lines.next()?.to_string();
    let bits = lines.next().unwrap_or("");
    if exe.is_empty() || is_windows_apps_stub(&exe) || bits != "64" {
        return None;
    }
    if !Path::new(&exe).is_file() {
        return None;
    }
    let (major, minor, _) = parse_python_version(&ver_str)?;
    Some(LocalPythonCandidate {
        exe,
        major,
        minor,
        version_str: ver_str,
    })
}

fn verify_rembg_imports(py_exe: &str) -> Option<(String, String)> {
    let script = "import sys, rembg, PIL, onnxruntime\nimport importlib.metadata as m\nprint(f'{sys.version_info[0]}.{sys.version_info[1]}.{sys.version_info[2]}')\ntry:\n    print(m.version('rembg'))\nexcept Exception:\n    print('installed')";
    let out = hidden_std_cmd(py_exe).args(["-c", script]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let py_ver = lines.next().unwrap_or("3").to_string();
    let rembg_ver = lines.next().unwrap_or("installed").to_string();
    Some((py_ver, rembg_ver))
}

fn well_known_local_python_paths() -> Vec<String> {
    let mut paths = Vec::new();
    #[cfg(windows)]
    {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let base = PathBuf::from(local).join("Programs").join("Python");
            for dir in ["Python312", "Python313", "Python311", "Python310"] {
                let p = base.join(dir).join("python.exe");
                if p.is_file() {
                    paths.push(p.to_string_lossy().to_string());
                }
            }
        }
        for root in [
            r"C:\Python312\python.exe",
            r"C:\Python313\python.exe",
            r"C:\Python311\python.exe",
            r"C:\Python310\python.exe",
            r"C:\Program Files\Python312\python.exe",
            r"C:\Program Files\Python313\python.exe",
            r"C:\Program Files\Python311\python.exe",
            r"C:\Program Files\Python310\python.exe",
        ] {
            if Path::new(root).is_file() {
                paths.push(root.to_string());
            }
        }
    }
    paths
}

fn collect_local_pythons() -> Vec<LocalPythonCandidate> {
    let mut out: Vec<LocalPythonCandidate> = Vec::new();
    let mut push_unique = |cand: LocalPythonCandidate| {
        let lower = cand.exe.to_ascii_lowercase();
        if !out.iter().any(|x| x.exe.to_ascii_lowercase() == lower) {
            out.push(cand);
        }
    };

    // Prioritize py launcher specific compatible versions first
    for (cmd, args) in [
        ("py", vec!["-3.12"]),
        ("py", vec!["-3.13"]),
        ("py", vec!["-3.11"]),
        ("py", vec!["-3.10"]),
        ("python", vec![]),
        ("python3", vec![]),
        ("py", vec!["-3"]),
    ] {
        if let Some(c) = probe_python_executable(cmd, &args) {
            push_unique(c);
        }
    }
    for p in well_known_local_python_paths() {
        if let Some(c) = probe_python_executable(&p, &[]) {
            push_unique(c);
        }
    }
    out
}

fn find_compatible_local_python() -> Option<LocalPythonCandidate> {
    let mut cands: Vec<LocalPythonCandidate> = collect_local_pythons()
        .into_iter()
        .filter(|c| is_rembg_compatible_version(c.major, c.minor))
        .collect();

    let rank = |minor: u32| match minor {
        12 => 0,
        13 => 1,
        11 => 2,
        10 => 3,
        _ => 9,
    };
    cands.sort_by_key(|c| rank(c.minor));
    cands.into_iter().next()
}

/// Finds a working Python runtime with `rembg`, `PIL`, and `onnxruntime` installed.
pub fn detect_rembg_python() -> Option<PythonInfo> {
    // 1. Dedicated ASDK venv
    let venv_py = managed_rembg_venv_python();
    if venv_py.is_file() {
        let exe = venv_py.to_string_lossy().to_string();
        if let Some((py_ver, rembg_ver)) = verify_rembg_imports(&exe) {
            return Some(PythonInfo {
                exe,
                version: format!("rembg {rembg_ver} (Py {py_ver})"),
                source: "Managed venv",
            });
        }
    }

    // 2. Shared ASDK managed Python
    let managed_py = managed_python_exe();
    if managed_py.is_file() {
        let exe = managed_py.to_string_lossy().to_string();
        if let Some((py_ver, rembg_ver)) = verify_rembg_imports(&exe) {
            return Some(PythonInfo {
                exe,
                version: format!("rembg {rembg_ver} (Py {py_ver})"),
                source: "Managed",
            });
        }
    }

    // 3. Existing local Python installation that already has rembg
    for cand in collect_local_pythons() {
        if let Some((py_ver, rembg_ver)) = verify_rembg_imports(&cand.exe) {
            return Some(PythonInfo {
                exe: cand.exe,
                version: format!("rembg {rembg_ver} (Py {py_ver})"),
                source: "System Python",
            });
        }
    }
    None
}

/// Ensures `python312._pth` exposes `Lib\site-packages` and runs `import site` so pip works.
pub fn patch_python_pth(original: &str) -> String {
    let mut lines: Vec<String> = original
        .lines()
        .map(|l| {
            let trimmed = l.trim();
            if trimmed == "#import site" {
                "import site".to_string()
            } else {
                l.to_string()
            }
        })
        .collect();

    if !lines.iter().any(|l| l.trim().eq_ignore_ascii_case(r"Lib\site-packages") || l.trim().eq_ignore_ascii_case("Lib/site-packages")) {
        let insert_idx = lines
            .iter()
            .position(|l| l.trim() == "import site")
            .unwrap_or(lines.len());
        lines.insert(insert_idx, r"Lib\site-packages".to_string());
    }
    if !lines.iter().any(|l| l.trim() == "import site") {
        lines.push("import site".to_string());
    }
    let mut out = lines.join("\r\n");
    out.push_str("\r\n");
    out
}

#[derive(Default)]
struct PipProgressTracker {
    collected: usize,
    downloaded: usize,
    install_total: usize,
    installing_seen: bool,
    last_pkg: String,
}

impl PipProgressTracker {
    fn ingest(&mut self, line: &str) -> Option<(f32, String, String)> {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("Collecting ") {
            let pkg = rest.split_whitespace().next().unwrap_or(rest).to_string();
            self.collected += 1;
            self.last_pkg = pkg.clone();
            let frac = (0.42 + (self.collected as f32 * 0.012).min(0.14)).clamp(0.42, 0.56);
            return Some((
                frac,
                "Step 4/5 · Resolving dependencies".into(),
                format!("Collecting {pkg} ({} packages found)", self.collected),
            ));
        }
        if let Some(rest) = t.strip_prefix("Downloading ") {
            let pkg = rest.split_whitespace().next().unwrap_or(rest);
            let short = pkg.rsplit('/').next().unwrap_or(pkg);
            let size = rest
                .split('(')
                .nth(1)
                .and_then(|s| s.split(')').next())
                .unwrap_or("");
            self.downloaded += 1;
            let est_total = self.collected.max(self.downloaded + 1).max(12) as f32;
            let ratio = (self.downloaded as f32 / est_total).clamp(0.0, 1.0);
            let frac = 0.56 + ratio * 0.22;
            let detail = if size.is_empty() {
                format!("Downloading {short} ({})", self.downloaded)
            } else {
                format!("Downloading {short} ({size})")
            };
            return Some((frac, "Step 4/5 · Downloading packages".into(), detail));
        }
        if let Some(rest) = t.strip_prefix("Using cached ") {
            let pkg = rest.split_whitespace().next().unwrap_or(rest);
            let short = pkg.rsplit('/').next().unwrap_or(pkg);
            self.downloaded += 1;
            let est_total = self.collected.max(self.downloaded + 1).max(12) as f32;
            let ratio = (self.downloaded as f32 / est_total).clamp(0.0, 1.0);
            let frac = 0.56 + ratio * 0.22;
            return Some((
                frac,
                "Step 4/5 · Using cached packages".into(),
                format!("Cached {short}"),
            ));
        }
        if let Some(rest) = t.strip_prefix("Installing collected packages:") {
            let count = rest.split(',').filter(|s| !s.trim().is_empty()).count();
            self.install_total = count;
            self.installing_seen = true;
            return Some((
                0.82,
                "Step 4/5 · Installing packages".into(),
                format!("Installing {count} package(s)…"),
            ));
        }
        if t.starts_with("Successfully installed ") {
            return Some((
                0.93,
                "Step 4/5 · Packages installed".into(),
                if self.install_total > 0 {
                    format!("Installed {} package(s)", self.install_total)
                } else {
                    "All packages installed".into()
                },
            ));
        }
        None
    }
}

fn format_mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
}

fn format_eta(secs: f32) -> String {
    if !secs.is_finite() || secs <= 0.5 {
        return String::new();
    }
    let s = secs.round() as u64;
    if s < 60 {
        format!("{s}s left")
    } else {
        format!("{}m {:02}s left", s / 60, s % 60)
    }
}

async fn download_bytes_with_progress(
    http: &Client,
    url: &str,
    label: &str,
    step_label: &str,
    prog_start: f32,
    prog_end: f32,
    cancel: &Arc<AtomicBool>,
    on_event: &(impl Fn(PythonInstallEvent) + Send + Sync),
) -> Result<Vec<u8>, String> {
    let mut resp = http
        .get(url)
        .header("User-Agent", crate::providers::BROWSER_UA)
        .timeout(std::time::Duration::from_secs(180))
        .send()
        .await
        .map_err(|e| format!("{label} download failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("{label} returned HTTP {}", resp.status().as_u16()));
    }
    let total = resp.content_length().unwrap_or(0);
    let mut buf = Vec::with_capacity(if total > 0 {
        total as usize
    } else {
        2 * 1024 * 1024
    });
    let started = Instant::now();
    let mut last_emit = Instant::now() - std::time::Duration::from_secs(1);

    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("{label} stream error: {e}"))?
    {
        if cancel.load(Ordering::Relaxed) {
            return Err("Cancelled".into());
        }
        buf.extend_from_slice(&chunk);
        if last_emit.elapsed().as_millis() >= 100 || (total > 0 && buf.len() as u64 >= total) {
            last_emit = Instant::now();
            let elapsed = started.elapsed().as_secs_f32().max(0.05);
            let bps = buf.len() as f32 / elapsed;
            let mbps = bps / (1024.0 * 1024.0);
            let (frac, detail) = if total > 0 {
                let r = (buf.len() as f32 / total as f32).clamp(0.0, 1.0);
                let eta = if bps > 1.0 {
                    format_eta((total.saturating_sub(buf.len() as u64)) as f32 / bps)
                } else {
                    String::new()
                };
                let mut d = format!(
                    "{} / {}  ·  {:.1} MB/s",
                    format_mb(buf.len() as u64),
                    format_mb(total),
                    mbps
                );
                if !eta.is_empty() {
                    d.push_str(&format!("  ·  {eta}"));
                }
                (prog_start + r * (prog_end - prog_start), d)
            } else {
                (
                    prog_start + (prog_end - prog_start) * 0.5,
                    format!("{}  ·  {:.1} MB/s", format_mb(buf.len() as u64), mbps),
                )
            };
            on_event(PythonInstallEvent {
                progress: frac,
                step_label: step_label.into(),
                detail,
                log_line: None,
            });
        }
    }
    Ok(buf)
}

async fn run_command_streaming(
    program: &str,
    args: &[&str],
    cwd: Option<&Path>,
    cancel: &Arc<AtomicBool>,
    mut on_line: impl FnMut(String),
) -> Result<(i32, Vec<String>), String> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .env("PYTHONUNBUFFERED", "1")
        .env("PYTHONUTF8", "1")
        .env("PYTHONIOENCODING", "utf-8")
        .env("PIP_DISABLE_PIP_VERSION_CHECK", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(d) = cwd {
        cmd.current_dir(d);
    }
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to run {program}: {e}"))?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    if let Some(out) = stdout {
        let tx = tx.clone();
        tokio::spawn(async move {
            let mut reader = BufReader::new(out);
            let mut buf = Vec::with_capacity(512);
            loop {
                buf.clear();
                match reader.read_until(b'\n', &mut buf).await {
                    Ok(0) => break,
                    Ok(_) => {
                        let s = String::from_utf8_lossy(&buf).trim_end_matches(&['\r', '\n'][..]).to_string();
                        if !s.is_empty() {
                            let _ = tx.send(s);
                        }
                    }
                    Err(_) => break,
                }
            }
        });
    }
    if let Some(err) = stderr {
        let tx = tx.clone();
        tokio::spawn(async move {
            let mut reader = BufReader::new(err);
            let mut buf = Vec::with_capacity(512);
            loop {
                buf.clear();
                match reader.read_until(b'\n', &mut buf).await {
                    Ok(0) => break,
                    Ok(_) => {
                        let s = String::from_utf8_lossy(&buf).trim_end_matches(&['\r', '\n'][..]).to_string();
                        if !s.is_empty() {
                            let _ = tx.send(s);
                        }
                    }
                    Err(_) => break,
                }
            }
        });
    }
    drop(tx);

    let mut tail = Vec::new();
    while let Some(line) = rx.recv().await {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill().await;
            return Err("Cancelled".into());
        }
        on_line(line.clone());
        tail.push(line);
        if tail.len() > 80 {
            tail.remove(0);
        }
    }

    let status = child.wait().await.map_err(|e| e.to_string())?;
    if cancel.load(Ordering::Relaxed) {
        return Err("Cancelled".into());
    }
    Ok((status.code().unwrap_or(-1), tail))
}

async fn extract_zip_dir(zip_path: &Path, dest_dir: &Path) -> Result<(), String> {
    let _ = tokio::fs::remove_dir_all(dest_dir).await;
    tokio::fs::create_dir_all(dest_dir)
        .await
        .map_err(|e| format!("Failed to create extract folder: {e}"))?;

    // Fast path: Windows built-in bsdtar (`tar.exe -xf`)
    let mut tar_cmd = Command::new("tar.exe");
    tar_cmd
        .arg("-xf")
        .arg(zip_path)
        .arg("-C")
        .arg(dest_dir)
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    tar_cmd.creation_flags(CREATE_NO_WINDOW);
    if let Ok(out) = tar_cmd.output().await {
        if out.status.success() {
            return Ok(());
        }
    }

    // Fallback: PowerShell Expand-Archive
    let ps_cmd = format!(
        "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
        zip_path.to_string_lossy().replace('\'', "''"),
        dest_dir.to_string_lossy().replace('\'', "''"),
    );
    let mut ps = Command::new("powershell");
    ps.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &ps_cmd])
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    ps.creation_flags(CREATE_NO_WINDOW);
    let out = ps
        .output()
        .await
        .map_err(|e| format!("Failed to extract Python archive: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("Extract failed: {}", err.trim()));
    }
    Ok(())
}

async fn install_managed_python(
    http: &Client,
    cancel: &Arc<AtomicBool>,
    on_event: &(impl Fn(PythonInstallEvent) + Send + Sync),
) -> Result<String, String> {
    let py_dir = cache::shared_python_dir();
    let py_exe = managed_python_exe();

    // Reuse existing healthy managed Python with working pip.
    if py_exe.is_file() {
        let exe_str = py_exe.to_string_lossy().to_string();
        if let Ok(out) = hidden_std_cmd(&exe_str).args(["-m", "pip", "--version"]).output() {
            if out.status.success() {
                on_event(PythonInstallEvent {
                    progress: 0.34,
                    step_label: "Step 2/5 · Using managed Python".into(),
                    detail: format!("Python {MANAGED_PYTHON_VERSION} already installed"),
                    log_line: Some(format!("Reusing managed Python at {exe_str}")),
                });
                return Ok(exe_str);
            }
        }
    }

    let tmp_dir = cache::shared_dir().join("_py_tmp");
    let _ = tokio::fs::remove_dir_all(&tmp_dir).await;
    tokio::fs::create_dir_all(&tmp_dir)
        .await
        .map_err(|e| format!("Failed to create managed temp folder: {e}"))?;
    tokio::fs::create_dir_all(&py_dir)
        .await
        .map_err(|e| format!("Failed to create managed Python folder: {e}"))?;

    let zip_bytes = download_bytes_with_progress(
        http,
        PYTHON_EMBED_URL,
        &format!("Python {MANAGED_PYTHON_VERSION}"),
        &format!("Step 2/5 · Downloading Python {MANAGED_PYTHON_VERSION}"),
        0.08,
        0.22,
        cancel,
        on_event,
    )
    .await?;
    if zip_bytes.len() < MIN_PY_ZIP_BYTES || &zip_bytes[..4] != b"PK\x03\x04" {
        let _ = tokio::fs::remove_dir_all(&tmp_dir).await;
        return Err("Downloaded Python archive looks invalid or incomplete".into());
    }
    let zip_path = tmp_dir.join("python-embed.zip");
    tokio::fs::write(&zip_path, &zip_bytes)
        .await
        .map_err(|e| format!("Failed to write Python archive: {e}"))?;
    drop(zip_bytes);

    on_event(PythonInstallEvent {
        progress: 0.23,
        step_label: format!("Step 2/5 · Extracting Python {MANAGED_PYTHON_VERSION}"),
        detail: format!("Extracting to {}", py_dir.display()),
        log_line: Some(format!("Extracting Python {MANAGED_PYTHON_VERSION} to {}", py_dir.display())),
    });

    if let Err(e) = extract_zip_dir(&zip_path, &py_dir).await {
        let _ = tokio::fs::remove_dir_all(&tmp_dir).await;
        return Err(e);
    }

    // Configure python312._pth so pip and site-packages work properly.
    let pth_path = py_dir.join("python312._pth");
    if pth_path.is_file() {
        if let Ok(raw) = tokio::fs::read_to_string(&pth_path).await {
            let patched = patch_python_pth(&raw);
            tokio::fs::write(&pth_path, patched)
                .await
                .map_err(|e| format!("Failed to configure python312._pth: {e}"))?;
            on_event(PythonInstallEvent {
                progress: 0.25,
                step_label: "Step 2/5 · Configuring Python runtime".into(),
                detail: "Enabled site-packages in python312._pth".into(),
                log_line: Some("Patched python312._pth (enabled Lib\\site-packages & import site)".into()),
            });
        }
    }
    let _ = tokio::fs::create_dir_all(py_dir.join("Lib").join("site-packages")).await;

    let get_pip_bytes = download_bytes_with_progress(
        http,
        GET_PIP_URL,
        "get-pip.py",
        "Step 2/5 · Downloading pip bootstrapper",
        0.25,
        0.29,
        cancel,
        on_event,
    )
    .await?;
    if get_pip_bytes.len() < MIN_GET_PIP_BYTES
        || !get_pip_bytes.windows(3).any(|w| w == b"pip")
        || get_pip_bytes.starts_with(b"<!")
    {
        let _ = tokio::fs::remove_dir_all(&tmp_dir).await;
        return Err("Downloaded get-pip.py looks invalid".into());
    }
    let get_pip_path = tmp_dir.join("get-pip.py");
    tokio::fs::write(&get_pip_path, &get_pip_bytes)
        .await
        .map_err(|e| format!("Failed to write get-pip.py: {e}"))?;

    on_event(PythonInstallEvent {
        progress: 0.30,
        step_label: "Step 2/5 · Bootstrapping pip".into(),
        detail: "Running get-pip.py…".into(),
        log_line: Some("Running get-pip.py inside managed Python…".into()),
    });

    let exe_str = py_exe.to_string_lossy().to_string();
    let get_pip_str = get_pip_path.to_string_lossy().to_string();
    let (code, tail) = run_command_streaming(
        &exe_str,
        &[&get_pip_str, "--no-warn-script-location", "--no-input"],
        Some(&py_dir),
        cancel,
        |line| {
            on_event(PythonInstallEvent {
                progress: 0.32,
                step_label: "Step 2/5 · Bootstrapping pip".into(),
                detail: line.chars().take(72).collect(),
                log_line: Some(line),
            });
        },
    )
    .await?;
    let _ = tokio::fs::remove_dir_all(&tmp_dir).await;

    if code != 0 {
        let last = tail.last().cloned().unwrap_or_default();
        return Err(format!("pip bootstrap failed (exit {code}): {last}"));
    }

    on_event(PythonInstallEvent {
        progress: 0.35,
        step_label: "Step 2/5 · Shared Python ready".into(),
        detail: format!("Installed Python {MANAGED_PYTHON_VERSION}"),
        log_line: Some(format!("Managed Python ready at {exe_str}")),
    });
    Ok(exe_str)
}

async fn setup_local_venv(
    local: &LocalPythonCandidate,
    cancel: &Arc<AtomicBool>,
    on_event: &(impl Fn(PythonInstallEvent) + Send + Sync),
) -> Result<String, String> {
    let venv_dir = managed_rembg_venv_dir();
    let venv_py = managed_rembg_venv_python();
    let venv_str = venv_dir.to_string_lossy().to_string();
    let venv_py_str = venv_py.to_string_lossy().to_string();

    if venv_py.is_file() {
        if let Ok(out) = hidden_std_cmd(&venv_py_str).args(["-m", "pip", "--version"]).output() {
            if out.status.success() {
                return Ok(venv_py_str);
            }
        }
        let _ = tokio::fs::remove_dir_all(&venv_dir).await;
    }

    if let Some(parent) = venv_dir.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("Failed to create venv directory: {e}"))?;
    }

    on_event(PythonInstallEvent {
        progress: 0.14,
        step_label: format!("Step 2/5 · Creating venv (Python {})", local.version_str),
        detail: format!("Setting up {}", venv_dir.display()),
        log_line: Some(format!("Creating isolated venv from {} at {}", local.exe, venv_dir.display())),
    });

    let (code, tail) = run_command_streaming(
        &local.exe,
        &["-m", "venv", &venv_str],
        None,
        cancel,
        |line| {
            on_event(PythonInstallEvent {
                progress: 0.22,
                step_label: format!("Step 2/5 · Creating venv (Python {})", local.version_str),
                detail: line.chars().take(72).collect(),
                log_line: Some(line),
            });
        },
    )
    .await?;
    if code != 0 || !venv_py.is_file() {
        let last = tail.last().cloned().unwrap_or_default();
        return Err(format!("Local venv creation failed (exit {code}): {last}"));
    }

    on_event(PythonInstallEvent {
        progress: 0.34,
        step_label: "Step 2/5 · Local venv ready".into(),
        detail: format!("Using local Python {} in isolated venv", local.version_str),
        log_line: Some(format!("venv ready at {venv_py_str}")),
    });
    Ok(venv_py_str)
}

fn friendly_pip_error(tail: &[String], code: i32) -> String {
    let joined = tail.join("\n");
    let lower = joined.to_ascii_lowercase();
    if lower.contains("loadlibrary") || lower.contains("vcruntime140") || lower.contains("msvcp140") || lower.contains("dll load failed") {
        return "Missing Microsoft Visual C++ Redistributable (x64). Install it from https://aka.ms/vs/17/release/vc_redist.x64.exe and click Retry.".into();
    }
    if lower.contains("no matching distribution") && lower.contains("onnxruntime") {
        return "No compatible onnxruntime wheel was found for this Python version. Try again to use managed Python 3.12.".into();
    }
    if lower.contains("no space left") {
        return "Not enough disk space to install rembg and onnxruntime (~600 MB needed).".into();
    }
    if lower.contains("connectionerror") || lower.contains("ssl:") || lower.contains("timed out") {
        return "Network error while downloading Python packages. Check your connection and click Retry.".into();
    }
    let last = tail
        .iter()
        .rev()
        .find(|l| l.to_ascii_lowercase().contains("error"))
        .or_else(|| tail.last())
        .map(|s| s.trim())
        .unwrap_or("unknown error");
    format!("pip install failed (exit {code}): {}", last.chars().take(180).collect::<String>())
}

async fn install_rembg_into_python(
    py_exe: &str,
    upgrade_only: bool,
    cancel: &Arc<AtomicBool>,
    on_event: &(impl Fn(PythonInstallEvent) + Send + Sync),
) -> Result<(String, String), String> {
    // Step 3: Ensure pip is current
    on_event(PythonInstallEvent {
        progress: 0.36,
        step_label: "Step 3/5 · Updating pip".into(),
        detail: "Checking pip version…".into(),
        log_line: Some(format!("$ {py_exe} -m pip install --upgrade pip")),
    });
    let _ = run_command_streaming(
        py_exe,
        &["-m", "pip", "install", "--upgrade", "pip", "--no-input", "--progress-bar", "off"],
        None,
        cancel,
        |line| {
            on_event(PythonInstallEvent {
                progress: 0.39,
                step_label: "Step 3/5 · Updating pip".into(),
                detail: line.chars().take(72).collect(),
                log_line: Some(line),
            });
        },
    )
    .await?;

    // Step 4: Install / upgrade rembg[cpu], pillow, onnxruntime
    let action_word = if upgrade_only { "Upgrading" } else { "Installing" };
    on_event(PythonInstallEvent {
        progress: 0.42,
        step_label: format!("Step 4/5 · {action_word} rembg[cpu]"),
        detail: "Resolving packages (this may take 1–3 min on first install)…".into(),
        log_line: Some(format!("$ {py_exe} -m pip install --upgrade rembg[cpu] pillow onnxruntime")),
    });

    let mut tracker = PipProgressTracker::default();
    let (code, tail) = run_command_streaming(
        py_exe,
        &[
            "-m",
            "pip",
            "install",
            "--upgrade",
            "--no-input",
            "--no-warn-script-location",
            "--progress-bar",
            "off",
            "rembg[cpu]",
            "pillow",
            "onnxruntime",
        ],
        None,
        cancel,
        |line| {
            let update = tracker.ingest(&line);
            let (frac, step, detail) = update.unwrap_or_else(|| {
                (
                    if tracker.installing_seen { 0.86 } else { 0.50 },
                    format!("Step 4/5 · {action_word} rembg[cpu]"),
                    line.chars().take(72).collect(),
                )
            });
            on_event(PythonInstallEvent {
                progress: frac,
                step_label: step,
                detail,
                log_line: Some(line),
            });
        },
    )
    .await?;

    if code != 0 {
        return Err(friendly_pip_error(&tail, code));
    }

    // Step 5: Verify imports cleanly
    on_event(PythonInstallEvent {
        progress: 0.95,
        step_label: "Step 5/5 · Verifying installation".into(),
        detail: "Importing rembg, Pillow, and ONNX Runtime…".into(),
        log_line: Some("Verifying imports: rembg, PIL, onnxruntime".into()),
    });
    let verify_out = hidden_std_cmd(py_exe)
        .args([
            "-c",
            "import sys, rembg, PIL, onnxruntime; import importlib.metadata as m; print(f'{sys.version_info[0]}.{sys.version_info[1]}.{sys.version_info[2]}'); print(m.version('rembg'))",
        ])
        .output()
        .map_err(|e| format!("Verification failed to start: {e}"))?;
    if !verify_out.status.success() {
        let err = String::from_utf8_lossy(&verify_out.stderr);
        let err_lines: Vec<String> = err.lines().map(String::from).collect();
        return Err(friendly_pip_error(&err_lines, verify_out.status.code().unwrap_or(-1)));
    }
    let stdout = String::from_utf8_lossy(&verify_out.stdout);
    let mut lines = stdout.lines().map(str::trim).filter(|l| !l.is_empty());
    let py_ver = lines.next().unwrap_or("3.12").to_string();
    let rembg_ver = lines.next().unwrap_or("latest").to_string();
    Ok((py_ver, rembg_ver))
}

/// Fully autonomous Python + rembg installer/updater:
/// 1. If `rembg` is already working, upgrades it in place.
/// 2. Else uses a compatible local Python (3.10..=3.13, 64-bit, skipping WindowsApps stubs) inside
///    an isolated venv at `%LOCALAPPDATA%\ASDK\Shared\venvs\rembg`.
/// 3. If no compatible local Python exists (or venv/pip fails), automatically downloads & configures
///    Python 3.12.10 inside `%LOCALAPPDATA%\ASDK\Shared\python` and installs `rembg[cpu]` there.
pub async fn ensure_python_and_rembg(
    http: &Client,
    cancel: Arc<AtomicBool>,
    on_event: impl Fn(PythonInstallEvent) + Send + Sync,
) -> Result<(PythonInfo, String), String> {
    on_event(PythonInstallEvent {
        progress: 0.03,
        step_label: "Step 1/5 · Checking Python environments".into(),
        detail: "Scanning local Python installs…".into(),
        log_line: Some("Scanning for existing Python / rembg installations…".into()),
    });

    if let Some(existing) = detect_rembg_python() {
        on_event(PythonInstallEvent {
            progress: 0.12,
            step_label: format!("Step 2/5 · Found {} ({})", existing.source, existing.version),
            detail: existing.exe.clone(),
            log_line: Some(format!("Using existing {} at {}", existing.source, existing.exe)),
        });
        let (py_ver, rembg_ver) =
            install_rembg_into_python(&existing.exe, true, &cancel, &on_event).await?;
        let info = PythonInfo {
            exe: existing.exe,
            version: format!("rembg {rembg_ver} (Py {py_ver})"),
            source: existing.source,
        };
        let msg = format!("rembg {rembg_ver} ready ({}, Python {py_ver})", info.source);
        on_event(PythonInstallEvent {
            progress: 1.0,
            step_label: "Done".into(),
            detail: msg.clone(),
            log_line: Some(msg.clone()),
        });
        return Ok((info, msg));
    }

    if cancel.load(Ordering::Relaxed) {
        return Err("Cancelled".into());
    }

    // Look for compatible local Python (skipping WindowsApps stubs and 3.14+).
    let local_opt = find_compatible_local_python();
    let mut used_local_venv = false;
    let py_exe = if let Some(ref local) = local_opt {
        on_event(PythonInstallEvent {
            progress: 0.08,
            step_label: format!("Step 1/5 · Found local Python {}", local.version_str),
            detail: local.exe.clone(),
            log_line: Some(format!("Found compatible local Python {} at {}", local.version_str, local.exe)),
        });
        match setup_local_venv(local, &cancel, &on_event).await {
            Ok(exe) => {
                used_local_venv = true;
                exe
            }
            Err(e) if e == "Cancelled" => return Err(e),
            Err(e) => {
                on_event(PythonInstallEvent {
                    progress: 0.08,
                    step_label: "Step 2/5 · Falling back to managed Python".into(),
                    detail: "Local venv failed; downloading Python 3.12.10…".into(),
                    log_line: Some(format!("Local venv failed ({e}); installing standalone Python…")),
                });
                install_managed_python(http, &cancel, &on_event).await?
            }
        }
    } else {
        on_event(PythonInstallEvent {
            progress: 0.07,
            step_label: "Step 1/5 · No compatible local Python".into(),
            detail: format!("Installing Python {MANAGED_PYTHON_VERSION}…"),
            log_line: Some("No compatible local Python (3.10-3.13, 64-bit) found; installing standalone Python 3.12…".into()),
        });
        install_managed_python(http, &cancel, &on_event).await?
    };

    match install_rembg_into_python(&py_exe, false, &cancel, &on_event).await {
        Ok((py_ver, rembg_ver)) => {
            let source = if used_local_venv { "Managed venv" } else { "Managed" };
            let info = PythonInfo {
                exe: py_exe,
                version: format!("rembg {rembg_ver} (Py {py_ver})"),
                source,
            };
            let msg = format!("rembg {rembg_ver} ready ({source}, Python {py_ver})");
            on_event(PythonInstallEvent {
                progress: 1.0,
                step_label: "Done".into(),
                detail: msg.clone(),
                log_line: Some(msg.clone()),
            });
            Ok((info, msg))
        }
        Err(e) if e == "Cancelled" => Err(e),
        Err(first_err) if used_local_venv => {
            // Automatic fallback: if local Python venv hit an issue, install standalone Python 3.12.10 in ASDK Shared and retry!
            on_event(PythonInstallEvent {
                progress: 0.08,
                step_label: "Step 2/5 · Retrying with Python 3.12".into(),
                detail: "Local Python venv failed; installing standalone runtime…".into(),
                log_line: Some(format!("Retrying with managed Python 3.12.10 after local error: {first_err}")),
            });
            let managed_exe = install_managed_python(http, &cancel, &on_event).await?;
            let (py_ver, rembg_ver) =
                install_rembg_into_python(&managed_exe, false, &cancel, &on_event).await?;
            let info = PythonInfo {
                exe: managed_exe,
                version: format!("rembg {rembg_ver} (Py {py_ver})"),
                source: "Managed",
            };
            let msg = format!("rembg {rembg_ver} ready (Python {py_ver})");
            on_event(PythonInstallEvent {
                progress: 1.0,
                step_label: "Done".into(),
                detail: msg.clone(),
                log_line: Some(msg.clone()),
            });
            Ok((info, msg))
        }
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_windows_apps_stubs_and_filters_python_versions() {
        assert!(is_windows_apps_stub(
            r"C:\Users\Alice\AppData\Local\Microsoft\WindowsApps\python.exe"
        ));
        assert!(!is_windows_apps_stub(
            r"C:\Users\Alice\AppData\Local\ASDK\Shared\python\python.exe"
        ));
        assert_eq!(parse_python_version("Python 3.12.10"), Some((3, 12, 10)));
        assert_eq!(parse_python_version("3.14.7"), Some((3, 14, 7)));
        assert!(is_rembg_compatible_version(3, 12));
        assert!(is_rembg_compatible_version(3, 13));
        assert!(!is_rembg_compatible_version(3, 14));
        assert!(!is_rembg_compatible_version(3, 9));
    }

    #[test]
    fn patches_python_embed_pth_idempotently() {
        let raw = "python312.zip\r\n.\r\n\r\n# Uncomment to run site.main() automatically\r\n#import site\r\n";
        let once = patch_python_pth(raw);
        assert!(once.contains(r"Lib\site-packages"));
        assert!(once.contains("\r\nimport site\r\n"));
        assert!(!once.contains("#import site"));
        let twice = patch_python_pth(&once);
        assert_eq!(once, twice);
    }

    #[test]
    fn tracks_pip_install_progress_accurately() {
        let mut t = PipProgressTracker::default();
        let (f1, s1, d1) = t.ingest("Collecting rembg[cpu]").unwrap();
        assert!(f1 > 0.4 && s1.contains("4/5") && d1.contains("rembg"));
        let (f2, _, d2) = t.ingest("Downloading onnxruntime-1.20.1-cp312-win_amd64.whl (11.2 MB)").unwrap();
        assert!(f2 > f1 && d2.contains("11.2 MB"));
        let (f3, _, d3) = t.ingest("Installing collected packages: numpy, pillow, onnxruntime, rembg").unwrap();
        assert!(f3 >= 0.82 && d3.contains("4 package"));
        let (f4, _, _) = t.ingest("Successfully installed numpy pillow onnxruntime rembg").unwrap();
        assert!(f4 >= 0.92);
    }
}
