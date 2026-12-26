use crate::cache;
use regex::Regex;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex as StdMutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MYINSTANTS_BASE: &str = "https://www.myinstants.com";
const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const MAX_SFX_BYTES: usize = 16 * 1024 * 1024;
const CACHE_INDEX_FILE: &str = "cache-index.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SfxCacheEntry {
    pub url_key: String,
    pub url: String,
    pub sha256: String,
    pub local_path: String,
    pub byte_size: u64,
    pub duration_ms: Option<u64>,
    pub title: String,
    pub cached_at: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SfxCacheIndex {
    entries: HashMap<String, SfxCacheEntry>,
    #[serde(default)]
    by_sha256: HashMap<String, String>,
}

fn cache_index_lock() -> &'static StdMutex<()> {
    static LOCK: OnceLock<StdMutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| StdMutex::new(()))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Canonicalizes an SFX URL so query cache-busters / fragments / case differences hit the same key.
pub fn canonical_sfx_url(url: &str) -> String {
    let trimmed = url.trim();
    if let Ok(mut parsed) = reqwest::Url::parse(trimmed) {
        parsed.set_fragment(None);
        // Strip common cache-busting query params while preserving meaningful ones.
        let kept: Vec<(String, String)> = parsed
            .query_pairs()
            .filter(|(k, _)| {
                let kl = k.to_ascii_lowercase();
                !matches!(kl.as_str(), "v" | "cb" | "t" | "_" | "cachebust")
            })
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        if kept.is_empty() {
            parsed.set_query(None);
        } else {
            let mut q = parsed.query_pairs_mut();
            q.clear();
            for (k, v) in kept {
                q.append_pair(&k, &v);
            }
        }
        return parsed.to_string();
    }
    trimmed.to_ascii_lowercase()
}

pub fn sfx_url_key(url: &str) -> String {
    let canon = canonical_sfx_url(url);
    let digest = cache::sha256_hex(canon.as_bytes());
    digest[..16].to_string()
}

fn load_cache_index(dir: &Path) -> SfxCacheIndex {
    let path = dir.join(CACHE_INDEX_FILE);
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<SfxCacheIndex>(&raw).ok())
        .unwrap_or_default()
}

