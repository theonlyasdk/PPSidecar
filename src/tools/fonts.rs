use crate::cache;
use regex::Regex;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const CATALOG_URL: &str = "https://fonts.google.com/metadata/fonts";
const CATALOG_CACHE_FILE: &str = "fonts-catalog.json";
const CATALOG_TTL_SECS: u64 = 7 * 24 * 3600;

const TTF_UA: &str = "curl/8.4.0";
const WOFF2_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontCategory {
    All,
    SansSerif,
    Serif,
    Display,
    Monospace,
    Handwriting,
}

impl FontCategory {
    pub const ALL: [Self; 6] = [
        Self::All,
        Self::SansSerif,
        Self::Serif,
        Self::Display,
        Self::Monospace,
        Self::Handwriting,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::SansSerif => "Sans",
            Self::Serif => "Serif",
            Self::Display => "Display",
            Self::Monospace => "Mono",
            Self::Handwriting => "Script",
        }
    }

    pub fn matches(self, cat: &str) -> bool {
        if self == Self::All {
            return true;
        }
        let low = cat.to_ascii_lowercase();
        match self {
            Self::All => true,
            Self::SansSerif => low.contains("sans"),
            Self::Serif => low.contains("serif") && !low.contains("sans"),
            Self::Display => low.contains("display"),
            Self::Monospace => low.contains("mono"),
            Self::Handwriting => low.contains("handwriting"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FontFormat {
    #[default]
    Ttf,
    Woff2,
}

impl FontFormat {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ttf => "TTF",
            Self::Woff2 => "WOFF2",
        }
    }

    pub fn ext(self) -> &'static str {
        match self {
            Self::Ttf => "ttf",
            Self::Woff2 => "woff2",
        }
    }

    pub fn user_agent(self) -> &'static str {
        match self {
            Self::Ttf => TTF_UA,
            Self::Woff2 => WOFF2_UA,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FontFamily {
    pub family: String,
    pub category: String,
    pub weights: Vec<u16>,
    pub has_italic: bool,
    pub popularity: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontVariantFile {
    pub family: String,
    pub weight: u16,
    pub italic: bool,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedCatalog {
    saved_at: u64,
    families: Vec<FontFamily>,
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn fonts_download_dir(override_root: Option<&str>, family: &str) -> PathBuf {
    let safe = sanitize_font_dir_name(family);
    cache::resolve_downloads_dir(override_root)
        .join("Fonts")
        .join(safe)
}

pub fn sanitize_font_dir_name(name: &str) -> String {
    let s: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == ' ' || *c == '-' || *c == '_')
        .collect();
    let t = s.trim().to_string();
    if t.is_empty() { "Font".into() } else { t }
}

pub fn is_valid_font_bytes(bytes: &[u8]) -> bool {
    if bytes.len() < 12 {
        return false;
    }
    matches!(
        &bytes[..4],
        [0x00, 0x01, 0x00, 0x00] | b"OTTO" | b"true" | b"typ1" | b"wOFF" | b"wOF2"
    )
}

pub fn is_gdi_font_bytes(bytes: &[u8]) -> bool {
    if bytes.len() < 12 {
        return false;
    }
    matches!(
        &bytes[..4],
        [0x00, 0x01, 0x00, 0x00] | b"OTTO" | b"true" | b"typ1"
    )
}

/// Curated offline catalog so search & download work instantly even before network fetch completes.
pub fn fallback_catalog() -> Vec<FontFamily> {
    let specs: &[(&str, &str, &[u16], bool)] = &[
        ("Inter", "Sans Serif", &[100, 200, 300, 400, 500, 600, 700, 800, 900], false),
        ("Roboto", "Sans Serif", &[100, 300, 400, 500, 700, 900], true),
        ("Poppins", "Sans Serif", &[100, 200, 300, 400, 500, 600, 700, 800, 900], true),
        ("Montserrat", "Sans Serif", &[100, 200, 300, 400, 500, 600, 700, 800, 900], true),
        ("Open Sans", "Sans Serif", &[300, 400, 500, 600, 700, 800], true),
        ("Lato", "Sans Serif", &[100, 300, 400, 700, 900], true),
        ("Oswald", "Sans Serif", &[200, 300, 400, 500, 600, 700], false),
        ("Bebas Neue", "Display", &[400], false),
        ("Anton", "Sans Serif", &[400], false),
        ("Syne", "Display", &[400, 500, 600, 700, 800], false),
        ("Space Grotesk", "Sans Serif", &[300, 400, 500, 600, 700], false),
        ("DM Sans", "Sans Serif", &[400, 500, 700], true),
        ("Plus Jakarta Sans", "Sans Serif", &[200, 300, 400, 500, 600, 700, 800], true),
        ("Outfit", "Sans Serif", &[100, 200, 300, 400, 500, 600, 700, 800, 900], false),
        ("Manrope", "Sans Serif", &[200, 300, 400, 500, 600, 700, 800], false),
        ("Archivo", "Sans Serif", &[100, 200, 300, 400, 500, 600, 700, 800, 900], true),
        ("Archivo Black", "Sans Serif", &[400], false),
        ("Work Sans", "Sans Serif", &[100, 200, 300, 400, 500, 600, 700, 800, 900], true),
        ("Raleway", "Sans Serif", &[100, 200, 300, 400, 500, 600, 700, 800, 900], true),
        ("Nunito", "Sans Serif", &[200, 300, 400, 500, 600, 700, 800, 900], true),
        ("Rubik", "Sans Serif", &[300, 400, 500, 600, 700, 800, 900], true),
        ("Barlow Condensed", "Sans Serif", &[100, 200, 300, 400, 500, 600, 700, 800, 900], true),
        ("Playfair Display", "Serif", &[400, 500, 600, 700, 800, 900], true),
        ("Merriweather", "Serif", &[300, 400, 700, 900], true),
        ("Lora", "Serif", &[400, 500, 600, 700], true),
        ("Instrument Serif", "Serif", &[400], true),
        ("DM Serif Display", "Serif", &[400], true),
        ("Cinzel", "Serif", &[400, 500, 600, 700, 800, 900], false),
        ("Fraunces", "Serif", &[100, 200, 300, 400, 500, 600, 700, 800, 900], true),
        ("JetBrains Mono", "Monospace", &[100, 200, 300, 400, 500, 600, 700, 800], true),
        ("Fira Code", "Monospace", &[300, 400, 500, 600, 700], false),
        ("Space Mono", "Monospace", &[400, 700], true),
        ("IBM Plex Mono", "Monospace", &[100, 200, 300, 400, 500, 600, 700], true),
        ("Bangers", "Display", &[400], false),
        ("Righteous", "Display", &[400], false),
        ("Unbounded", "Display", &[200, 300, 400, 500, 600, 700, 800, 900], false),
        ("Permanent Marker", "Handwriting", &[400], false),
        ("Caveat", "Handwriting", &[400, 500, 600, 700], false),
        ("Pacifico", "Handwriting", &[400], false),
        ("Dancing Script", "Handwriting", &[400, 500, 600, 700], false),
    ];
    specs
        .iter()
        .enumerate()
        .map(|(i, (family, category, weights, has_italic))| FontFamily {
            family: (*family).to_string(),
            category: (*category).to_string(),
            weights: weights.to_vec(),
            has_italic: *has_italic,
            popularity: (i + 1) as u32,
        })
        .collect()
}

pub fn parse_metadata_catalog(raw: &str) -> Result<Vec<FontFamily>, String> {
    // Google Fonts metadata endpoint prefixes JSON with `)]}'\n`.
    let cleaned = raw
        .trim_start()
        .strip_prefix(")]}'")
        .unwrap_or(raw)
        .trim_start();
    let val: serde_json::Value =
        serde_json::from_str(cleaned).map_err(|e| format!("Invalid font metadata: {e}"))?;
    let list = val
        .get("familyMetadataList")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "Missing family list".to_string())?;

    let mut out = Vec::with_capacity(list.len());
    for (idx, item) in list.iter().enumerate() {
        let Some(family) = item.get("family").and_then(|v| v.as_str()) else {
            continue;
        };
        let category = item
            .get("category")
            .and_then(|v| v.as_str())
            .unwrap_or("Sans Serif")
            .to_string();
        let popularity = item
            .get("popularity")
            .and_then(|v| v.as_u64())
            .map(|n| n as u32)
            .unwrap_or((idx + 1) as u32);
        let mut weights: Vec<u16> = Vec::new();
        let mut has_italic = false;
        if let Some(fonts_obj) = item.get("fonts").and_then(|v| v.as_object()) {
            for key in fonts_obj.keys() {
                if let Some(num_str) = key.strip_suffix('i') {
                    has_italic = true;
                    if let Ok(w) = num_str.parse::<u16>() {
                        if !weights.contains(&w) {
                            weights.push(w);
                        }
                    }
                } else if let Ok(w) = key.parse::<u16>() {
                    if !weights.contains(&w) {
                        weights.push(w);
                    }
                }
            }
        }
        if weights.is_empty() {
            weights.push(400);
        }
        weights.sort_unstable();
        out.push(FontFamily {
            family: family.to_string(),
            category,
            weights,
            has_italic,
            popularity,
        });
    }
    out.sort_by_key(|f| f.popularity);
    Ok(out)
}

pub async fn load_catalog(
    http: &Client,
    override_root: Option<&str>,
) -> Result<Vec<FontFamily>, String> {
    let cache_path = cache::app_data_root(override_root).join(CATALOG_CACHE_FILE);
    if let Ok(raw) = tokio::fs::read_to_string(&cache_path).await {
        if let Ok(cached) = serde_json::from_str::<CachedCatalog>(&raw) {
            if now_unix().saturating_sub(cached.saved_at) < CATALOG_TTL_SECS
                && cached.families.len() > 100
            {
                return Ok(cached.families);
            }
        }
    }

    let resp = http
        .get(CATALOG_URL)
        .header("User-Agent", WOFF2_UA)
        .timeout(Duration::from_secs(12))
        .send()
        .await
        .map_err(|_| "Offline — using built-in font list".to_string())?;
    if !resp.status().is_success() {
        return Err(format!("Font catalog HTTP {}", resp.status().as_u16()));
    }
    let body = resp.text().await.map_err(|e| e.to_string())?;
    let families = parse_metadata_catalog(&body)?;

    if let Some(parent) = cache_path.parent() {
        let _ = tokio::fs::create_dir_all(parent).await;
    }
    let cached = CachedCatalog {
        saved_at: now_unix(),
        families: families.clone(),
    };
    if let Ok(json) = serde_json::to_string(&cached) {
        let _ = tokio::fs::write(&cache_path, json).await;
    }
    Ok(families)
}

pub fn build_css2_url(family: &str, weights: &[u16], include_italic: bool) -> String {
    let encoded_family = urlencoding::encode(family).replace("%20", "+");
    let mut ws: Vec<u16> = if weights.is_empty() {
        vec![400]
    } else {
        weights.to_vec()
    };
    ws.sort_unstable();
    ws.dedup();
    if include_italic {
        let mut pairs = Vec::with_capacity(ws.len() * 2);
        for w in &ws {
            pairs.push(format!("0,{w}"));
        }
        for w in &ws {
            pairs.push(format!("1,{w}"));
        }
        format!(
            "https://fonts.googleapis.com/css2?family={encoded_family}:ital,wght@{}&display=swap",
            pairs.join(";")
        )
    } else {
        let list: Vec<String> = ws.iter().map(u16::to_string).collect();
        format!(
            "https://fonts.googleapis.com/css2?family={encoded_family}:wght@{}&display=swap",
            list.join(";")
        )
    }
}

/// Builds a tiny subsetted Google Fonts CSS2 request containing only glyphs in `sample_text`.
pub fn build_css2_preview_url(
    family: &str,
    weight: u16,
    italic: bool,
    sample_text: &str,
) -> String {
    let encoded_family = urlencoding::encode(family).replace("%20", "+");
    let mut chars: Vec<char> = sample_text.chars().collect();
    chars.sort_unstable();
    chars.dedup();
    let unique_text: String = chars.into_iter().collect();
    let encoded_text = urlencoding::encode(&unique_text);
    if italic {
        format!(
            "https://fonts.googleapis.com/css2?family={encoded_family}:ital,wght@1,{weight}&text={encoded_text}"
        )
    } else {
        format!(
            "https://fonts.googleapis.com/css2?family={encoded_family}:wght@{weight}&text={encoded_text}"
        )
    }
}

/// Human-readable single weight name (never a cryptic number).
pub fn weight_name(weight: u16) -> &'static str {
    match weight {
        100 => "Thin",
        200 => "ExtraLight",
        300 => "Light",
        400 => "Regular",
        500 => "Medium",
        600 => "SemiBold",
        700 => "Bold",
        800 => "ExtraBold",
        900 => "Black",
        w if w < 250 => "ExtraLight",
        w if w < 350 => "Light",
        w if w < 450 => "Regular",
        w if w < 550 => "Medium",
        w if w < 650 => "SemiBold",
        w if w < 750 => "Bold",
        w if w < 850 => "ExtraBold",
        _ => "Black",
    }
}

/// Designer-friendly weight range phrasing (e.g. `"Thin to Black"` or `"Regular"`).
pub fn weight_range_words(weights: &[u16]) -> String {
    let first = weights.first().copied().unwrap_or(400);
    let last = weights.last().copied().unwrap_or(first);
    if first == last {
        weight_name(first).to_string()
    } else {
        format!("{} to {}", weight_name(first), weight_name(last))
    }
}

/// Quiet typographic style summary (e.g. `"9 weights · Italic"` or `"Regular only"`).
pub fn style_summary(weights: &[u16], has_italic: bool) -> String {
    let count = weights.len();
    match (count, has_italic) {
        (0 | 1, false) => "Single weight".to_string(),
        (0 | 1, true) => "Upright & Italic".to_string(),
        (n, false) => format!("{n} weights"),
        (n, true) => format!("{n} weights · Italic"),
    }
}

/// Extracts the internal font family name from an SFNT/TTF/OTF `name` table.
/// Prefers nameID 1 (font family) for Win32 GDI `CreateFontW`, falling back to nameID 16.
pub fn extract_ttf_family_name(bytes: &[u8]) -> Option<String> {
    if bytes.len() < 12 {
        return None;
    }
    let read_u16 = |off: usize| -> Option<u16> {
        let s = bytes.get(off..off + 2)?;
        Some(u16::from_be_bytes([s[0], s[1]]))
    };
    let read_u32 = |off: usize| -> Option<u32> {
        let s = bytes.get(off..off + 4)?;
        Some(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
    };

    let num_tables = read_u16(4)? as usize;
    let mut name_off: Option<usize> = None;
    let mut name_len: usize = 0;
    for i in 0..num_tables.min(64) {
        let rec = 12 + i * 16;
        let tag = bytes.get(rec..rec + 4)?;
        if tag == b"name" {
            name_off = Some(read_u32(rec + 8)? as usize);
            name_len = read_u32(rec + 12)? as usize;
            break;
        }
    }
    let base = name_off?;
    let table = bytes.get(base..base.checked_add(name_len)?)?;
    if table.len() < 6 {
        return None;
    }
    let count = u16::from_be_bytes([table[2], table[3]]) as usize;
    let string_off = u16::from_be_bytes([table[4], table[5]]) as usize;
    let strings = table.get(string_off..)?;

    let mut id1: Option<String> = None;
    let mut id16: Option<String> = None;

    for i in 0..count.min(256) {
        let rec = 6 + i * 12;
        if rec + 12 > table.len() {
            break;
        }
        let platform = u16::from_be_bytes([table[rec], table[rec + 1]]);
        let name_id = u16::from_be_bytes([table[rec + 6], table[rec + 7]]);
        if name_id != 1 && name_id != 16 {
            continue;
        }
        let len = u16::from_be_bytes([table[rec + 8], table[rec + 9]]) as usize;
        let off = u16::from_be_bytes([table[rec + 10], table[rec + 11]]) as usize;
        let Some(raw) = strings.get(off..off.checked_add(len)?) else {
            continue;
        };
        let decoded = if platform == 3 || platform == 0 {
            let mut u16s = Vec::with_capacity(raw.len() / 2);
            for ch in raw.chunks_exact(2) {
                u16s.push(u16::from_be_bytes([ch[0], ch[1]]));
            }
            String::from_utf16(&u16s).ok()
        } else if platform == 1 {
            Some(raw.iter().map(|&b| b as char).collect())
        } else {
            None
        };
        if let Some(s) = decoded.map(|v| v.trim().to_string()).filter(|v| !v.is_empty()) {
            if name_id == 1 && (platform == 3 || id1.is_none()) {
                id1 = Some(s);
            } else if name_id == 16 && (platform == 3 || id16.is_none()) {
                id16 = Some(s);
            }
        }
    }
    id1.or(id16)
}

pub fn preview_cache_dir(override_root: Option<&str>) -> PathBuf {
    cache::app_data_root(override_root).join("font-previews")
}

pub fn preview_cache_key(
    family: &str,
    weight: u16,
    italic: bool,
    font_px: i32,
    sample_text: &str,
) -> String {
    let raw = format!("{family}|{weight}|{italic}|{font_px}|{sample_text}");
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in raw.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

/// Reads natural PNG pixel dimensions `(w, h)` from the IHDR header.
pub fn png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    if w > 0 && h > 0 { Some((w, h)) } else { None }
}

/// Asynchronously fetches a subsetted Google Font TTF (2–10 KB), rasterizes the requested
/// text sample into a crisp transparent white PNG, caches it on disk, and returns `(png, w, h)`.
pub async fn fetch_and_render_preview(
    http: &Client,
    family: &str,
    weight: u16,
    italic: bool,
    font_px: i32,
    sample_text: &str,
    override_root: Option<&str>,
) -> Result<(Vec<u8>, u32, u32), String> {
    let key = preview_cache_key(family, weight, italic, font_px, sample_text);
    let cache_dir = preview_cache_dir(override_root);
    let cache_file = cache_dir.join(format!("{key}.png"));

    if let Ok(cached) = tokio::fs::read(&cache_file).await {
        if let Some((w, h)) = png_dimensions(&cached) {
            return Ok((cached, w, h));
        }
    }

    let css_url = build_css2_preview_url(family, weight, italic, sample_text);
    let resp = http
        .get(&css_url)
        .header("User-Agent", TTF_UA)
        .timeout(Duration::from_secs(10))
        .send()
        .await
        .map_err(|e| format!("Preview fetch failed: {e}"))?;

    let css = if !resp.status().is_success() {
        // Fallback: retry upright Regular if requested weight/italic isn't offered.
        let fb_url = build_css2_preview_url(family, 400, false, sample_text);
        let r2 = http
            .get(&fb_url)
            .header("User-Agent", TTF_UA)
            .timeout(Duration::from_secs(10))
            .send()
            .await
            .map_err(|e| format!("Preview fetch failed: {e}"))?;
        if !r2.status().is_success() {
            return Err(format!("Preview unavailable ({})", r2.status().as_u16()));
        }
        r2.text().await.map_err(|e| e.to_string())?
    } else {
        resp.text().await.map_err(|e| e.to_string())?
    };

    let variants = parse_css_variants(&css, family);
    let Some(var) = variants.first() else {
        return Err("No preview font URL".into());
    };

    let f_resp = http
        .get(&var.url)
        .header("User-Agent", TTF_UA)
        .timeout(Duration::from_secs(12))
        .send()
        .await
        .map_err(|e| format!("Preview font download failed: {e}"))?;
    if !f_resp.status().is_success() {
        return Err(format!("Preview font HTTP {}", f_resp.status().as_u16()));
    }
    let font_bytes = f_resp.bytes().await.map_err(|e| e.to_string())?;
    if font_bytes.len() > 8 * 1024 * 1024 || !is_gdi_font_bytes(&font_bytes) {
        return Err("Preview requires TrueType/OpenType font bytes".into());
    }

    let internal_name = extract_ttf_family_name(&font_bytes).unwrap_or_else(|| family.to_string());
    let sample_owned = sample_text.to_string();
    let bytes_vec = font_bytes.to_vec();
    let eff_weight = var.weight;
    let eff_italic = var.italic;

    let (png_bytes, pw, ph) = tokio::task::spawn_blocking(move || {
        crate::platform::win32::render_font_preview_png(
            &bytes_vec,
            &internal_name,
            &sample_owned,
            font_px,
            eff_weight,
            eff_italic,
        )
    })
    .await
    .map_err(|e| format!("Preview render panic: {e}"))??;

    let _ = tokio::fs::create_dir_all(&cache_dir).await;
    let tmp = cache_file.with_extension("png.tmp");
    if tokio::fs::write(&tmp, &png_bytes).await.is_ok() {
        let _ = tokio::fs::rename(&tmp, &cache_file).await;
    } else {
        let _ = tokio::fs::write(&cache_file, &png_bytes).await;
    }
    Ok((png_bytes, pw, ph))
}

pub fn parse_css_variants(css: &str, fallback_family: &str) -> Vec<FontVariantFile> {
    static BLOCK_RE: OnceLock<Regex> = OnceLock::new();
    static FAMILY_RE: OnceLock<Regex> = OnceLock::new();
    static STYLE_RE: OnceLock<Regex> = OnceLock::new();
    static WEIGHT_RE: OnceLock<Regex> = OnceLock::new();
    static URL_RE: OnceLock<Regex> = OnceLock::new();

    let block_re = BLOCK_RE.get_or_init(|| Regex::new(r"@font-face\s*\{([^}]*)\}").unwrap());
    let family_re = FAMILY_RE.get_or_init(|| Regex::new(r"font-family\s*:\s*['\x22]?([^'\x22;]+)['\x22]?").unwrap());
    let style_re = STYLE_RE.get_or_init(|| Regex::new(r"font-style\s*:\s*([a-zA-Z]+)").unwrap());
    let weight_re = WEIGHT_RE.get_or_init(|| Regex::new(r"font-weight\s*:\s*(\d+)").unwrap());
    let url_re = URL_RE.get_or_init(|| Regex::new(r"url\(\s*['\x22]?(https?://[^'\x22\)\s]+)['\x22]?\s*\)").unwrap());

    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for cap in block_re.captures_iter(css) {
        let block = &cap[1];
        let Some(url_cap) = url_re.captures(block) else {
            continue;
        };
        let url = url_cap[1].to_string();
        let family = family_re
            .captures(block)
            .map(|c| c[1].trim().to_string())
            .unwrap_or_else(|| fallback_family.to_string());
        let italic = style_re
            .captures(block)
            .map(|c| c[1].eq_ignore_ascii_case("italic"))
            .unwrap_or(false);
        let weight = weight_re
            .captures(block)
            .and_then(|c| c[1].parse::<u16>().ok())
            .unwrap_or(400);

        // Prefer the last (latin) unicode-range match for a given (weight, italic) when WOFF2
        // returns multiple subsets; deduplicate exact URLs.
        let key = (weight, italic, url.clone());
        if seen.insert(key) {
            out.push(FontVariantFile {
                family,
                weight,
                italic,
                url,
            });
        }
    }
    // Keep one representative file per (weight, italic) preferring the final/latin block.
    let mut dedup: std::collections::BTreeMap<(u16, bool), FontVariantFile> =
        std::collections::BTreeMap::new();
    for v in out {
        dedup.insert((v.weight, v.italic), v);
    }
    dedup.into_values().collect()
}

pub fn weight_label(weight: u16, italic: bool) -> String {
    let base = match weight {
        100 => "Thin",
        200 => "ExtraLight",
        300 => "Light",
        400 => "Regular",
        500 => "Medium",
        600 => "SemiBold",
        700 => "Bold",
        800 => "ExtraBold",
        900 => "Black",
        other => return if italic { format!("{other}Italic") } else { format!("{other}") },
    };
    if italic {
        if weight == 400 {
            "Italic".to_string()
        } else {
            format!("{base}Italic")
        }
    } else {
        base.to_string()
    }
}

pub async fn download_font_family(
    http: &Client,
    family: &str,
    weights: &[u16],
    include_italic: bool,
    format: FontFormat,
    override_root: Option<&str>,
    install_after: bool,
    on_progress: impl Fn(f32, String) + Send + Sync,
) -> Result<(PathBuf, Vec<PathBuf>, usize), String> {
    let css_url = build_css2_url(family, weights, include_italic);
    let resp = http
        .get(&css_url)
        .header("User-Agent", format.user_agent())
        .timeout(Duration::from_secs(12))
        .send()
        .await
        .map_err(|e| format!("Network error: {e}"))?;

    // If italic request fails (font has no italic axis), retry upright only.
    let css = if !resp.status().is_success() && include_italic {
        let fallback_url = build_css2_url(family, weights, false);
        let r2 = http
            .get(&fallback_url)
            .header("User-Agent", format.user_agent())
            .timeout(Duration::from_secs(12))
            .send()
            .await
            .map_err(|e| format!("Network error: {e}"))?;
        if !r2.status().is_success() {
            return Err(format!("Font unavailable (HTTP {})", r2.status().as_u16()));
        }
        r2.text().await.map_err(|e| e.to_string())?
    } else if !resp.status().is_success() {
        return Err(format!("Font unavailable (HTTP {})", resp.status().as_u16()));
    } else {
        resp.text().await.map_err(|e| e.to_string())?
    };

    let variants = parse_css_variants(&css, family);
    if variants.is_empty() {
        return Err("No downloadable font files found".into());
    }

    let dir = fonts_download_dir(override_root, family);
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| e.to_string())?;

    let mut saved_paths = Vec::with_capacity(variants.len());
    let mut installed = 0usize;
    let total = variants.len().max(1);
    let safe_fam = sanitize_font_dir_name(family).replace(' ', "");

    for (idx, var) in variants.iter().enumerate() {
        let style_name = weight_label(var.weight, var.italic);
        on_progress(
            idx as f32 / total as f32,
            format!("{family} {style_name}"),
        );

        let f_resp = http
            .get(&var.url)
            .header("User-Agent", format.user_agent())
            .timeout(Duration::from_secs(20))
            .send()
            .await
            .map_err(|e| format!("Download failed: {e}"))?;
        if !f_resp.status().is_success() {
            continue;
        }
        let bytes = f_resp.bytes().await.map_err(|e| e.to_string())?;
        if bytes.len() > 25 * 1024 * 1024 || !is_valid_font_bytes(&bytes) {
            continue;
        }
        let file_name = format!("{safe_fam}-{style_name}.{}", format.ext());
        let target: PathBuf = dir.join(&file_name);
        tokio::fs::write(&target, &bytes)
            .await
            .map_err(|e| e.to_string())?;

        if install_after && format == FontFormat::Ttf {
            let reg_name = format!("{family} {style_name} (TrueType)");
            if install_font_file(&target, &reg_name).is_ok() {
                installed += 1;
            }
        }
        saved_paths.push(target);
    }

    if saved_paths.is_empty() {
        return Err("No valid font files downloaded".into());
    }
    on_progress(1.0, format!("{} files", saved_paths.len()));
    Ok((dir, saved_paths, installed))
}

#[cfg(windows)]
pub fn install_font_file(src: &Path, display_name: &str) -> Result<(), String> {
    crate::platform::win32::install_user_font(src, display_name)
}

#[cfg(not(windows))]
pub fn install_font_file(_src: &Path, _display_name: &str) -> Result<(), String> {
    Err("Font install is only supported on Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_metadata_with_xssi_prefix() {
        let raw = ")]}'\n{\"familyMetadataList\":[{\"family\":\"Inter\",\"category\":\"Sans Serif\",\"popularity\":1,\"fonts\":{\"400\":{},\"700\":{},\"400i\":{}}}]}";
        let list = parse_metadata_catalog(raw).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].family, "Inter");
        assert_eq!(list[0].weights, vec![400, 700]);
        assert!(list[0].has_italic);
    }

    #[test]
    fn builds_css2_url_and_parses_variants() {
        let url = build_css2_url("Space Grotesk", &[700, 400], true);
        assert!(url.contains("family=Space+Grotesk:ital,wght@0,400;0,700;1,400;1,700"));
        let css = r#"
@font-face {
  font-family: 'Space Grotesk';
  font-style: normal;
  font-weight: 400;
  src: url(https://fonts.gstatic.com/s/spacegrotesk/v16/regular.ttf) format('truetype');
}
@font-face {
  font-family: 'Space Grotesk';
  font-style: italic;
  font-weight: 700;
  src: url(https://fonts.gstatic.com/s/spacegrotesk/v16/bolditalic.ttf) format('truetype');
}
"#;
        let vars = parse_css_variants(css, "Space Grotesk");
        assert_eq!(vars.len(), 2);
        assert_eq!(vars[0].weight, 400);
        assert!(!vars[0].italic);
        assert_eq!(vars[1].weight, 700);
        assert!(vars[1].italic);
    }

    #[test]
    fn validates_font_magic_bytes() {
        assert!(is_valid_font_bytes(&[0x00, 0x01, 0x00, 0x00, 0, 0, 0, 0, 0, 0, 0, 0]));
        assert!(is_valid_font_bytes(b"OTTO00000000"));
        assert!(is_valid_font_bytes(b"wOF200000000"));
        assert!(!is_valid_font_bytes(b"<html>nope</html>"));
    }

    #[test]
    fn builds_preview_url_and_friendly_weight_labels() {
        let u = build_css2_preview_url("Playfair Display", 700, true, "Playfair Display");
        assert!(u.contains("family=Playfair+Display:ital,wght@1,700"));
        assert!(u.contains("&text="));
        assert_eq!(weight_name(400), "Regular");
        assert_eq!(weight_name(600), "SemiBold");
        assert_eq!(weight_range_words(&[100, 400, 900]), "Thin to Black");
        assert_eq!(weight_range_words(&[400]), "Regular");
        assert_eq!(style_summary(&[400], false), "Single weight");
        assert_eq!(style_summary(&[400, 700], true), "2 weights · Italic");
    }

    #[test]
    fn extracts_ttf_family_name_safely() {
        assert!(extract_ttf_family_name(b"short").is_none());
        // Minimal valid SFNT header + single `name` table with UTF-16BE nameID 1 = "Demo".
        let mut ttf = Vec::new();
        ttf.extend_from_slice(&[0x00, 0x01, 0x00, 0x00]); // sfntVersion
        ttf.extend_from_slice(&1u16.to_be_bytes()); // numTables
        ttf.extend_from_slice(&[0u8; 6]); // searchRange, entrySelector, rangeShift
        let table_off = 12 + 16;
        let name_utf16: Vec<u8> = "Demo".encode_utf16().flat_map(|c| c.to_be_bytes()).collect();
        let mut tbl = Vec::new();
        tbl.extend_from_slice(&0u16.to_be_bytes()); // format
        tbl.extend_from_slice(&1u16.to_be_bytes()); // count
        tbl.extend_from_slice(&18u16.to_be_bytes()); // stringOffset (6 + 12)
        // NameRecord: platform=3, encoding=1, lang=0x0409, nameID=1, len, off=0
        tbl.extend_from_slice(&3u16.to_be_bytes());
        tbl.extend_from_slice(&1u16.to_be_bytes());
        tbl.extend_from_slice(&0x0409u16.to_be_bytes());
        tbl.extend_from_slice(&1u16.to_be_bytes());
        tbl.extend_from_slice(&(name_utf16.len() as u16).to_be_bytes());
        tbl.extend_from_slice(&0u16.to_be_bytes());
        tbl.extend_from_slice(&name_utf16);
        ttf.extend_from_slice(b"name");
        ttf.extend_from_slice(&0u32.to_be_bytes()); // checksum
        ttf.extend_from_slice(&(table_off as u32).to_be_bytes());
        ttf.extend_from_slice(&(tbl.len() as u32).to_be_bytes());
        ttf.extend_from_slice(&tbl);
        assert_eq!(extract_ttf_family_name(&ttf).as_deref(), Some("Demo"));
    }

    #[cfg(windows)]
    #[test]
    fn renders_real_ttf_preview_png_on_windows() {
        // Test against a real Google Fonts subset if downloaded in %TEMP%, otherwise Segoe UI.
        let candidates = [
            std::env::temp_dir().join("gf_test.ttf"),
            PathBuf::from(r"C:\Windows\Fonts\segoeui.ttf"),
            PathBuf::from(r"C:\Windows\Fonts\arial.ttf"),
        ];
        let path = candidates.iter().find(|p| p.exists()).expect("system font exists");
        let bytes = std::fs::read(path).expect("read font");
        assert!(is_gdi_font_bytes(&bytes));
        let fam = extract_ttf_family_name(&bytes).expect("extract family");
        let sample = if path.ends_with("gf_test.ttf") {
            "PlayfairDisplay"
        } else {
            "Hello Font"
        };
        let (png, w, h) = crate::platform::win32::render_font_preview_png(
            &bytes, &fam, sample, 44, 400, false,
        )
        .expect("render preview PNG");
        assert!(w > 20 && h > 10, "unexpected preview dims {w}x{h}");
        assert_eq!(png_dimensions(&png), Some((w, h)));
        assert!(png.len() > 200);
        // Save a copy in scratch for manual visual check if desired.
        let out = std::env::temp_dir().join("pps_font_preview_check.png");
        let _ = std::fs::write(&out, &png);
    }
}
