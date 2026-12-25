use super::guard::{APP_USER_AGENT, GuardError, RequestGuard};
use super::{CacheState, MediaItem, make_id};
use reqwest::Client;
use serde::Deserialize;
use std::collections::HashSet;
use std::time::Duration;

#[derive(Deserialize)]
struct ArticResp {
    data: Option<Vec<ArticItem>>,
}

#[derive(Deserialize)]
struct ArticItem {
    id: Option<u64>,
    title: Option<String>,
    image_id: Option<String>,
}

pub async fn search(
    client: &Client,
    guard: &RequestGuard,
    query: &str,
    page: u32,
) -> Result<(Vec<MediaItem>, bool), GuardError> {
    // Art Institute caps search results at 1000 total; keep pages safely inside that window.
    if page >= 40 {
        return Ok((vec![], false));
    }
    let api_page = page.saturating_add(1);
    let url = format!(
        "https://api.artic.edu/api/v1/artworks/search?q={}&query[term][is_public_domain]=true&fields=id,title,image_id&limit=25&page={api_page}",
        urlencoding::encode(query)
    );
    let fetched = guard
        .get_text(
            client,
            "artic",
            &url,
            APP_USER_AGENT,
            "application/json",
            &[],
            Duration::from_millis(500),
            2 * 1024 * 1024,
        )
        .await?;
    if !(200..300).contains(&fetched.status) {
        return Err(GuardError::Network(format!("HTTP {}", fetched.status)));
    }
    Ok((parse_results(&fetched.body), false))
}

fn parse_results(body: &str) -> Vec<MediaItem> {
    let Ok(resp) = serde_json::from_str::<ArticResp>(body) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in resp.data.unwrap_or_default() {
        let Some(img_id) = item
            .image_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let full_url = format!("https://www.artic.edu/iiif/2/{img_id}/full/843,/0/default.jpg");
        let thumb_url = format!("https://www.artic.edu/iiif/2/{img_id}/full/400,/0/default.jpg");
        if !seen.insert(full_url.clone()) {
            continue;
        }
        let page_url = item
            .id
            .map(|id| format!("https://www.artic.edu/artworks/{id}"))
            .unwrap_or_else(|| full_url.clone());
        let title = item
            .title
            .unwrap_or_else(|| "Artwork".into())
            .trim()
            .to_string();
        out.push(MediaItem {
            id: make_id("artic", &full_url),
            title,
            source: "artic".into(),
            source_label: "Art Institute".into(),
            source_page_url: page_url,
            thumb_url,
            full_url,
            width: 0,
            height: 0,
            extension: "jpg".into(),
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
    fn parses_artic_iiif_urls() {
        let json = r#"{"data":[{"id":123,"title":"Water Lilies","image_id":"2d484387-2509-5e8e-2c43-22f9981972eb"}]}"#;
        let items = parse_results(json);
        assert_eq!(items.len(), 1);
        assert!(items[0].full_url.contains("/843,/0/default.jpg"));
    }
}