fn save_cache_index(dir: &Path, idx: &SfxCacheIndex) {
    let _ = std::fs::create_dir_all(dir);
    let path = dir.join(CACHE_INDEX_FILE);
    if let Ok(json) = serde_json::to_string_pretty(idx) {
        let tmp = dir.join(format!("{CACHE_INDEX_FILE}.{}.{}.tmp", std::process::id(), now_ms()));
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

fn verify_cached_entry(entry: &SfxCacheEntry) -> Option<(PathBuf, u64, Option<u64>, String)> {
    let path = PathBuf::from(&entry.local_path);
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() < 128 {
        return None;
    }
    if entry.byte_size > 0 && meta.len() != entry.byte_size {
        return None;
    }
    let bytes = std::fs::read(&path).ok()?;
    if looks_like_html(&bytes) {
        return None;
    }
    let actual_sha = cache::sha256_hex(&bytes);
    if !entry.sha256.is_empty() && !actual_sha.eq_ignore_ascii_case(&entry.sha256) {
        return None;
    }
    let dur = estimate_mp3_duration_ms(&bytes).or(entry.duration_ms);
    Some((path, bytes.len() as u64, dur, actual_sha))
}

fn find_legacy_cached_file(dir: &Path, mp3_url: &str) -> Option<PathBuf> {
    let legacy_hash = cache::fnv1a_hex(mp3_url);
    let suffix = format!("-{legacy_hash}.mp3");
    let entries = std::fs::read_dir(dir).ok()?;
    for ent in entries.flatten() {
        let p = ent.path();
        if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
            if name.ends_with(&suffix) && p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

/// Synchronously checks the smart hash/checksum cache for an already-cached SFX file.
/// Adopts legacy `<slug>-<fnv1a>.mp3` files into `cache-index.json` without re-downloading.
pub fn lookup_sfx_cached_sync(
    mp3_url: &str,
    title: &str,
    override_root: Option<&str>,
) -> Option<(PathBuf, u64, Option<u64>, String)> {
    let dir = sfx_cache_dir(override_root);
    let key = sfx_url_key(mp3_url);
    let _guard = cache_index_lock().lock().ok()?;
    let mut idx = load_cache_index(&dir);

    if let Some(entry) = idx.entries.get(&key).cloned() {
        if let Some((path, size, dur, sha)) = verify_cached_entry(&entry) {
            if entry.duration_ms != dur {
                if let Some(mut_ent) = idx.entries.get_mut(&key) {
                    mut_ent.duration_ms = dur;
                }
                save_cache_index(&dir, &idx);
            }
            return Some((path, size, dur, sha));
        }
        // Corrupt or deleted file: drop stale entry (and bad file) so caller fetches cleanly.
        idx.entries.remove(&key);
        if idx.by_sha256.get(&entry.sha256).map(String::as_str) == Some(entry.local_path.as_str()) {
            idx.by_sha256.remove(&entry.sha256);
        }
        let corrupt_path = PathBuf::from(&entry.local_path);
        if corrupt_path.starts_with(&dir) && corrupt_path.is_file() {
            let _ = std::fs::remove_file(&corrupt_path);
        }
        save_cache_index(&dir, &idx);
        return None;
    }

    // Check legacy cached file from older naming scheme and adopt it into the checksum index.
    if let Some(legacy_path) = find_legacy_cached_file(&dir, mp3_url) {
        if let Ok(bytes) = std::fs::read(&legacy_path) {
            if bytes.len() >= 128 && !looks_like_html(&bytes) {
                let sha = cache::sha256_hex(&bytes);
                let dur = estimate_mp3_duration_ms(&bytes);
                let size = bytes.len() as u64;
                let path_str = legacy_path.to_string_lossy().to_string();
                idx.by_sha256.entry(sha.clone()).or_insert_with(|| path_str.clone());
                idx.entries.insert(
                    key.clone(),
                    SfxCacheEntry {
                        url_key: key,
                        url: canonical_sfx_url(mp3_url),
                        sha256: sha.clone(),
                        local_path: path_str,
                        byte_size: size,
                        duration_ms: dur,
                        title: title.to_string(),
                        cached_at: now_ms(),
                    },
                );
                save_cache_index(&dir, &idx);
                return Some((legacy_path, size, dur, sha));
            }
        }
    }
    None
}

/// Fast batch cache lookup for newly returned search items (no network, no heavy blocking).
pub fn hydrate_cached_metadata(items: &mut [SfxItem], override_root: Option<&str>) {
    let dir = sfx_cache_dir(override_root);
    let idx = {
        let Ok(_guard) = cache_index_lock().lock() else {
            return;
        };
        load_cache_index(&dir)
    };
    for it in items.iter_mut() {
        let key = sfx_url_key(&it.mp3_url);
        if let Some(entry) = idx.entries.get(&key) {
            let p = PathBuf::from(&entry.local_path);
            if p.is_file() {
                it.cached_path = Some(p);
                it.byte_size = Some(entry.byte_size);
                it.duration_ms = entry.duration_ms.or(it.duration_ms);
                it.sha256 = Some(entry.sha256.clone());
                continue;
            }
        }
        // Lightweight existence check for legacy files (full SHA-256 verified on play/drag/save).
        if let Some(legacy_path) = find_legacy_cached_file(&dir, &it.mp3_url) {
            if let Ok(meta) = std::fs::metadata(&legacy_path) {
                if meta.len() >= 128 {
                    it.cached_path = Some(legacy_path);
                    it.byte_size = Some(meta.len());
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct SfxItem {
    pub id: String,
    pub title: String,
    pub mp3_url: String,
    #[allow(dead_code)]
    pub page_url: String,
    pub accent_hex: Option<[u8; 3]>,
    pub cached_path: Option<PathBuf>,
    pub saved_path: Option<PathBuf>,
    pub duration_ms: Option<u64>,
    pub byte_size: Option<u64>,
    pub sha256: Option<String>,
}

pub fn sfx_cache_dir(override_root: Option<&str>) -> PathBuf {
    cache::app_data_root(override_root).join("SfxCache")
}

pub fn sfx_downloads_dir(override_root: Option<&str>) -> PathBuf {
    cache::resolve_downloads_dir(override_root).join("SFX")
}

pub fn format_duration_ms(ms: u64) -> String {
    let total_secs = (ms as f64 / 1000.0).round() as u64;
    let m = total_secs / 60;
    let s = total_secs % 60;
    format!("{m}:{s:02}")
}

fn decode_html_entities(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'&' {
            if let Some(rel) = raw[i..].find(';') {
                let ent = &raw[i + 1..i + rel];
                let decoded = match ent {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    "nbsp" => Some(' '),
                    _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                        u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32)
                    }
                    _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
                    _ => None,
                };
                if let Some(ch) = decoded {
                    out.push(ch);
                    i += rel + 1;
                    continue;
                }
            }
        }
        let ch = raw[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn parse_hex_rgb(hex: &str) -> Option<[u8; 3]> {
    let h = hex.trim().trim_start_matches('#');
    if h.len() == 6 {
        let r = u8::from_str_radix(&h[0..2], 16).ok()?;
        let g = u8::from_str_radix(&h[2..4], 16).ok()?;
        let b = u8::from_str_radix(&h[4..6], 16).ok()?;
        Some([r, g, b])
    } else if h.len() == 3 {
        let r = u8::from_str_radix(&h[0..1], 16).ok()? * 17;
        let g = u8::from_str_radix(&h[1..2], 16).ok()? * 17;
        let b = u8::from_str_radix(&h[2..3], 16).ok()? * 17;
        Some([r, g, b])
    } else {
        None
    }
}

pub fn parse_myinstants_html(html: &str) -> Vec<SfxItem> {
    static PLAY_RE: OnceLock<Regex> = OnceLock::new();
    static LINK_RE: OnceLock<Regex> = OnceLock::new();
    static COLOR_RE: OnceLock<Regex> = OnceLock::new();

    let play_re = PLAY_RE.get_or_init(|| {
        Regex::new(r#"play\(\s*'([^']+\.mp3)'(?:\s*,\s*'[^']*'|\s*,\s*'[^']*')*"#).unwrap()
    });
    let link_re = LINK_RE.get_or_init(|| {
        Regex::new(r#"<a\s+href="([^"]+)"[^>]*class="[^"]*instant-link[^"]*"[^>]*>([\s\S]*?)</a>"#)
            .unwrap()
    });
    let color_re = COLOR_RE.get_or_init(|| {
        Regex::new(r#"background-color\s*:\s*(#[0-9a-fA-F]{3,6})"#).unwrap()
    });

    let mut out = Vec::new();
    let mut seen = HashSet::new();

    for chunk in html.split(r#"<div class="instant">"#).skip(1) {
        let Some(play_cap) = play_re.captures(chunk) else {
            continue;
        };
        let raw_mp3 = play_cap.get(1).map(|m| m.as_str()).unwrap_or("");
        if raw_mp3.is_empty() {
            continue;
        }
        let mp3_url = if raw_mp3.starts_with("http://") || raw_mp3.starts_with("https://") {
            raw_mp3.to_string()
        } else if raw_mp3.starts_with('/') {
            format!("{MYINSTANTS_BASE}{raw_mp3}")
        } else {
            format!("{MYINSTANTS_BASE}/{raw_mp3}")
        };
        if !seen.insert(mp3_url.clone()) {
            continue;
        }

        let (page_url, title) = if let Some(lcap) = link_re.captures(chunk) {
            let href = lcap.get(1).map(|m| m.as_str()).unwrap_or("");
            let purl = if href.starts_with("http") {
                href.to_string()
            } else {
                format!("{MYINSTANTS_BASE}{href}")
            };
            let raw_title = lcap.get(2).map(|m| m.as_str()).unwrap_or("");
            let clean = decode_html_entities(raw_title)
                .replace('\r', " ")
                .replace('\n', " ")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            (purl, clean)
        } else {
            let fallback = mp3_url
                .rsplit('/')
                .next()
                .unwrap_or("sound")
                .trim_end_matches(".mp3")
                .replace(['-', '_'], " ");
            (MYINSTANTS_BASE.to_string(), fallback)
        };
        if title.is_empty() {
            continue;
        }

        let accent_hex = color_re
            .captures(&chunk[..chunk.len().min(220)])
            .and_then(|c| c.get(1))
            .and_then(|m| parse_hex_rgb(m.as_str()));

        let id = sfx_url_key(&mp3_url);
        out.push(SfxItem {
            id,
            title,
            mp3_url,
            page_url,
            accent_hex,
            cached_path: None,
            saved_path: None,
            duration_ms: None,
            byte_size: None,
            sha256: None,
        });
    }

    out
}

pub async fn search_myinstants(
    client: &Client,
    query: &str,
    page: u32,
) -> Result<(Vec<SfxItem>, bool), String> {
    let q = query.trim();
    let p = page.max(1);
    let url = if q.is_empty() {
        if p == 1 {
            format!("{MYINSTANTS_BASE}/en/index/us/")
        } else {
            format!("{MYINSTANTS_BASE}/en/index/us/?page={p}")
        }
    } else {
        let enc = urlencoding::encode(q);
        if p == 1 {
            format!("{MYINSTANTS_BASE}/en/search/?name={enc}")
        } else {
            format!("{MYINSTANTS_BASE}/en/search/?name={enc}&page={p}")
        }
    };

    let resp = client
        .get(&url)
        .header("User-Agent", BROWSER_UA)
        .header("Accept", "text/html,application/xhtml+xml;q=0.9,*/*;q=0.8")
        .header("Accept-Language", "en-US,en;q=0.9")
        .timeout(Duration::from_secs(14))
        .send()
        .await
        .map_err(|e| format!("Network error: {e}"))?;

    let status = resp.status();
    if status.as_u16() == 429 {
        return Err("Rate limited by Myinstants — try again shortly".into());
    }
    if !status.is_success() {
        return Err(format!("Myinstants returned HTTP {}", status.as_u16()));
    }

    let body = resp.text().await.map_err(|e| format!("Read failed: {e}"))?;
    if body.contains("cf-challenge") || body.contains("Just a moment...") {
        return Err("Blocked by verification challenge".into());
    }

    let items = parse_myinstants_html(&body);
    let has_more = items.len() >= 20;
    Ok((items, has_more))
}

/// Exact pure-Rust MP3 duration calculator.
/// Walks all MPEG audio frames (CBR and VBR) so duration matches `ffprobe`,
/// avoiding Windows MCI's inaccurate VBR length estimates.
pub fn estimate_mp3_duration_ms(bytes: &[u8]) -> Option<u64> {
    if bytes.len() < 4 {
        return None;
    }
    let mut off = 0usize;
    if bytes.len() >= 10 && &bytes[0..3] == b"ID3" {
        let flags = bytes[5];
        let sz = ((bytes[6] as usize & 0x7f) << 21)
            | ((bytes[7] as usize & 0x7f) << 14)
            | ((bytes[8] as usize & 0x7f) << 7)
            | (bytes[9] as usize & 0x7f);
        let footer = if (flags & 0x10) != 0 { 10 } else { 0 };
        off = 10usize.saturating_add(sz).saturating_add(footer).min(bytes.len());
    }

    // Exclude trailing ID3v1 tag (128 bytes starting with "TAG").
    let mut end = bytes.len();
    if end >= off + 128 && &bytes[end - 128..end - 125] == b"TAG" {
        end -= 128;
    }
    if end <= off {
        return None;
    }

    const BR_V1_L1: [u32; 16] = [0, 32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448, 0];
    const BR_V1_L2: [u32; 16] = [0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384, 0];
    const BR_V1_L3: [u32; 16] = [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 0];
    const BR_V2_L1: [u32; 16] = [0, 32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256, 0];
    const BR_V2_L23: [u32; 16] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160, 0];
    const SR_V1: [u32; 4] = [44100, 48000, 32000, 0];
    const SR_V2: [u32; 4] = [22050, 24000, 16000, 0];
    const SR_V25: [u32; 4] = [11025, 12000, 8000, 0];

    let parse_hdr = |i: usize| -> Option<(usize, u64, u64, bool, bool)> {
        if i + 4 > end {
            return None;
        }
        if bytes[i] != 0xff || (bytes[i + 1] & 0xe0) != 0xe0 {
            return None;
        }
        let ver_bits = (bytes[i + 1] >> 3) & 0x03; // 3=v1, 2=v2, 0=v2.5
        let layer_bits = (bytes[i + 1] >> 1) & 0x03; // 3=L1, 2=L2, 1=L3
        let br_idx = ((bytes[i + 2] >> 4) & 0x0f) as usize;
        let sr_idx = ((bytes[i + 2] >> 2) & 0x03) as usize;
        let pad = ((bytes[i + 2] >> 1) & 0x01) as u64;
        if ver_bits == 1 || layer_bits == 0 || br_idx == 0 || br_idx == 15 || sr_idx >= 3 {
            return None;
        }
        let is_v1 = ver_bits == 3;
        let is_l3 = layer_bits == 1;
        let bitrate_kbps = match (is_v1, layer_bits) {
            (true, 3) => BR_V1_L1[br_idx],
            (true, 2) => BR_V1_L2[br_idx],
            (true, 1) => BR_V1_L3[br_idx],
            (false, 3) => BR_V2_L1[br_idx],
            _ => BR_V2_L23[br_idx],
        };
        let sr = match ver_bits {
            3 => SR_V1[sr_idx],
            2 => SR_V2[sr_idx],
            _ => SR_V25[sr_idx],
        };
        if bitrate_kbps == 0 || sr == 0 {
            return None;
        }
        let bitrate = bitrate_kbps as u64 * 1000;
        let (frame_len, spf) = match (is_v1, layer_bits) {
            (_, 3) => (((12 * bitrate) / sr as u64 + pad) * 4, 384u64),
            (true, 2) | (false, 2) => ((144 * bitrate) / sr as u64 + pad, 1152u64),
            (true, 1) => ((144 * bitrate) / sr as u64 + pad, 1152u64),
            (false, 1) => ((72 * bitrate) / sr as u64 + pad, 576u64),
            _ => return None,
        };
        if frame_len < 4 {
            return None;
        }
        Some((frame_len as usize, spf, sr as u64, is_v1, is_l3))
    };

    // Walk frames starting from first valid sync header.
    let mut i = off;
    let search_limit = end.min(off.saturating_add(32 * 1024));
    let mut first_valid: Option<usize> = None;
    while i + 4 <= search_limit {
        if let Some((flen, _, _, _, _)) = parse_hdr(i) {
            // Confirm next header syncs if there is room (reduces false syncs inside junk bytes).
            if i + flen + 4 <= end {
                if parse_hdr(i + flen).is_some() {
                    first_valid = Some(i);
                    break;
                }
            } else {
                first_valid = Some(i);
                break;
            }
        }
        i += 1;
    }

    let start = first_valid?;
    // Check if the opening frame is a silent Xing/Info metadata frame.
    let mut total_secs = 0.0f64;
    let mut audio_frames = 0u64;
    let mut pos = start;
    if let Some((flen, spf, sr, is_v1, is_l3)) = parse_hdr(pos) {
        if is_l3 {
            let chan_mode = (bytes[pos + 3] >> 6) & 0x03;
            let side_info = match (is_v1, chan_mode == 3) {
                (true, true) => 17,
                (true, false) => 32,
                (false, true) => 9,
                (false, false) => 17,
            };
            let xing_off = pos + 4 + side_info;
            if xing_off + 12 <= end
                && (&bytes[xing_off..xing_off + 4] == b"Xing"
                    || &bytes[xing_off..xing_off + 4] == b"Info")
            {
                let flags = u32::from_be_bytes([
                    bytes[xing_off + 4],
                    bytes[xing_off + 5],
                    bytes[xing_off + 6],
                    bytes[xing_off + 7],
                ]);
                if (flags & 1) != 0 {
                    let frames = u32::from_be_bytes([
                        bytes[xing_off + 8],
                        bytes[xing_off + 9],
                        bytes[xing_off + 10],
                        bytes[xing_off + 11],
                    ]) as u64;
                    if frames > 0 {
                        return Some(((frames as f64 * spf as f64 * 1000.0) / sr as f64).round() as u64);
                    }
                }
                // Skip pure metadata frame during walk.
                pos += flen;
            }
        }
    }

    // Exact frame-by-frame duration accumulation across the entire file.
    while pos + 4 <= end {
        if let Some((flen, spf, sr, _, _)) = parse_hdr(pos) {
            if pos + flen <= end {
                total_secs += spf as f64 / sr as f64;
                audio_frames += 1;
                pos += flen;
                continue;
            }
        }
        // Tolerate small gaps/padding inside messy meme MP3s, stop at EOF junk.
        if audio_frames > 0 && pos + 64 >= end {
            break;
        }
        pos += 1;
    }

    if audio_frames > 0 && total_secs > 0.0 {
        return Some((total_secs * 1000.0).round() as u64);
    }

    // Fallback CBR estimate if frame walk somehow failed on a synthetic buffer.
    let (_, _, _, _, _) = parse_hdr(start)?;
    let br_idx = ((bytes[start + 2] >> 4) & 0x0f) as usize;
    let ver_bits = (bytes[start + 1] >> 3) & 0x03;
    let bitrate_kbps = if ver_bits == 3 { BR_V1_L3[br_idx] } else { BR_V2_L23[br_idx] };
    let audio_len = end.saturating_sub(start) as u64;
    if bitrate_kbps > 0 && audio_len > 0 {
        Some((audio_len * 8) / bitrate_kbps as u64)
    } else {
        None
    }
}

pub async fn ensure_sfx_cached(
    client: &Client,
    mp3_url: &str,
    title: &str,
    override_root: Option<&str>,
) -> Result<(PathBuf, u64, Option<u64>, String), String> {
    if let Some(hit) = lookup_sfx_cached_sync(mp3_url, title, override_root) {
        return Ok(hit);
    }

    let dir = sfx_cache_dir(override_root);
    let key = sfx_url_key(mp3_url);
    let canon = canonical_sfx_url(mp3_url);

    let mut resp = client
        .get(mp3_url)
        .header("User-Agent", BROWSER_UA)
        .header("Referer", format!("{MYINSTANTS_BASE}/"))
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| format!("Download failed: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    if let Some(len) = resp.content_length() {
        if len as usize > MAX_SFX_BYTES {
            return Err("Audio file is too large".into());
        }
    }

    let mut bytes = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
        if bytes.len().saturating_add(chunk.len()) > MAX_SFX_BYTES {
            return Err("Audio file is too large".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    if bytes.len() < 128 || looks_like_html(&bytes) {
        return Err("Invalid audio response".into());
    }

    let sha = cache::sha256_hex(&bytes);
    let dur = estimate_mp3_duration_ms(&bytes);
    let size = bytes.len() as u64;

    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| e.to_string())?;

    // Deduplicate identical audio content across different URLs using SHA-256.
    let existing_by_sha = {
        let _guard = cache_index_lock().lock().ok();
        let idx = load_cache_index(&dir);
        idx.by_sha256
            .get(&sha)
            .map(PathBuf::from)
            .filter(|p| p.is_file() && std::fs::metadata(p).map(|m| m.len() == size).unwrap_or(false))
    };

    let dest = if let Some(shared_path) = existing_by_sha {
        shared_path
    } else {
        let file_name = format!("{}-{}.mp3", cache::slugify(title), &sha[..12]);
        let path = dir.join(file_name);
        if !path.is_file()
            || std::fs::read(&path)
                .map(|b| cache::sha256_hex(&b) != sha)
                .unwrap_or(true)
        {
            let tmp = dir.join(format!("{}-{}.tmp", &sha[..12], now_ms()));
            tokio::fs::write(&tmp, &bytes)
                .await
                .map_err(|e| e.to_string())?;
            if tokio::fs::rename(&tmp, &path).await.is_err() {
                tokio::fs::write(&path, &bytes)
                    .await
                    .map_err(|e| e.to_string())?;
                let _ = tokio::fs::remove_file(&tmp).await;
            }
        }
        path
    };

    if let Ok(_guard) = cache_index_lock().lock() {
        let mut idx = load_cache_index(&dir);
        let path_str = dest.to_string_lossy().to_string();
        idx.by_sha256.insert(sha.clone(), path_str.clone());
        idx.entries.insert(
            key.clone(),
            SfxCacheEntry {
                url_key: key,
                url: canon,
                sha256: sha.clone(),
                local_path: path_str,
                byte_size: size,
                duration_ms: dur,
                title: title.to_string(),
                cached_at: now_ms(),
            },
        );
        save_cache_index(&dir, &idx);
    }

    Ok((dest, size, dur, sha))
}

fn looks_like_html(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(64)];
    let s = String::from_utf8_lossy(head).to_ascii_lowercase();
    let t = s.trim_start();
    t.starts_with("<!doctype") || t.starts_with("<html")
}

pub fn save_sfx_to_downloads(
    src_path: &Path,
    title: &str,
    override_root: Option<&str>,
) -> Result<PathBuf, String> {
    let dir = sfx_downloads_dir(override_root);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let safe = sanitize_filename(title);
    let dest = cache::unique_download_path(&dir, &format!("{safe}.mp3"));
    std::fs::copy(src_path, &dest).map_err(|e| e.to_string())?;
    Ok(dest)
}

fn sanitize_filename(raw: &str) -> String {
    let out: String = raw
        .trim()
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .take(72)
        .collect();
    let trimmed = out.trim().trim_matches('.');
    if trimmed.is_empty() { "sound".into() } else { trimmed.into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_myinstants_card_markup() {
        let html = r#"
        <div class="instant">
        <div class="circle small-button-background" style="background-color:#FF0000;"></div>
        <button class="small-button" onclick="play('/media/sounds/vine-boom.mp3', 'loader-81126', 'vine-boom-sound-70972')" title="Play VINE BOOM SOUND sound" type="button"></button>
        <div id="loader-81126" class="loader"></div>
        <a href="/en/instant/vine-boom-sound-70972/" class="instant-link link-secondary">VINE BOOM &amp; &#x27;BASS&#x27;</a>
        </div>
        <div class="instant">
        <div class="circle small-button-background" style="background-color:#00FF88;"></div>
        <button class="small-button" onclick="play('/media/sounds/vine-boom.mp3', 'loader-2', 'dup')" type="button"></button>
        <a href="/en/instant/dup/" class="instant-link">DUP</a>
        </div>
        <div class="instant">
        <div class="circle small-button-background" style="background-color:#09f;"></div>
        <button class="small-button" onclick="play('/media/sounds/bruh.mp3', 'loader-9', 'bruh-9')" type="button"></button>
        <a href="/en/instant/bruh-9/" class="instant-link">Bruh Sound</a>
        </div>
        "#;
        let items = parse_myinstants_html(html);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].title, "VINE BOOM & 'BASS'");
        assert_eq!(items[0].mp3_url, "https://www.myinstants.com/media/sounds/vine-boom.mp3");
        assert_eq!(items[0].accent_hex, Some([0xff, 0x00, 0x00]));
        assert_eq!(items[1].title, "Bruh Sound");
        assert_eq!(items[1].accent_hex, Some([0x00, 0x99, 0xff]));
    }

    #[test]
    fn estimates_cbr_mp3_duration_and_formats_clock() {
        // MPEG1 Layer III, 128kbps (idx=9), 44.1kHz (idx=0): frame size = 417 bytes, 1152/44100 = 26.122ms
        let mut fake = Vec::new();
        for _ in 0..38 {
            let mut frame = vec![0u8; 417];
            frame[0] = 0xff;
            frame[1] = 0xfb;
            frame[2] = 0x90;
            frame[3] = 0x00;
            fake.extend_from_slice(&frame);
        }
        // 38 frames * 1152 / 44100 * 1000 = 993 ms
        let dur = estimate_mp3_duration_ms(&fake).expect("duration");
        assert!((990..=996).contains(&dur), "got {dur}");
        assert_eq!(format_duration_ms(12_400), "0:12");
        assert_eq!(format_duration_ms(125_000), "2:05");
    }

    #[test]
    fn canonicalizes_url_and_deduplicates_cache_by_checksum() {
        let a = "https://www.myinstants.com/media/sounds/test.mp3?v=123#top";
        let b = "https://www.myinstants.com/media/sounds/test.mp3?v=999";
        assert_eq!(canonical_sfx_url(a), canonical_sfx_url(b));
        assert_eq!(sfx_url_key(a), sfx_url_key(b));

        // Verify legacy adoption & checksum verification in a temp override root
        let tmp = std::env::temp_dir().join(format!("ppsidecar_sfx_cache_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let cache_dir = sfx_cache_dir(Some(tmp.to_str().unwrap()));
        std::fs::create_dir_all(&cache_dir).unwrap();
        let legacy_url = "https://www.myinstants.com/media/sounds/demo.mp3";
        let legacy_file = cache_dir.join(format!("demo-{}.mp3", cache::fnv1a_hex(legacy_url)));
        let mut fake = vec![0u8; 417];
        fake[0] = 0xff;
        fake[1] = 0xfb;
        fake[2] = 0x90;
        std::fs::write(&legacy_file, &fake).unwrap();

        let (p, sz, _dur, sha) =
            lookup_sfx_cached_sync(legacy_url, "Demo", Some(tmp.to_str().unwrap()))
                .expect("should adopt legacy file");
        assert_eq!(p, legacy_file);
        assert_eq!(sz, fake.len() as u64);
        assert_eq!(sha, cache::sha256_hex(&fake));
        // Second hit uses cache-index.json directly
        assert!(cache_dir.join(CACHE_INDEX_FILE).is_file());
        let hit2 = lookup_sfx_cached_sync(legacy_url, "Demo", Some(tmp.to_str().unwrap()));
        assert!(hit2.is_some());

        // Corrupt the file -> checksum mismatch invalidates the cache hit
        let mut corrupt = fake.clone();
        corrupt[100] ^= 0xff;
        std::fs::write(&legacy_file, &corrupt).unwrap();
        assert!(lookup_sfx_cached_sync(legacy_url, "Demo", Some(tmp.to_str().unwrap())).is_none());

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
