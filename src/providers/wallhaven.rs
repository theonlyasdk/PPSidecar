use super::guard::{APP_USER_AGENT, GuardError, RequestGuard};
use super::{CacheState, MediaItem, infer_alpha_hint, infer_format, make_id};
use reqwest::Client;
use serde::Deserialize;
use std::collections::HashSet;
use std::time::Duration;

#[derive(Deserialize)]
struct WallhavenResp {
    data: Option<Vec<WallhavenItem>>,
}

#[derive(Deserialize)]
struct WallhavenItem {
    id: Option<String>,
    url: Option<String>,
    path: Option<String>,
    dimension_x: Option<u32>,
    dimension_y: Option<u32>,
    file_type: Option<String>,
    thumbs: Option<WallhavenThumbs>,
}

#[derive(Deserialize)]
struct WallhavenThumbs {
    large: Option<String>,
    small: Option<String>,
}

pub async fn search(
    client: &Client,
    guard: &RequestGuard,
    query: &str,
    page: u32,
) -> Result<(Vec<MediaItem>, bool), GuardError> {
    let api_page = page.saturating_add(1);
    let url = format!(
        "https://wallhaven.cc/api/v1/search?q={}&purity=100&sorting=relevance&page={api_page}",
        urlencoding::encode(query)
    );
    let fetched = guard
        .get_text(
            client,
            "wallhaven",
            &url,
            APP_USER_AGENT,
            "application/json",
            &[],
            Duration::from_millis(1400),
            2 * 1024 * 1024,
        )
        .await?;
    if !(200..300).contains(&fetched.status) {
        return Err(GuardError::Network(format!("HTTP {}", fetched.status)));
    }
    Ok((parse_results(&fetched.body, query), false))
}

fn parse_results(body: &str, query: &str) -> Vec<MediaItem> {
    let Ok(data) = serde_json::from_str::<WallhavenResp>(body) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in data.data.unwrap_or_default() {
        let Some(full_url) = item
            .path
            .map(|s| s.trim().to_string())
            .filter(|s| s.starts_with("http"))
        else {
            continue;
        };
        if !seen.insert(full_url.clone()) {
            continue;
        }
        let thumb_url = item
            .thumbs
            .and_then(|t| t.large.or(t.small))
            .map(|s| s.trim().to_string())
            .filter(|s| s.starts_with("http"))
            .unwrap_or_else(|| full_url.clone());
        let id_str = item.id.unwrap_or_default();
        let title = if id_str.is_empty() {
            format!("{query} wallpaper")
        } else {
            format!("{query} ({id_str})")
        };
        let fallback_mime = item.file_type.unwrap_or_else(|| "image/jpeg".into());
        let (ext, mime) = infer_format(&full_url, &fallback_mime);
        let alpha = infer_alpha_hint(&title, &full_url, &mime);
        out.push(MediaItem {
            id: make_id("wallhaven", &full_url),
            title,
            source: "wallhaven".into(),
            source_label: "Wallhaven".into(),
            source_page_url: item.url.unwrap_or_else(|| full_url.clone()),
            thumb_url,
            full_url,
            width: item.dimension_x.unwrap_or(0),
            height: item.dimension_y.unwrap_or(0),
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
    fn parses_wallhaven_json() {
        let json = r#"{"data":[{"id":"ab12","url":"https://wallhaven.cc/w/ab12","path":"https://w.wallhaven.cc/full/ab/wallhaven-ab12.png","dimension_x":3840,"dimension_y":2160,"file_type":"image/png","thumbs":{"large":"https://th.wallhaven.cc/lg/ab/ab12.jpg"}}]}"#;
        let items = parse_results(json, "cyberpunk");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].width, 3840);
        assert_eq!(items[0].extension, "png");
    }
}
