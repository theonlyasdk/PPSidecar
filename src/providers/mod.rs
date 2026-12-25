pub mod bing;
pub mod giphy;
pub mod openverse;
pub mod tenor;
pub mod wikimedia;

use crate::config::SearchMode;
use reqwest::Client;
use std::collections::HashSet;

pub const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheState {
    Idle,
    Downloading,
    Cached,
    Error,
}

#[derive(Debug, Clone)]
pub struct MediaItem {
    pub id: String,
    pub title: String,
    pub source: String,
    pub source_label: String,
    pub source_page_url: String,
    pub thumb_url: String,
    pub full_url: String,
    pub width: u32,
    pub height: u32,
    pub extension: String,
    pub has_alpha_hint: bool,
    pub license_hint: Option<String>,
    pub quality_score: u32,
    pub cache_state: CacheState,
    pub cached_path: Option<String>,
    pub cache_error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderState {
    Ok,
    Empty,
    Throttled,
    Error,
}

#[derive(Debug, Clone)]
pub struct ProviderStatus {
    pub id: String,
    pub label: String,
    pub state: ProviderState,
    #[allow(dead_code)]
    pub count: usize,
    pub message: Option<String>,
}

pub struct SearchResponse {
    pub results: Vec<MediaItem>,
    pub statuses: Vec<ProviderStatus>,
}

pub fn fnv1a_hex(input: &str) -> String {
    let mut hash: u32 = 0x811c9dc5;
    for b in input.bytes() {
        hash ^= b as u32;
        hash = hash.wrapping_mul(0x01000193);
    }
    format!("{hash:08x}")
}

pub fn make_id(source: &str, url: &str) -> String {
    format!("{source}_{}", fnv1a_hex(url))
}

pub fn slugify_query(query: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in query.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
    }
    out.trim_matches('-').to_string()
}

pub fn title_from_slug(url: &str, fallback: &str) -> String {
    let file = url.split('/').next_back().unwrap_or(fallback);
    let stem = file.split('?').next().unwrap_or(file);
    let stem = stem.rsplit_once('.').map(|(a, _)| a).unwrap_or(stem);
    let cleaned = stem.replace(['-', '_'], " ").trim().to_string();
    if cleaned.len() < 3 { fallback.into() } else { cleaned }
}

pub fn infer_format(url: &str, fallback_mime: &str) -> (String, String) {
    let clean = url
        .split('?')
        .next()
        .unwrap_or(url)
        .split('#')
        .next()
        .unwrap_or(url)
        .to_lowercase();
    if clean.ends_with(".gif") {
        return ("gif".into(), "image/gif".into());
    }
    if clean.ends_with(".png") {
        return ("png".into(), "image/png".into());
    }
    if clean.ends_with(".webp") {
        return ("webp".into(), "image/webp".into());
    }
    if clean.ends_with(".svg") {
        return ("svg".into(), "image/svg+xml".into());
    }
    if clean.ends_with(".avif") {
        return ("avif".into(), "image/avif".into());
    }
    if clean.ends_with(".jpeg") || clean.ends_with(".jpg") {
        return ("jpg".into(), "image/jpeg".into());
    }
    let m = fallback_mime.to_lowercase();
    if m.contains("gif") {
        ("gif".into(), "image/gif".into())
    } else if m.contains("png") {
        ("png".into(), "image/png".into())
    } else if m.contains("webp") {
        ("webp".into(), "image/webp".into())
    } else if m.contains("svg") {
        ("svg".into(), "image/svg+xml".into())
    } else {
        ("jpg".into(), "image/jpeg".into())
    }
}

pub fn infer_alpha_hint(title: &str, url: &str, mime: &str) -> bool {
    if mime == "image/svg+xml" {
        return true;
    }
    let hay = format!("{title} {url}").to_lowercase();
    if mime == "image/png" || hay.contains(".png") {
        return [
            "transparent",
            "no background",
            "nobg",
            "cutout",
            "icon",
            "logo",
            "sticker",
            "overlay",
            "png",
        ]
        .iter()
        .any(|k| hay.contains(k));
    }
    false
}

