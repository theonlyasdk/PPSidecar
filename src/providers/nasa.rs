use super::guard::{APP_USER_AGENT, GuardError, RequestGuard};
use super::{CacheState, MediaItem, infer_format, make_id};
use reqwest::Client;
use serde::Deserialize;
use std::collections::HashSet;
use std::time::Duration;

#[derive(Deserialize)]
struct NasaResp {
    collection: Option<NasaCollection>,
}

#[derive(Deserialize)]
struct NasaCollection {
    items: Option<Vec<NasaItem>>,
}

#[derive(Deserialize)]
struct NasaItem {
    data: Option<Vec<NasaData>>,
    links: Option<Vec<NasaLink>>,
}

#[derive(Deserialize)]
struct NasaData {
    title: Option<String>,
    nasa_id: Option<String>,
}

#[derive(Deserialize)]
struct NasaLink {
    href: Option<String>,
    rel: Option<String>,
}

pub async fn search(
    client: &Client,
    guard: &RequestGuard,
    query: &str,
    page: u32,
) -> Result<(Vec<MediaItem>, bool), GuardError> {
    let api_page = page.saturating_add(1);
    let url = format!(
        "https://images-api.nasa.gov/search?q={}&media_type=image&page={api_page}&page_size=25",
        urlencoding::encode(query)
    );
    let fetched = guard
        .get_text(
            client,
            "nasa",
            &url,
            APP_USER_AGENT,
            "application/json",
            &[],
            Duration::from_millis(450),
            3 * 1024 * 1024,
        )
        .await?;
    if !(200..300).contains(&fetched.status) {
        return Err(GuardError::Network(format!("HTTP {}", fetched.status)));
    }
    Ok((parse_results(&fetched.body), false))
}

fn parse_results(body: &str) -> Vec<MediaItem> {
    let Ok(resp) = serde_json::from_str::<NasaResp>(body) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in resp.collection.and_then(|c| c.items).unwrap_or_default() {
        let Some(thumb_url) = item
            .links
            .unwrap_or_default()
            .into_iter()
            .find(|l| l.rel.as_deref() == Some("preview") || l.href.is_some())
            .and_then(|l| l.href)
            .map(|s| s.trim().to_string())
            .filter(|s| s.starts_with("http"))
        else {
            continue;
        };
        let full_url = thumb_url
            .replace("~thumb.", "~medium.")
            .replace("~small.", "~large.");
        if !seen.insert(full_url.clone()) {
            continue;
        }
        let d = item.data.and_then(|v| v.into_iter().next());
        let title = d
            .as_ref()
            .and_then(|x| x.title.clone())
            .unwrap_or_else(|| "NASA Image".into())
            .trim()
            .to_string();
        let nasa_id = d
            .and_then(|x| x.nasa_id)
            .unwrap_or_default();
        let page_url = if nasa_id.is_empty() {
            full_url.clone()
        } else {
            format!("https://images.nasa.gov/details/{}", urlencoding::encode(&nasa_id))
        };
        let (ext, _) = infer_format(&thumb_url, "image/jpeg");
        out.push(MediaItem {
            id: make_id("nasa", &full_url),
            title,
            source: "nasa".into(),
            source_label: "NASA".into(),
            source_page_url: page_url,
            thumb_url,
            full_url,
            width: 0,
            height: 0,
            extension: ext,
            has_alpha_hint: false,
            license_hint: Some("Public Domain".into()),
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
    fn parses_nasa_collection_items() {
        let json = r#"{"collection":{"items":[{"data":[{"title":"Orion Nebula","nasa_id":"PIA01234"}],"links":[{"href":"https://images-assets.nasa.gov/image/PIA01234/PIA01234~thumb.jpg","rel":"preview"}]}]}}"#;
        let items = parse_results(json);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Orion Nebula");
        assert!(items[0].full_url.contains("~medium."));
    }
}
