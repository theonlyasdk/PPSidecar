use super::guard::{APP_USER_AGENT, GuardError, RequestGuard};
use super::{CacheState, MediaItem, infer_format, make_id};
use reqwest::Client;
use serde::Deserialize;
use std::collections::HashSet;
use std::time::Duration;

#[derive(Deserialize)]
struct CmaResp {
    data: Option<Vec<CmaItem>>,
}

#[derive(Deserialize)]
struct CmaItem {
    title: Option<String>,
    url: Option<String>,
    images: Option<CmaImages>,
}

#[derive(Deserialize)]
struct CmaImages {
    web: Option<CmaWebImg>,
}

#[derive(Deserialize)]
struct CmaWebImg {
    url: Option<String>,
    width: Option<String>,
    height: Option<String>,
}

pub async fn search(
    client: &Client,
    guard: &RequestGuard,
    query: &str,
    page: u32,
) -> Result<(Vec<MediaItem>, bool), GuardError> {
    let skip = page.saturating_mul(25);
    let url = format!(
        "https://openaccess-api.clevelandart.org/api/artworks/?q={}&has_image=1&cc0=1&limit=25&skip={skip}",
        urlencoding::encode(query)
    );
    let fetched = guard
        .get_text(
            client,
            "cleveland",
            &url,
            APP_USER_AGENT,
            "application/json",
            &[],
            Duration::from_millis(500),
            3 * 1024 * 1024,
        )
        .await?;
    if !(200..300).contains(&fetched.status) {
        return Err(GuardError::Network(format!("HTTP {}", fetched.status)));
    }
    Ok((parse_results(&fetched.body), false))
}

fn parse_results(body: &str) -> Vec<MediaItem> {
    let Ok(resp) = serde_json::from_str::<CmaResp>(body) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in resp.data.unwrap_or_default() {
        let Some(web) = item.images.and_then(|i| i.web) else {
            continue;
        };
        let Some(full_url) = web
            .url
            .map(|s| s.trim().to_string())
            .filter(|s| s.starts_with("http"))
        else {
            continue;
        };
        if !seen.insert(full_url.clone()) {
            continue;
        }
        let width = web.width.and_then(|s| s.parse().ok()).unwrap_or(0);
        let height = web.height.and_then(|s| s.parse().ok()).unwrap_or(0);
        let title = item
            .title
            .unwrap_or_else(|| "Artwork".into())
            .trim()
            .to_string();
        let (ext, _) = infer_format(&full_url, "image/jpeg");
        out.push(MediaItem {
            id: make_id("cleveland", &full_url),
            title,
            source: "cleveland".into(),
            source_label: "Cleveland Art".into(),
            source_page_url: item.url.unwrap_or_else(|| full_url.clone()),
            thumb_url: full_url.clone(),
            full_url,
            width,
            height,
            extension: ext,
            has_alpha_hint: false,
            license_hint: Some("CC0".into()),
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
    fn parses_cleveland_artworks() {
        let json = r#"{"data":[{"title":"Landscape","url":"https://clevelandart.org/art/1","images":{"web":{"url":"https://openaccess-cdn.clevelandart.org/1/1_web.jpg","width":"1000","height":"750"}}}]}"#;
        let items = parse_results(json);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].width, 1000);
        assert_eq!(items[0].height, 750);
    }
}