pub fn decode_html_entities(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
}

pub fn is_challenge(status: u16, body: &str) -> bool {
    if matches!(status, 403 | 429 | 503) {
        return true;
    }
    let head: String = body.chars().take(4000).collect();
    let lower = head.to_lowercase();
    [
        "cf-challenge",
        "captcha",
        "verify you are human",
        "unusual traffic",
        "anomaly-modal",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

/// Fetches `(status, body)` with short retry + backoff on transient errors (timeouts / 5xx).
pub async fn get_text_with_retry(
    client: &Client,
    url: &str,
    user_agent: &str,
    accept: &str,
) -> Result<(u16, String), String> {
    let delays_ms = [0u64, 350, 900];
    let mut last_err = String::new();
    for (idx, delay) in delays_ms.iter().enumerate() {
        if *delay > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(*delay)).await;
        }
        let resp = client
            .get(url)
            .header("User-Agent", user_agent)
            .header("Accept", accept)
            .header("Accept-Language", "en-US,en;q=0.9")
            .timeout(std::time::Duration::from_secs(9))
            .send()
            .await;
        match resp {
            Ok(r) => {
                let status = r.status().as_u16();
                match r.text().await {
                    Ok(body) => {
                        if matches!(status, 500 | 502 | 504) && idx + 1 < delays_ms.len() {
                            last_err = format!("HTTP {status}");
                            continue;
                        }
                        return Ok((status, body));
                    }
                    Err(e) => {
                        last_err = e.to_string();
                    }
                }
            }
            Err(e) => {
                last_err = e.to_string();
            }
        }
    }
    Err(last_err)
}

pub fn score_item(item: &MediaItem, query: &str) -> u32 {
    let mut s: i32 = 45;
    if matches!(item.source.as_str(), "bing" | "tenor" | "giphy") {
        s += 16;
    } else if item.source == "openverse" {
        s += 8;
    }
    let max_dim = item.width.max(item.height);
    if max_dim >= 1280 {
        s += 14;
    } else if max_dim >= 720 || max_dim == 0 {
        s += 10;
    } else if max_dim < 350 {
        s -= 20;
    }
    let toks: Vec<String> = query
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| t.len() >= 2)
        .map(String::from)
        .collect();
    if !toks.is_empty() {
        let tl = item.title.to_lowercase();
        let hits = toks.iter().filter(|t| tl.contains(t.as_str())).count();
        s += ((hits as f64 / toks.len() as f64) * 18.0).round() as i32;
    }
    s.clamp(0, 100) as u32
}

fn map_res(
    id: &str,
    label: &str,
    res: Result<(Vec<MediaItem>, bool), String>,
) -> (Vec<MediaItem>, ProviderStatus) {
    match res {
        Ok((_items, true)) => (
            vec![],
            ProviderStatus {
                id: id.into(),
                label: label.into(),
                state: ProviderState::Throttled,
                count: 0,
                message: Some("temporarily rate-limited".into()),
            },
        ),
        Ok((items, false)) => {
            let count = items.len();
            (
                items,
                ProviderStatus {
                    id: id.into(),
                    label: label.into(),
                    state: if count > 0 {
                        ProviderState::Ok
                    } else {
                        ProviderState::Empty
                    },
                    count,
                    message: None,
                },
            )
        }
        Err(e) => (
            vec![],
            ProviderStatus {
                id: id.into(),
                label: label.into(),
                state: ProviderState::Error,
                count: 0,
                message: Some(e),
            },
        ),
    }
}

