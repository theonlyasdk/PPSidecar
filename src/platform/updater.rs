use reqwest::Client;
use serde::Deserialize;
use std::time::Duration;

const REPO_LATEST_URL: &str = "https://api.github.com/repos/theonlyasdk/PPSidecar/releases/latest";

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub version: String,
    pub release_url: String,
    pub asset_url: Option<String>,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: Option<String>,
    html_url: Option<String>,
    assets: Option<Vec<GhAsset>>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: Option<String>,
    browser_download_url: Option<String>,
}

fn parse_semver(tag: &str) -> Option<(u32, u32, u32)> {
    let cleaned = tag.trim().trim_start_matches(['v', 'V']);
    let core = cleaned.split('-').next()?;
    let mut parts = core.split('.');
    let maj = parts.next()?.parse().ok()?;
    let min = parts.next().unwrap_or("0").parse().ok()?;
    let pat = parts.next().unwrap_or("0").parse().ok()?;
    Some((maj, min, pat))
}

pub fn is_newer(remote_tag: &str, current_version: &str) -> bool {
    match (parse_semver(remote_tag), parse_semver(current_version)) {
        (Some(r), Some(c)) => r > c,
        _ => false,
    }
}

pub async fn check_for_update(client: &Client) -> Result<Option<UpdateInfo>, String> {
    let resp = client
        .get(REPO_LATEST_URL)
        .header("User-Agent", format!("PPSidecar/{}", env!("CARGO_PKG_VERSION")))
        .header("Accept", "application/vnd.github+json")
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if resp.status().as_u16() == 404 {
        // No releases published yet.
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Err(format!("GitHub API HTTP {}", resp.status().as_u16()));
    }

    let rel: GhRelease = resp.json().await.map_err(|e| e.to_string())?;
    let tag = rel.tag_name.unwrap_or_default();
    if !is_newer(&tag, env!("CARGO_PKG_VERSION")) {
        return Ok(None);
    }
    let release_url = rel
        .html_url
        .unwrap_or_else(|| "https://github.com/theonlyasdk/PPSidecar/releases".to_string());
    let asset_url = rel.assets.and_then(|assets| {
        assets
            .into_iter()
            .find(|a| {
                a.name
                    .as_deref()
                    .map(|n| n.to_lowercase().ends_with(".exe"))
                    .unwrap_or(false)
            })
            .and_then(|a| a.browser_download_url)
    });

    Ok(Some(UpdateInfo {
        version: tag.trim_start_matches(['v', 'V']).to_string(),
        release_url,
        asset_url,
    }))
}

/// Downloads the new exe and spawns a detached helper script that replaces the running
/// binary once this process exits, then relaunches it.
#[cfg(windows)]
pub async fn download_and_install(client: &Client, asset_url: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let current_exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let resp = client
        .get(asset_url)
        .header("User-Agent", format!("PPSidecar/{}", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(60))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("Download failed (HTTP {})", resp.status().as_u16()));
    }
    let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
    if bytes.len() < 2 || &bytes[..2] != b"MZ" {
        return Err("Downloaded file is not a valid Windows executable".into());
    }

    let tmp_dir = std::env::temp_dir().join("ppsidecar-update");
    std::fs::create_dir_all(&tmp_dir).map_err(|e| e.to_string())?;
    let new_exe = tmp_dir.join("PPSidecar-new.exe");
    std::fs::write(&new_exe, &bytes).map_err(|e| e.to_string())?;

    let script = tmp_dir.join("apply-update.cmd");
    let pid = std::process::id();
    let cmd_body = format!(
        "@echo off\r\n\
set \"PID={pid}\"\r\n\
set \"NEW={}\"\r\n\
set \"DST={}\"\r\n\
:wait\r\n\
tasklist /FI \"PID eq %PID%\" 2>NUL | find \"%PID%\" >NUL\r\n\
if not errorlevel 1 (\r\n\
  timeout /t 1 /nobreak >NUL\r\n\
  goto wait\r\n\
)\r\n\
copy /Y \"%NEW%\" \"%DST%\" >NUL\r\n\
start \"\" \"%DST%\"\r\n\
del /Q \"%NEW%\" >NUL 2>&1\r\n\
del /Q \"%~f0\" >NUL 2>&1\r\n",
        new_exe.display(),
        current_exe.display()
    );
    std::fs::write(&script, cmd_body).map_err(|e| e.to_string())?;

    std::process::Command::new("cmd.exe")
        .args(["/C", &script.to_string_lossy()])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Failed to launch updater: {e}"))?;

    Ok(())
}

#[cfg(not(windows))]
pub async fn download_and_install(_client: &Client, _asset_url: &str) -> Result<(), String> {
    Err("Self-update is only supported on Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_tags() {
        assert!(is_newer("v0.4.0", "0.3.0"));
        assert!(is_newer("1.0.0", "0.9.9"));
        assert!(!is_newer("v0.3.0", "0.3.0"));
        assert!(!is_newer("v0.2.9", "0.3.0"));
    }
}
