use std::path::PathBuf;

const MANIFEST_XML: &str = include_str!("../../premiere-bridge/CSXS/manifest.xml");
const INDEX_HTML: &str = include_str!("../../premiere-bridge/index.html");
const CLIENT_JS: &str = include_str!("../../premiere-bridge/client.js");
const HOST_JSX: &str = include_str!("../../premiere-bridge/host.jsx");

pub fn bridge_dest_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|appdata| {
        PathBuf::from(appdata)
            .join("Adobe")
            .join("CEP")
            .join("extensions")
            .join("com.asdk.ppsidecar.bridge")
    })
}

pub fn is_bridge_installed() -> bool {
    let Some(dest) = bridge_dest_dir() else {
        return false;
    };
    dest.join("CSXS").join("manifest.xml").is_file()
        && dest.join("index.html").is_file()
        && dest.join("client.js").is_file()
        && dest.join("host.jsx").is_file()
}

pub fn install_bridge() -> Result<PathBuf, String> {
    let dest = bridge_dest_dir()
        .ok_or_else(|| "APPDATA environment variable is not set".to_string())?;

    let csxs_dir = dest.join("CSXS");
    std::fs::create_dir_all(&csxs_dir)
        .map_err(|e| format!("Failed to create bridge directory: {e}"))?;

    std::fs::write(csxs_dir.join("manifest.xml"), MANIFEST_XML)
        .map_err(|e| format!("Failed to write manifest.xml: {e}"))?;
    std::fs::write(dest.join("index.html"), INDEX_HTML)
        .map_err(|e| format!("Failed to write index.html: {e}"))?;
    std::fs::write(dest.join("client.js"), CLIENT_JS)
        .map_err(|e| format!("Failed to write client.js: {e}"))?;
    std::fs::write(dest.join("host.jsx"), HOST_JSX)
        .map_err(|e| format!("Failed to write host.jsx: {e}"))?;

    crate::platform::win32::enable_csxs_player_debug_mode()?;

    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_bridge_assets_are_present() {
        assert!(MANIFEST_XML.contains("com.asdk.ppsidecar.bridge"));
        assert!(INDEX_HTML.contains("PPSidecar Bridge"));
        assert!(CLIENT_JS.contains("import-queue.json"));
        assert!(HOST_JSX.contains("ppsImportFiles"));
    }
}
