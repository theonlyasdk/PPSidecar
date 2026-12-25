use super::guard::{APP_USER_AGENT, GuardError, RequestGuard};
use super::{CacheState, MediaItem, infer_alpha_hint, infer_format, make_id};
use reqwest::Client;
use serde::Deserialize;
use std::collections::HashSet;
use std::time::Duration;

#[derive(Deserialize)]
struct FlickrFeed {
    items: Option<Vec<FlickrItem>>,
}

#[derive(Deserialize)]
struct FlickrItem {
    title: Option<String>,
    link: Option<String>,
    media: Option<FlickrMedia>,
}

#[derive(Deserialize)]
struct FlickrMedia {
    m: Option<String>,
}

pub async fn search(
    client: &Client,
    guard: &RequestGuard,
    query: &str,
) -> Result<(Vec<MediaItem>, bool), GuardError> {
    let tags: Vec<&str> = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| t.len() >= 2)
        .take(5)
        .collect();
    if tags.is_empty() {
        return Ok((vec![], false));
    }
    let tag_param = tags.join(",");
    let url = format!(
        "https://www.flickr.com/services/feeds/photos_public.gne?format=json&nojsoncallback=1&tagmode=all&tags={}",
        urlencoding::encode(&tag_param)
    );
    let fetched = guard
        .get_text(
            client,
            "flickr",
            &url,
            APP_USER_AGENT,
            "application/json",
            &[],
            Duration::from_millis(600),
            2 * 1024 * 1024,
        )
        .await?;
    if !(200..300).contains(&fetched.status) {
        return Err(GuardError::Network(format!("HTTP {}", fetched.status)));
    }
    Ok((parse_feed(&fetched.body), false))
}

fn parse_feed(body: &str) -> Vec<MediaItem> {
    let Ok(feed) = serde_json::from_str::<FlickrFeed>(body) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in feed.items.unwrap_or_default() {
        let Some(thumb_url) = item
            .media
            .and_then(|m| m.m)
            .map(|s| s.trim().to_string())
            .filter(|s| s.starts_with("http"))
        else {
            continue;
        };
        // Upgrade `_m.` (240px) thumbnail to `_b.` (1024px) full URL when possible.
        let full_url = thumb_url.replace("_m.jpg", "_b.jpg").replace("_m.png", "_b.png");
        if !seen.insert(full_url.clone()) {
            continue;
        }
        let title = item
            .title
            .unwrap_or_else(|| "Flickr Photo".into())
            .trim()
            .to_string();
        let (ext, mime) = infer_format(&full_url, "image/jpeg");
        let alpha = infer_alpha_hint(&title, &full_url, &mime);
        out.push(MediaItem {
            id: make_id("flickr", &full_url),
            title,
            source: "flickr".into(),
            source_label: "Flickr".into(),
            source_page_url: item.link.unwrap_or_else(|| full_url.clone()),
            thumb_url,
            full_url,
            width: 0,
            height: 0,
            extension: ext,
            has_alpha_hint: alpha,
            license_hint: Some("Flickr Public".into()),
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
    fn parses_flickr_public_feed() {
        let json = r#"{"items":[{"title":"Sunset Bridge","link":"https://flickr.com/p/1","media":{"m":"https://live.staticflickr.com/1/abc_m.jpg"}}]}"#;
        let items = parse_feed(json);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].full_url, "https://live.staticflickr.com/1/abc_b.jpg");
    }
}
