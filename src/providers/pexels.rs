use super::guard::{APP_USER_AGENT, GuardError, RequestGuard};
use super::{CacheState, MediaItem, make_id};
use reqwest::Client;
use serde::Deserialize;
use std::collections::HashSet;
use std::time::Duration;

#[derive(Deserialize)]
struct PexelsResp {
    photos: Option<Vec<PexelsPhoto>>,
}

#[derive(Deserialize)]
struct PexelsPhoto {
    url: Option<String>,
    alt: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    src: Option<PexelsSrc>,
}

#[derive(Deserialize)]
struct PexelsSrc {
    large2x: Option<String>,
    large: Option<String>,
    medium: Option<String>,
}

pub async fn search(
    client: &Client,
    guard: &RequestGuard,
    api_key: &str,
    query: &str,
    page: u32,
) -> Result<(Vec<MediaItem>, bool), GuardError> {
    let key = api_key.trim();
    if key.is_empty() {
        return Ok((vec![], false));
    }
    let api_page = page.saturating_add(1);
    let url = format!(
        "https://api.pexels.com/v1/search?query={}&per_page=30&page={api_page}",
        urlencoding::encode(query)
    );
    let fetched = guard
        .get_text(
            client,
            "pexels",
            &url,
            APP_USER_AGENT,
            "application/json",
            &[("Authorization", key)],
            Duration::from_millis(600),
            2 * 1024 * 1024,
        )
        .await?;
    if !(200..300).contains(&fetched.status) {
        return Err(GuardError::Network(format!("HTTP {}", fetched.status)));
    }
    Ok((parse_results(&fetched.body), false))
}

fn parse_results(body: &str) -> Vec<MediaItem> {
    let Ok(resp) = serde_json::from_str::<PexelsResp>(body) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for p in resp.photos.unwrap_or_default() {
        let Some(src) = p.src else { continue };
        let Some(full_url) = src.large2x.or_else(|| src.large.clone()) else {
            continue;
        };
        if !full_url.starts_with("http") || !seen.insert(full_url.clone()) {
            continue;
        }
        let thumb_url = src
            .medium
            .or(src.large)
            .unwrap_or_else(|| full_url.clone());
        let title = p
            .alt
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Pexels Photo".into());
        out.push(MediaItem {
            id: make_id("pexels", &full_url),
            title,
            source: "pexels".into(),
            source_label: "Pexels".into(),
            source_page_url: p.url.unwrap_or_else(|| full_url.clone()),
            thumb_url,
            full_url,
            width: p.width.unwrap_or(0),
            height: p.height.unwrap_or(0),
            extension: "jpg".into(),
            has_alpha_hint: false,
            license_hint: Some("Pexels".into()),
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
    fn parses_pexels_response() {
        let json = r#"{"photos":[{"url":"https://pexels.com/p/1","alt":"City Night","width":4000,"height":2667,"src":{"large2x":"https://images.pexels.com/1_2x.jpg","medium":"https://images.pexels.com/1_m.jpg"}}]}"#;
        let items = parse_results(json);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].width, 4000);
    }
}
