use super::guard::{APP_USER_AGENT, GuardError, RequestGuard};
use super::{CacheState, MediaItem, make_id};
use reqwest::Client;
use serde::Deserialize;
use std::collections::HashSet;
use std::time::Duration;

#[derive(Deserialize)]
struct UnsplashResp {
    results: Option<Vec<UnsplashItem>>,
}

#[derive(Deserialize)]
struct UnsplashItem {
    width: Option<u32>,
    height: Option<u32>,
    alt_description: Option<String>,
    description: Option<String>,
    urls: Option<UnsplashUrls>,
    links: Option<UnsplashLinks>,
}

#[derive(Deserialize)]
struct UnsplashUrls {
    regular: Option<String>,
    small: Option<String>,
}

#[derive(Deserialize)]
struct UnsplashLinks {
    html: Option<String>,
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
        "https://api.unsplash.com/search/photos?query={}&per_page=30&page={api_page}",
        urlencoding::encode(query)
    );
    let auth = format!("Client-ID {key}");
    let fetched = guard
        .get_text(
            client,
            "unsplash",
            &url,
            APP_USER_AGENT,
            "application/json",
            &[("Authorization", auth.as_str())],
            Duration::from_millis(800),
            2 * 1024 * 1024,
        )
        .await?;
    if !(200..300).contains(&fetched.status) {
        return Err(GuardError::Network(format!("HTTP {}", fetched.status)));
    }
    Ok((parse_results(&fetched.body), false))
}

fn parse_results(body: &str) -> Vec<MediaItem> {
    let Ok(resp) = serde_json::from_str::<UnsplashResp>(body) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in resp.results.unwrap_or_default() {
        let Some(urls) = item.urls else { continue };
        let Some(full_url) = urls.regular.filter(|s| s.starts_with("http")) else {
            continue;
        };
        if !seen.insert(full_url.clone()) {
            continue;
        }
        let thumb_url = urls
            .small
            .filter(|s| s.starts_with("http"))
            .unwrap_or_else(|| full_url.clone());
        let title = item
            .alt_description
            .or(item.description)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Unsplash Photo".into());
        out.push(MediaItem {
            id: make_id("unsplash", &full_url),
            title,
            source: "unsplash".into(),
            source_label: "Unsplash".into(),
            source_page_url: item
                .links
                .and_then(|l| l.html)
                .unwrap_or_else(|| full_url.clone()),
            thumb_url,
            full_url,
            width: item.width.unwrap_or(0),
            height: item.height.unwrap_or(0),
            extension: "jpg".into(),
            has_alpha_hint: false,
            license_hint: Some("Unsplash".into()),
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
    fn parses_unsplash_results() {
        let json = r#"{"results":[{"width":3000,"height":2000,"alt_description":"Foggy pine forest","urls":{"regular":"https://images.unsplash.com/photo-1?w=1080","small":"https://images.unsplash.com/photo-1?w=400"},"links":{"html":"https://unsplash.com/photos/1"}}]}"#;
        let items = parse_results(json);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].width, 3000);
    }
}
