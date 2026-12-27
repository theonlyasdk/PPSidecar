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

fn queue_lock() -> &'static std::sync::Mutex<()> {
    static LOCK: OnceLock<std::sync::Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| std::sync::Mutex::new(()))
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
    pub max_cache_bytes: u64,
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

/// Shared ASDK directory for runtimes and external sub-programs.
pub fn shared_dir() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(local).join("ASDK").join("Shared");
    }
    std::env::temp_dir().join("ASDK").join("Shared")
}

/// Shared directory for external sub-programs (e.g. `yt-dlp`, `ffmpeg`, `ffprobe`, `deno`).
pub fn shared_bin_dir() -> PathBuf {
    shared_dir().join("bin")
}

/// Shared directory for autonomous managed Python installation (e.g. Python 3.12 embeddable).
pub fn shared_python_dir() -> PathBuf {
    shared_dir().join("python")
}

/// Shared directory for isolated Python virtual environments (e.g. `rembg`).
pub fn shared_venvs_dir() -> PathBuf {
    shared_dir().join("venvs")
}

/// Pure-Rust FIPS 180-4 SHA-256 hex digest (lowercase, 64 chars).
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = String::with_capacity(64);
    for word in h {
        out.push_str(&format!("{word:08x}"));
    }
    out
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

/// Extracts `(width, height)` directly from PNG, GIF, JPEG, or WebP headers.
pub fn sniff_image_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    // PNG: 8-byte signature + length(4) + "IHDR"(4) + width(4 BE) + height(4 BE)
    if bytes.len() >= 24 && &bytes[..8] == b"\x89PNG\r\n\x1a\n" && &bytes[12..16] == b"IHDR" {
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        if w > 0 && h > 0 {
            return Some((w, h));
        }
    }
    // GIF: "GIF87a"/"GIF89a" + width(2 LE) + height(2 LE)
    if bytes.len() >= 10 && (&bytes[..6] == b"GIF87a" || &bytes[..6] == b"GIF89a") {
        let w = u16::from_le_bytes([bytes[6], bytes[7]]) as u32;
        let h = u16::from_le_bytes([bytes[8], bytes[9]]) as u32;
        if w > 0 && h > 0 {
            return Some((w, h));
        }
    }
    // WebP: RIFF....WEBP + chunk tag
    if bytes.len() >= 30 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        match &bytes[12..16] {
            b"VP8X" if bytes.len() >= 30 => {
                let w = 1 + (bytes[24] as u32 | ((bytes[25] as u32) << 8) | ((bytes[26] as u32) << 16));
                let h = 1 + (bytes[27] as u32 | ((bytes[28] as u32) << 8) | ((bytes[29] as u32) << 16));
                return Some((w, h));
            }
            b"VP8L" if bytes.len() >= 25 && bytes[20] == 0x2f => {
                let b0 = bytes[21] as u32;
                let b1 = bytes[22] as u32;
                let b2 = bytes[23] as u32;
                let b3 = bytes[24] as u32;
                let w = 1 + (b0 | ((b1 & 0x3f) << 8));
                let h = 1 + (((b1 >> 6) | (b2 << 2) | ((b3 & 0x0f) << 10)) & 0x3fff);
                return Some((w, h));
            }
            b"VP8 " if bytes.len() >= 30 && bytes[23] == 0x9d && bytes[24] == 0x01 && bytes[25] == 0x2a => {
                let w = (u16::from_le_bytes([bytes[26], bytes[27]]) & 0x3fff) as u32;
                let h = (u16::from_le_bytes([bytes[28], bytes[29]]) & 0x3fff) as u32;
                if w > 0 && h > 0 {
                    return Some((w, h));
                }
            }
            _ => {}
        }
    }
    // JPEG: scan SOF0/1/2/3/5/6/7/9/10/11/13/14/15 segments
    if bytes.len() >= 4 && bytes[0] == 0xff && bytes[1] == 0xd8 {
        let mut i = 2usize;
        while i + 3 < bytes.len() {
            if bytes[i] != 0xff {
                i += 1;
                continue;
            }
            while i < bytes.len() && bytes[i] == 0xff {
                i += 1;
            }
            if i >= bytes.len() {
                break;
            }
            let marker = bytes[i];
            i += 1;
            if marker == 0xd8 || marker == 0xd9 || marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
                continue;
            }
            if i + 2 > bytes.len() {
                break;
            }
            let seg_len = u16::from_be_bytes([bytes[i], bytes[i + 1]]) as usize;
            if seg_len < 2 || i + seg_len > bytes.len() {
                break;
            }
            let is_sof = matches!(
                marker,
                0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf
            );
            if is_sof && seg_len >= 7 && i + 7 <= bytes.len() {
                let h = u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]) as u32;
                let w = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
                if w > 0 && h > 0 {
                    return Some((w, h));
                }
            }
            i += seg_len;
        }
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
    let (det_w, det_h) = sniff_image_dimensions(&bytes).unwrap_or((req.width, req.height));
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
                width: det_w,
                height: det_h,
                source: req.source,
                query: req.query,
                used_thumb,
                last_used_at: now_ms(),
            },
        );
        prune_index_lru(&dir, &mut index, req.max_cache_bytes).await;
        save_index(&dir, &index).await;
    }

    Ok(CacheResult {
        local_path,
        file_name,
    })
}

