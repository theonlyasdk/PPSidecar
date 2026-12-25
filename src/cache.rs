use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::fs;
use tokio::sync::Mutex;

const INDEX_FILE: &str = "index.json";
const MAX_IMAGE_BYTES: usize = 35 * 1024 * 1024;
const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

fn index_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheEntryMeta {
    pub url: String,
    pub file_name: String,
    pub local_path: String,
    pub byte_size: u64,
    pub mime_type: String,
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub source: String,
    pub query: String,
    #[serde(default)]
    pub used_thumb: bool,
    pub last_used_at: u64,
}

#[derive(Debug, Clone, Default)]
pub struct CacheStats {
    #[allow(dead_code)]
    pub root_path: String,
    pub file_count: usize,
    pub total_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct CacheRequest {
    pub sub_module: String,
    pub url: String,
    pub thumb_url: Option<String>,
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub source: String,
    pub query: String,
    pub override_root: Option<String>,
}

#[derive(Debug, Clone)]
pub struct CacheResult {
    pub local_path: String,
    pub file_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportQueueItem {
    pub id: String,
    pub local_path: String,
    pub file_name: String,
    pub byte_size: u64,
    pub created_at: u64,
    #[serde(default)]
    pub imported: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct ImportQueueFile {
    pub bin_name: String,
    pub items: Vec<ImportQueueItem>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn fnv1a_hex(input: &str) -> String {
    let mut hash: u32 = 0x811c9dc5;
    for b in input.bytes() {
        hash ^= b as u32;
        hash = hash.wrapping_mul(0x01000193);
    }
    format!("{hash:08x}")
}

pub fn slugify(input: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
        if out.len() >= 32 {
            break;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() { "asset".into() } else { trimmed }
}

pub fn sanitize_segment(seg: &str) -> String {
    let cleaned: String = seg
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if cleaned.is_empty() { "ImageGetter".into() } else { cleaned }
}

pub fn app_data_root(override_root: Option<&str>) -> PathBuf {
    if let Some(root) = override_root.map(str::trim).filter(|s| !s.is_empty()) {
        return PathBuf::from(root).join("ASDK").join("PPSidecar");
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(local).join("ASDK").join("PPSidecar");
    }
    std::env::temp_dir().join("ASDK").join("PPSidecar")
}

pub fn resolve_cache_dir(sub_module: &str, override_root: Option<&str>) -> PathBuf {
    app_data_root(override_root)
        .join(sanitize_segment(sub_module))
        .join("Cache")
}

pub fn resolve_downloads_dir(override_root: Option<&str>) -> PathBuf {
    app_data_root(override_root).join("BrowserDownloads")
}

pub fn sniff_real_image(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.len() >= 8 && &bytes[..4] == b"\x89PNG" {
        return Some(("png", "image/png"));
    }
    if bytes.len() >= 3 && bytes[0] == 0xff && bytes[1] == 0xd8 && bytes[2] == 0xff {
        return Some(("jpg", "image/jpeg"));
    }
    if bytes.len() >= 4 && &bytes[..3] == b"GIF" {
        return Some(("gif", "image/gif"));
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(("webp", "image/webp"));
    }
    None
}

fn origin_referer(url: &str) -> Option<String> {
    let parsed = reqwest::Url::parse(url).ok()?;
    let host = parsed.host_str()?;
    let mut origin = format!("{}://{}", parsed.scheme(), host);
    if let Some(port) = parsed.port() {
        origin.push_str(&format!(":{port}"));
    }
    origin.push('/');
    Some(origin)
}

pub async fn fetch_image_bytes(
    client: &Client,
    url: &str,
    max_bytes: usize,
) -> Result<(Vec<u8>, &'static str, &'static str), String> {
    let parsed = reqwest::Url::parse(url).map_err(|_| "Invalid image URL".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("Only HTTP(S) image URLs are supported".into());
    }

    let ua = if url.contains("wikimedia.org") || url.contains("wikipedia.org") {
        "PPSidecar/0.3.0 (https://github.com/theonlyasdk/PPSidecar)"
    } else {
        BROWSER_UA
    };

    let mut req = client
        .get(url)
        .header("User-Agent", ua)
        .header("Accept", "image/webp,image/png,image/jpeg,image/gif,*/*;q=0.8")
        .timeout(Duration::from_secs(16));

    if let Some(referer) = origin_referer(url) {
        req = req.header("Referer", referer);
    }

    let mut resp = req.send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }

    if let Some(len) = resp.content_length() {
        if len as usize > max_bytes {
            return Err(format!("Image exceeds {} MB limit", max_bytes / (1024 * 1024)));
        }
    }

    let ct = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_lowercase();
    if ct.starts_with("text/") || ct.contains("application/json") || ct.contains("application/xml") {
        let short = ct.split(';').next().unwrap_or(&ct);
        return Err(format!("Non-image response ({short})"));
    }

    let mut bytes = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
        if bytes.len().saturating_add(chunk.len()) > max_bytes {
            return Err(format!("Image exceeds {} MB limit", max_bytes / (1024 * 1024)));
        }
        bytes.extend_from_slice(&chunk);
    }

    let (ext, mime) =
        sniff_real_image(&bytes).ok_or_else(|| "Response is not a valid image file".to_string())?;
    Ok((bytes, ext, mime))
}

async fn load_index(dir: &Path) -> HashMap<String, CacheEntryMeta> {
    let idx_path = dir.join(INDEX_FILE);
    match fs::read_to_string(&idx_path).await {
        Ok(raw) => serde_json::from_str(&raw).unwrap_or_default(),
        Err(_) => HashMap::new(),
    }
}

async fn save_index(dir: &Path, index: &HashMap<String, CacheEntryMeta>) {
    let idx_path = dir.join(INDEX_FILE);
    if let Ok(json) = serde_json::to_string_pretty(index) {
        let tmp_name = format!("{INDEX_FILE}.{}.{}.tmp", std::process::id(), now_ms());
        let tmp_path = dir.join(tmp_name);
        if fs::write(&tmp_path, &json).await.is_ok() {
            if fs::rename(&tmp_path, &idx_path).await.is_err() {
                let _ = fs::write(&idx_path, &json).await;
                let _ = fs::remove_file(&tmp_path).await;
            }
        } else {
            let _ = fs::write(&idx_path, &json).await;
        }
    }
}

pub async fn lookup_many(
    sub_module: &str,
    urls: &[String],
    override_root: Option<&str>,
) -> HashMap<String, String> {
    let dir = resolve_cache_dir(sub_module, override_root);
    let _guard = index_lock().lock().await;
    let index = load_index(&dir).await;
    let mut out = HashMap::new();
    for url in urls {
        if let Some(entry) = index.get(url) {
            if fs::metadata(&entry.local_path).await.is_ok() {
                out.insert(url.clone(), entry.local_path.clone());
            }
        }
    }
    out
}

pub async fn ensure_cached(client: &Client, req: CacheRequest) -> Result<CacheResult, String> {
    let dir = resolve_cache_dir(&req.sub_module, req.override_root.as_deref());
    fs::create_dir_all(&dir).await.map_err(|e| e.to_string())?;

    {
        let _guard = index_lock().lock().await;
        let mut index = load_index(&dir).await;
        if let Some(existing) = index.get(&req.url).cloned() {
            if fs::metadata(&existing.local_path).await.is_ok() {
                if let Some(e) = index.get_mut(&req.url) {
                    e.last_used_at = now_ms();
                }
                save_index(&dir, &index).await;
                return Ok(CacheResult {
                    local_path: existing.local_path,
                    file_name: existing.file_name,
                });
            }
        }
    }

    let mut used_thumb = false;
    let (bytes, ext, mime_str) = match fetch_image_bytes(client, &req.url, MAX_IMAGE_BYTES).await {
        Ok(ok) => ok,
        Err(first_err) => {
            if let Some(thumb) = req.thumb_url.as_deref().filter(|t| !t.is_empty() && *t != req.url) {
                match fetch_image_bytes(client, thumb, MAX_IMAGE_BYTES).await {
                    Ok(ok) => {
                        used_thumb = true;
                        ok
                    }
                    Err(_) => return Err(first_err),
                }
            } else {
                return Err(first_err);
            }
        }
    };

    let mime_type = mime_str.to_string();
    let file_name = format!("{}-{}.{}", slugify(&req.title), fnv1a_hex(&req.url), ext);
    let full_path = dir.join(&file_name);

    fs::write(&full_path, &bytes).await.map_err(|e| e.to_string())?;
    let local_path = full_path.to_string_lossy().to_string();

    {
        let _guard = index_lock().lock().await;
        let mut index = load_index(&dir).await;
        index.insert(
            req.url.clone(),
            CacheEntryMeta {
                url: req.url,
                file_name: file_name.clone(),
                local_path: local_path.clone(),
                byte_size: bytes.len() as u64,
                mime_type: mime_type.clone(),
                title: req.title,
                width: req.width,
                height: req.height,
                source: req.source,
                query: req.query,
                used_thumb,
                last_used_at: now_ms(),
            },
        );
        save_index(&dir, &index).await;
    }

    Ok(CacheResult {
        local_path,
        file_name,
    })
}

pub async fn stats(sub_module: &str, override_root: Option<&str>) -> CacheStats {
    let dir = resolve_cache_dir(sub_module, override_root);
    let _guard = index_lock().lock().await;
    let index = load_index(&dir).await;
    let total_bytes = index.values().map(|e| e.byte_size).sum();
    CacheStats {
        root_path: dir.to_string_lossy().to_string(),
        file_count: index.len(),
        total_bytes,
    }
}

pub async fn clear(sub_module: &str, override_root: Option<&str>) -> Result<(), String> {
    let dir = resolve_cache_dir(sub_module, override_root);
    let _guard = index_lock().lock().await;
    if fs::metadata(&dir).await.is_ok() {
        let mut entries = fs::read_dir(&dir).await.map_err(|e| e.to_string())?;
        while let Some(entry) = entries.next_entry().await.map_err(|e| e.to_string())? {
            if entry.file_type().await.map(|t| t.is_file()).unwrap_or(false) {
                let _ = fs::remove_file(entry.path()).await;
            }
        }
    }
    Ok(())
}

pub fn unique_download_path(dir: &Path, raw_name: &str) -> PathBuf {
    let clean_name: String = raw_name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trimmed = clean_name.trim().trim_matches('.');
    let fallback = if trimmed.is_empty() { "download.bin" } else { trimmed };
    let candidate = dir.join(fallback);
    if !candidate.exists() {
        return candidate;
    }
    let stem = candidate
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("download");
    let ext = candidate
        .extension()
        .and_then(|s| s.to_str())
        .map(|e| format!(".{e}"))
        .unwrap_or_default();
    for i in 1..1000 {
        let next = dir.join(format!("{stem}-{i}{ext}"));
        if !next.exists() {
            return next;
        }
    }
    dir.join(format!("{stem}-{}{ext}", now_ms()))
}

pub fn enqueue_premiere_import(
    downloads_dir: &Path,
    file_path: &Path,
    auto_import: bool,
) -> Option<ImportQueueItem> {
    let file_name = file_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("asset")
        .to_string();
    let byte_size = std::fs::metadata(file_path).map(|m| m.len()).unwrap_or(0);
    let local_path = file_path.to_string_lossy().to_string();
    let item = ImportQueueItem {
        id: format!("{}-{}", now_ms(), fnv1a_hex(&local_path)),
        local_path,
        file_name,
        byte_size,
        created_at: now_ms(),
        imported: !auto_import,
    };

    if auto_import {
        let _ = std::fs::create_dir_all(downloads_dir);
        let q_path = downloads_dir.join("import-queue.json");
        let mut queue: ImportQueueFile = std::fs::read_to_string(&q_path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_else(|| ImportQueueFile {
                bin_name: "PPSidecar".into(),
                items: vec![],
            });
        if queue.bin_name.is_empty() {
            queue.bin_name = "PPSidecar".into();
        }
        queue.items.push(item.clone());
        if queue.items.len() > 200 {
            let drain = queue.items.len() - 200;
            queue.items.drain(0..drain);
        }
        if let Ok(json) = serde_json::to_string_pretty(&queue) {
            let tmp = downloads_dir.join(format!("import-queue.{}.tmp", now_ms()));
            if std::fs::write(&tmp, &json).is_ok() {
                if std::fs::rename(&tmp, &q_path).is_err() {
                    let _ = std::fs::write(&q_path, &json);
                    let _ = std::fs::remove_file(&tmp);
                }
            } else {
                let _ = std::fs::write(&q_path, &json);
            }
        }
    }

    Some(item)
}

fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b'\r' | b'\n' | b' ' | b'\t' => continue,
            _ => return Err("Invalid base64 image data".into()),
        };
        buf = (buf << 6) | (val as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    Ok(out)
}

pub async fn cache_base64_image(
    data_b64: &str,
    title: &str,
    override_root: Option<&str>,
) -> Result<CacheResult, String> {
    let raw_b64 = data_b64
        .split_once(',')
        .map(|(_, payload)| payload)
        .unwrap_or(data_b64);
    if raw_b64.len() > MAX_IMAGE_BYTES * 4 / 3 {
        return Err(format!("Image exceeds {} MB limit", MAX_IMAGE_BYTES / (1024 * 1024)));
    }
    let bytes = decode_base64(raw_b64)?;
    let (ext, _) = sniff_real_image(&bytes)
        .ok_or_else(|| "Dragged data is not a valid PNG/JPEG/GIF/WEBP image".to_string())?;

    let dir = resolve_cache_dir("BrowserDrops", override_root);
    fs::create_dir_all(&dir).await.map_err(|e| e.to_string())?;

    let hash = fnv1a_hex(&format!("{}-{}", title, bytes.len()));
    let file_name = format!("{}-{}-{}.{}", slugify(title), hash, now_ms() % 100000, ext);
    let full_path = dir.join(&file_name);
    fs::write(&full_path, &bytes).await.map_err(|e| e.to_string())?;

    Ok(CacheResult {
        local_path: full_path.to_string_lossy().to_string(),
        file_name,
    })
}

pub fn open_folder_sync(path: &Path) -> Result<(), String> {
    std::fs::create_dir_all(path).map_err(|e| e.to_string())?;
    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg(path)
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        Err("Opening folders is only supported on Windows".into())
    }
}

pub fn reveal_file_sync(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err("File no longer exists on disk".into());
    }
    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg(format!("/select,{}", path.display()))
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        Err("Revealing files is only supported on Windows".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffs_supported_formats() {
        assert_eq!(sniff_real_image(b"\x89PNG\r\n\x1a\n"), Some(("png", "image/png")));
        assert_eq!(sniff_real_image(b"\xff\xd8\xff\xe0"), Some(("jpg", "image/jpeg")));
        assert_eq!(sniff_real_image(b"GIF89a"), Some(("gif", "image/gif")));
        assert_eq!(sniff_real_image(b"RIFF\x00\x00\x00\x00WEBP"), Some(("webp", "image/webp")));
        assert_eq!(sniff_real_image(b"<html>not an image</html>"), None);
    }

    #[test]
    fn sanitizes_segments_and_slugs() {
        assert_eq!(sanitize_segment("../ImageGetter!"), "ImageGetter");
        assert_eq!(sanitize_segment("///"), "ImageGetter");
        assert_eq!(slugify("Hello, World!!"), "hello-world");
        assert_eq!(slugify("   "), "asset");
    }

    #[test]
    fn resolves_ppsidecar_paths() {
        let dir = resolve_downloads_dir(Some("D:\\CacheRoot"));
        assert!(dir.ends_with("ASDK\\PPSidecar\\BrowserDownloads") || dir.ends_with("ASDK/PPSidecar/BrowserDownloads"));
    }
}
