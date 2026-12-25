use super::guard::{GuardError, RequestGuard};
use super::{BROWSER_UA, CacheState, MediaItem, infer_alpha_hint, infer_format, make_id};
use regex::Regex;
use reqwest::Client;
use serde::Deserialize;
use std::collections::HashSet;
use std::sync::OnceLock;
use std::time::Duration;

#[derive(Deserialize)]
struct DdgResp {
    results: Option<Vec<DdgItem>>,
}

#[derive(Deserialize)]
struct DdgItem {
    title: Option<String>,
    image: Option<String>,
    thumbnail: Option<String>,
    url: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
}

pub async fn search(
    client: &Client,
    guard: &RequestGuard,
    query: &str,
    gifs_only: bool,
    transparent_only: bool,
    page: u32,
) -> Result<(Vec<MediaItem>, bool), GuardError> {
    let effective_query = if transparent_only && !gifs_only && !query.to_lowercase().contains("png") {
        format!("{query} png")
    } else {
        query.to_string()
    };

    let vqd = match guard.get_cached_vqd(&effective_query) {
        Some(v) => v,
        None => {
            let init_url = format!(
                "https://duckduckgo.com/?q={}&iax=images&ia=images",
                urlencoding::encode(&effective_query)
            );
            let fetched = guard
                .get_text(
                    client,
                    "duckduckgo",
                    &init_url,
                    BROWSER_UA,
                    "text/html,application/xhtml+xml",
                    &[],
                    Duration::from_millis(1200),
                    2 * 1024 * 1024,
                )
                .await?;
            if !(200..300).contains(&fetched.status) {
                return Err(GuardError::Network(format!("HTTP {}", fetched.status)));
            }
            let Some(tok) = extract_vqd(&fetched.body) else {
                guard.record_throttle(
                    "duckduckgo",
                    None,
                    true,
                    "Verification token unavailable — paused",
                );
                return Ok((vec![], true));
            };
            guard.put_cached_vqd(&effective_query, tok.clone());
            tok
        }
    };

    let filter = if gifs_only {
        ",type:gif"
    } else if transparent_only {
        ",type:transparent"
    } else {
        ""
    };
    let s_offset = page.saturating_mul(50);
    let url = format!(
        "https://duckduckgo.com/i.js?l=us-en&o=json&q={}&vqd={}&f={}&p=1&s={s_offset}",
        urlencoding::encode(&effective_query),
        urlencoding::encode(&vqd),
        urlencoding::encode(filter),
    );
    let fetched = guard
        .get_text(
            client,
            "duckduckgo",
            &url,
            BROWSER_UA,
            "application/json, text/javascript, */*; q=0.01",
            &[
                ("Referer", "https://duckduckgo.com/"),
                ("X-Requested-With", "XMLHttpRequest"),
            ],
            Duration::from_millis(1200),
            3 * 1024 * 1024,
        )
        .await?;
    if !(200..300).contains(&fetched.status) {
        return Err(GuardError::Network(format!("HTTP {}", fetched.status)));
    }
    Ok((parse_results(&fetched.body, gifs_only), false))
}

fn extract_vqd(html: &str) -> Option<String> {
    static RE1: OnceLock<Regex> = OnceLock::new();
    static RE2: OnceLock<Regex> = OnceLock::new();
    let re1 = RE1.get_or_init(|| Regex::new(r#"vqd=(?:'|")([0-9-]+)(?:'|")"#).unwrap());
    if let Some(c) = re1.captures(html) {
        return c.get(1).map(|m| m.as_str().to_string());
    }
    let re2 = RE2.get_or_init(|| Regex::new(r#"vqd=([0-9-]{6,})&"#).unwrap());
    re2.captures(html)
        .and_then(|c| c.get(1).map(|m| m.as_str().to_string()))
}

fn parse_results(body: &str, gifs_only: bool) -> Vec<MediaItem> {
    let Ok(data) = serde_json::from_str::<DdgResp>(body) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in data.results.unwrap_or_default() {
        let Some(full_url) = item
            .image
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
        let thumb_url = item
            .thumbnail
            .map(|s| s.trim().to_string())
            .filter(|s| s.starts_with("http"))
            .unwrap_or_else(|| full_url.clone());
        let title = item
            .title
            .unwrap_or_else(|| "Image".into())
            .trim()
            .to_string();
        let (ext, mime) = if gifs_only {
            ("gif".into(), "image/gif".into())
        } else {
            infer_format(&full_url, "image/jpeg")
        };
        let alpha = infer_alpha_hint(&title, &full_url, &mime);
        out.push(MediaItem {
            id: make_id("duckduckgo", &full_url),
            title,
            source: "duckduckgo".into(),
            source_label: "DuckDuckGo".into(),
            source_page_url: item.url.unwrap_or_else(|| full_url.clone()),
            thumb_url,
            full_url,
            width: item.width.unwrap_or(0),
            height: item.height.unwrap_or(0),
            extension: ext,
            has_alpha_hint: alpha,
            license_hint: None,
            quality_score: 0,
            cache_state: CacheState::Idle,
            cached_path: None,
            cache_error: None,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_vqd_and_parses_results() {
        assert_eq!(
            extract_vqd(r#"<script>vqd="4-1234567890123456789"</script>"#),
            Some("4-1234567890123456789".into())
        );
        let sample = r#"{"results":[{"title":"Neon Street","image":"https://example.com/a.png","thumbnail":"https://example.com/at.png","url":"https://example.com","width":1920,"height":1080}]}"#;
        let items = parse_results(sample, false);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].width, 1920);
        assert_eq!(items[0].extension, "png");
    }
}