pub async fn search_all(
    client: &Client,
    query: &str,
    mode: SearchMode,
    enabled_providers: &[String],
    page: u32,
) -> SearchResponse {
    let q = query.trim();
    if q.is_empty() || enabled_providers.is_empty() {
        return SearchResponse {
            results: vec![],
            statuses: vec![],
        };
    }

    let enabled: HashSet<String> = enabled_providers.iter().map(|s| s.to_lowercase()).collect();
    let mut results = Vec::new();
    let mut statuses = Vec::new();

    match mode {
        SearchMode::Gifs => {
            let (tenor, giphy, bing) = tokio::join!(
                async {
                    if enabled.contains("tenor") && page == 0 {
                        Some(tenor::search(client, q).await)
                    } else {
                        None
                    }
                },
                async {
                    if enabled.contains("giphy") && page == 0 {
                        Some(giphy::search(client, q).await)
                    } else {
                        None
                    }
                },
                async {
                    if enabled.contains("bing") {
                        Some(bing::search(client, q, true, page).await)
                    } else {
                        None
                    }
                },
            );
            for (id, label, opt) in [
                ("tenor", "Tenor", tenor),
                ("giphy", "Giphy", giphy),
                ("bing", "Bing", bing),
            ] {
                if let Some(res) = opt {
                    let (items, st) = map_res(id, label, res);
                    results.extend(items);
                    statuses.push(st);
                }
            }
        }
        SearchMode::Images => {
            let (bing, openverse, wikimedia) = tokio::join!(
                async {
                    if enabled.contains("bing") {
                        Some(bing::search(client, q, false, page).await)
                    } else {
                        None
                    }
                },
                async {
                    if enabled.contains("openverse") {
                        Some(openverse::search(client, q, page).await)
                    } else {
                        None
                    }
                },
                async {
                    if enabled.contains("wikimedia") {
                        Some(wikimedia::search(client, q, page).await)
                    } else {
                        None
                    }
                },
            );

            if let Some(res) = bing {
                let (items, st) = map_res("bing", "Bing", res);
                results.extend(items);
                statuses.push(st);
            }
            if let Some(res) = openverse {
                let (items, st) = map_res("openverse", "Openverse", res);
                results.extend(items);
                statuses.push(st);
            }
            if let Some(res) = wikimedia {
                match res {
                    Ok((_items, true, msg)) => statuses.push(ProviderStatus {
                        id: "wikimedia".into(),
                        label: "Wikimedia".into(),
                        state: ProviderState::Throttled,
                        count: 0,
                        message: msg.or_else(|| Some("rate-limited".into())),
                    }),
                    Ok((items, false, _)) => {
                        let count = items.len();
                        results.extend(items);
                        statuses.push(ProviderStatus {
                            id: "wikimedia".into(),
                            label: "Wikimedia".into(),
                            state: if count > 0 {
                                ProviderState::Ok
                            } else {
                                ProviderState::Empty
                            },
                            count,
                            message: None,
                        });
                    }
                    Err(e) => statuses.push(ProviderStatus {
                        id: "wikimedia".into(),
                        label: "Wikimedia".into(),
                        state: ProviderState::Error,
                        count: 0,
                        message: Some(e),
                    }),
                }
            }
        }
        SearchMode::Video | SearchMode::Sfx | SearchMode::Music => {}
    }

    // Deduplicate by normalized URL (without query params) and compute quality score
    let mut seen = HashSet::new();
    let mut deduped = Vec::with_capacity(results.len());
    for mut item in results {
        let key = item
            .full_url
            .split('?')
            .next()
            .unwrap_or(&item.full_url)
            .to_lowercase();
        if !seen.insert(key) {
            continue;
        }
        item.quality_score = score_item(&item, q);
        deduped.push(item);
    }

    SearchResponse {
        results: deduped,
        statuses,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn infers_formats_and_slugs() {
        assert_eq!(
            infer_format("/assets/sample.webp?x=1", "image/jpeg"),
            ("webp".into(), "image/webp".into())
        );
        assert_eq!(slugify_query("Lo-Fi Beats 2026!"), "lo-fi-beats-2026");
        assert_eq!(decode_html_entities("&quot;a &amp; b&quot;"), "\"a & b\"");
    }
}
