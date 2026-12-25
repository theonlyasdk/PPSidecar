use super::{
    BROWSER_UA, CacheState, MediaItem, decode_html_entities, infer_alpha_hint, infer_format,
    is_challenge, make_id,
};
use regex::Regex;
use reqwest::Client;
use serde::Deserialize;
use std::collections::HashSet;
use std::sync::OnceLock;
use std::time::Duration;

fn floor_char_boundary(s: &str, mut idx: usize) -> usize {
    if idx >= s.len() {
        return s.len();
    }
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fn ceil_char_boundary(s: &str, mut idx: usize) -> usize {
    if idx >= s.len() {
        return s.len();
    }
    while idx < s.len() && !s.is_char_boundary(idx) {
        idx += 1;
    }
    idx
}

#[derive(Deserialize)]
struct BingMeta {
    murl: Option<String>,
    turl: Option<String>,
    purl: Option<String>,
    t: Option<String>,
    desc: Option<String>,
}

pub async fn search(
    client: &Client,
    query: &str,
    gifs_only: bool,
) -> Result<(Vec<MediaItem>, bool), String> {
    let filter = if gifs_only {
        "&qft=+filterui:photo-animatedgif"
    } else {
        ""
    };
    let url = format!(
        "https://www.bing.com/images/async?q={}&first=0&count=35&adlt=moderate{filter}",
        urlencoding::encode(query)
    );
    let resp = client
        .get(&url)
        .header("User-Agent", BROWSER_UA)
        .header("Accept", "text/html,application/xhtml+xml")
        .header("Accept-Language", "en-US,en;q=0.9")
        .timeout(Duration::from_secs(9))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    let status = resp.status().as_u16();
    let html = resp.text().await.map_err(|e| e.to_string())?;
    if is_challenge(status, &html) {
        return Ok((vec![], true));
    }
    if !(200..300).contains(&status) {
        return Err(format!("HTTP {status}"));
    }

    static TILE_RE: OnceLock<Regex> = OnceLock::new();
    static SIZE_RE: OnceLock<Regex> = OnceLock::new();
    let tile_re = TILE_RE.get_or_init(|| Regex::new(r#"\sm="(\{[^"]+\})""#).unwrap());
    let size_re = SIZE_RE.get_or_init(|| Regex::new(r"(?i)(\d{2,5})\s*[×x]\s*(\d{2,5})").unwrap());

    let mut seen = HashSet::new();
    let mut results = Vec::new();
    for cap in tile_re.captures_iter(&html) {
        let Some(m) = cap.get(0) else { continue };
        let Some(json_cap) = cap.get(1) else { continue };
        let decoded = decode_html_entities(json_cap.as_str());
        let Ok(meta) = serde_json::from_str::<BingMeta>(&decoded) else { continue };
        let Some(full_url) = meta
            .murl
            .map(|s| s.trim().to_string())
            .filter(|s| s.starts_with("http"))
        else {
            continue;
        };
        if gifs_only && !full_url.to_lowercase().contains(".gif") {
            continue;
        }
        if !seen.insert(full_url.clone()) {
            continue;
        }

        let thumb_url = meta
            .turl
            .map(|s| s.trim().to_string())
            .filter(|s| s.starts_with("http"))
            .unwrap_or_else(|| full_url.clone());

        let start = floor_char_boundary(&html, m.start().saturating_sub(200));
        let end = ceil_char_boundary(&html, (m.end() + 400).min(html.len()));
        let slice = &html[start..end];
        let (width, height) = size_re
            .captures(slice)
            .and_then(|c| Some((c.get(1)?.as_str().parse().ok()?, c.get(2)?.as_str().parse().ok()?)))
            .unwrap_or((0, 0));

        let title = meta
            .t
            .or(meta.desc)
            .unwrap_or_else(|| "Image".into())
            .trim()
            .to_string();
        let (ext, mime) = if gifs_only {
            ("gif".into(), "image/gif".into())
        } else {
            infer_format(&full_url, "image/jpeg")
        };
        let alpha = infer_alpha_hint(&title, &full_url, &mime);

        results.push(MediaItem {
            id: make_id("bing", &full_url),
            title,
            source: "bing".into(),
            source_label: "Bing".into(),
            source_page_url: meta.purl.unwrap_or_else(|| full_url.clone()),
            thumb_url,
            full_url,
            width,
            height,
            extension: ext,
            has_alpha_hint: alpha,
            license_hint: None,
            quality_score: 0,
            cache_state: CacheState::Idle,
            cached_path: None,
            cache_error: None,
        });
    }

    Ok((results, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_boundaries_handle_multibyte_chars() {
        let s = "abc 1920×1080 🎬 def";
        let mid = s.find('×').unwrap() + 1;
        let start = floor_char_boundary(s, mid);
        let end = ceil_char_boundary(s, mid);
        assert!(s.is_char_boundary(start));
        assert!(s.is_char_boundary(end));
        assert_eq!(&s[start..end], "×");
    }
}