async fn prune_index_lru(
    _dir: &Path,
    index: &mut HashMap<String, CacheEntryMeta>,
    max_bytes: u64,
) {
    // Drop entries whose backing file was deleted externally.
    let mut missing = Vec::new();
    for (url, meta) in index.iter() {
        if fs::metadata(&meta.local_path).await.is_err() {
            missing.push(url.clone());
        }
    }
    for url in missing {
        index.remove(&url);
    }

    if max_bytes == 0 {
        return;
    }

    let mut total: u64 = index.values().map(|e| e.byte_size).sum();
    if total <= max_bytes {
        return;
    }

    let mut entries: Vec<(String, u64, u64, String)> = index
        .iter()
        .map(|(k, v)| (k.clone(), v.last_used_at, v.byte_size, v.local_path.clone()))
        .collect();
    entries.sort_by_key(|(_, ts, _, _)| *ts);

    for (key, _, size, path) in entries {
        if total <= max_bytes {
            break;
        }
        let _ = fs::remove_file(&path).await;
        index.remove(&key);
        total = total.saturating_sub(size);
    }
}

pub async fn prune_lru(sub_module: &str, override_root: Option<&str>, max_bytes: u64) {
    let dir = resolve_cache_dir(sub_module, override_root);
    let _guard = index_lock().lock().await;
    if fs::metadata(&dir).await.is_err() {
        return;
    }
    let mut index = load_index(&dir).await;
    prune_index_lru(&dir, &mut index, max_bytes).await;
    save_index(&dir, &index).await;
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
        let _guard = queue_lock().lock().ok();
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
        // Prune oldest already-imported records while keeping all pending entries intact.
        if queue.items.len() > 200 {
            let mut excess = queue.items.len() - 200;
            queue.items.retain(|it| {
                if excess > 0 && it.imported {
                    excess -= 1;
                    false
                } else {
                    true
                }
            });
        }
        if let Ok(json) = serde_json::to_string_pretty(&queue) {
            let tmp = downloads_dir.join(format!("import-queue.{}-{}.tmp", std::process::id(), now_ms()));
            if std::fs::write(&tmp, &json).is_ok() {
                let mut renamed = false;
                for _ in 0..3 {
                    if std::fs::rename(&tmp, &q_path).is_ok() {
                        renamed = true;
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(15));
                }
                if !renamed {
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
        use std::os::windows::process::CommandExt;
        let abs = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        let raw = abs.to_string_lossy();
        let cleaned = raw
            .strip_prefix(r"\\?\")
            .unwrap_or(&raw)
            .replace('/', "\\");
        // Windows explorer.exe fails to parse quoted "/select,<path>" and opens Documents instead.
        // Passing raw_arg `/select,"<path>"` works reliably with spaces and Unicode names.
        std::process::Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{cleaned}\""))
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
        let sbin = shared_bin_dir();
        assert!(sbin.ends_with("ASDK\\Shared\\bin") || sbin.ends_with("ASDK/Shared/bin"));
    }

    #[test]
    fn sha256_matches_nist_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn sniffs_dimensions_for_png_gif_and_jpeg() {
        let mut png = vec![0u8; 24];
        png[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        png[12..16].copy_from_slice(b"IHDR");
        png[16..20].copy_from_slice(&1920u32.to_be_bytes());
        png[20..24].copy_from_slice(&1080u32.to_be_bytes());
        assert_eq!(sniff_image_dimensions(&png), Some((1920, 1080)));

        let mut gif = vec![0u8; 10];
        gif[..6].copy_from_slice(b"GIF89a");
        gif[6..8].copy_from_slice(&480u16.to_le_bytes());
        gif[8..10].copy_from_slice(&270u16.to_le_bytes());
        assert_eq!(sniff_image_dimensions(&gif), Some((480, 270)));

        let jpeg = [
            0xff, 0xd8, // SOI
            0xff, 0xc0, 0x00, 0x11, 0x08, // SOF0 header
            0x02, 0xd0, // height = 720
            0x05, 0x00, // width = 1280
            0x03, 0x01, 0x22, 0x00, 0x02, 0x11, 0x01, 0x03, 0x11, 0x01,
        ];
        assert_eq!(sniff_image_dimensions(&jpeg), Some((1280, 720)));
    }

    #[test]
    fn lru_pruning_evicts_oldest_files() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let dir = std::env::temp_dir().join(format!("ppsidecar_lru_test_{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir).await;
            fs::create_dir_all(&dir).await.unwrap();
            let old_p = dir.join("old.bin");
            let new_p = dir.join("new.bin");
            fs::write(&old_p, vec![1u8; 60]).await.unwrap();
            fs::write(&new_p, vec![2u8; 60]).await.unwrap();

            let mut idx = HashMap::new();
            idx.insert("old".into(), CacheEntryMeta {
                url: "old".into(),
                file_name: "old.bin".into(),
                local_path: old_p.to_string_lossy().into(),
                byte_size: 60,
                mime_type: "image/png".into(),
                title: "old".into(),
                width: 1, height: 1, source: "bing".into(), query: "q".into(),
                used_thumb: false,
                last_used_at: 100,
            });
            idx.insert("new".into(), CacheEntryMeta {
                url: "new".into(),
                file_name: "new.bin".into(),
                local_path: new_p.to_string_lossy().into(),
                byte_size: 60,
                mime_type: "image/png".into(),
                title: "new".into(),
                width: 1, height: 1, source: "bing".into(), query: "q".into(),
                used_thumb: false,
                last_used_at: 200,
            });

            prune_index_lru(&dir, &mut idx, 80).await;
            assert!(!idx.contains_key("old"));
            assert!(idx.contains_key("new"));
            assert!(!old_p.exists());
            assert!(new_p.exists());
            let _ = fs::remove_dir_all(&dir).await;
        });
    }
}
