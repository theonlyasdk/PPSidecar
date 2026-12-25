use super::guard::{APP_USER_AGENT, GuardError, RequestGuard};
use super::{CacheState, MediaItem, infer_alpha_hint, infer_format, make_id};
use reqwest::Client;
use serde::Deserialize;
use std::collections::HashSet;
use std::time::Duration;

#[derive(Deserialize)]
struct PixabayResp {
    hits: Option<Vec<PixabayHit>>,
}

#[derive(Deserialize)]
struct PixabayHit {
    #[serde(rename = "pageURL")]
    page_url: Option<String>,
    tags: Option<String>,
    #[serde(rename = "webformatURL")]
    webformat_url: Option<String>,
    #[serde(rename = "largeImageURL")]
    large_image_url: Option<String>,
    #[serde(rename = "imageWidth")]
    image_width: Option<u32>,
    #[serde(rename = "imageHeight")]
    image_height: Option<u32>,
}

pub async fn search(
    client: &Client,
    guard: &RequestGuard,
    api_key: &str,
    query: &str,
    transparent_only: bool,
    page: u32,
) -> Result<(Vec<MediaItem>, bool), GuardError> {
    let key = api_key.trim();
    if key.is_empty() {
        return Ok((vec![], false));
    }
    let api_page = page.saturating_add(1);
    let extra = if transparent_only {
        "&image_type=illustration&colors=transparent"
    } else {
        "&image_type=all"
    };
    let url = format!(
        "https://pixabay.com/api/?key={}&q={}&safesearch=true&per_page=30&page={api_page}{extra}",
        urlencoding::encode(key),
        urlencoding::encode(query)
    );
    let fetched = guard
        .get_text(
            client,
            "pixabay",
            &url,
            APP_USER_AGENT,
            "application/json",
            &[],
            Duration::from_millis(650),
            2 * 1024 * 1024,
        )
        .await?;
    if !(200..300).contains(&fetched.status) {
        return Err(GuardError::Network(format!("HTTP {}", fetched.status)));
    }
    Ok((parse_results(&fetched.body, transparent_only), false))
}

fn parse_results(body: &str, transparent_only: bool) -> Vec<MediaItem> {
    let Ok(resp) = serde_json::from_str::<PixabayResp>(body) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for hit in resp.hits.unwrap_or_default() {
        let Some(full_url) = hit
            .large_image_url
            .or_else(|| hit.webformat_url.clone())
            .filter(|s| s.starts_with("http"))
        else {
            continue;
        };
        if !seen.insert(full_url.clone()) {
            continue;
        }
        let thumb_url = hit
            .webformat_url
            .filter(|s| s.starts_with("http"))
            .unwrap_or_else(|| full_url.clone());
        let title = hit
            .tags
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Pixabay Image".into());
        let (ext, mime) = infer_format(&full_url, "image/jpeg");
        let alpha = transparent_only || infer_alpha_hint(&title, &full_url, &mime);
        out.push(MediaItem {
            id: make_id("pixabay", &full_url),
            title,
            source: "pixabay".into(),
            source_label: "Pixabay".into(),
            source_page_url: hit.page_url.unwrap_or_else(|| full_url.clone()),
            thumb_url,
            full_url,
            width: hit.image_width.unwrap_or(0),
            height: hit.image_height.unwrap_or(0),
            extension: ext,
            has_alpha_hint: alpha,
            license_hint: Some("Pixabay".into()),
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
    fn parses_pixabay_hits() {
        let json = r#"{"hits":[{"pageURL":"https://pixabay.com/p/1","tags":"smoke, overlay","webformatURL":"https://pixabay.com/1_640.png","largeImageURL":"https://pixabay.com/1_1280.png","imageWidth":1280,"imageHeight":720}]}"#;
        let items = parse_results(json, true);
        assert_eq!(items.len(), 1);
        assert!(items[0].has_alpha_hint);
    }
}
