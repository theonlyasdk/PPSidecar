use super::guard::{APP_USER_AGENT, GuardError, RequestGuard};
use super::{CacheState, MediaItem, infer_format, make_id};
use reqwest::Client;
use serde::Deserialize;
use std::collections::HashSet;
use std::time::Duration;

#[derive(Deserialize)]
struct InatResp {
    results: Option<Vec<InatObs>>,
}

#[derive(Deserialize)]
struct InatObs {
    uri: Option<String>,
    species_guess: Option<String>,
    taxon: Option<InatTaxon>,
    photos: Option<Vec<InatPhoto>>,
}

#[derive(Deserialize)]
struct InatTaxon {
    preferred_common_name: Option<String>,
    name: Option<String>,
}

#[derive(Deserialize)]
struct InatPhoto {
    url: Option<String>,
    license_code: Option<String>,
}

pub async fn search(
    client: &Client,
    guard: &RequestGuard,
    query: &str,
    page: u32,
) -> Result<(Vec<MediaItem>, bool), GuardError> {
    let api_page = page.saturating_add(1);
    let url = format!(
        "https://api.inaturalist.org/v1/observations?q={}&has_photos=true&per_page=25&page={api_page}&order_by=votes",
        urlencoding::encode(query)
    );
    let fetched = guard
        .get_text(
            client,
            "inaturalist",
            &url,
            APP_USER_AGENT,
            "application/json",
            &[],
            Duration::from_millis(600),
            3 * 1024 * 1024,
        )
        .await?;
    if !(200..300).contains(&fetched.status) {
        return Err(GuardError::Network(format!("HTTP {}", fetched.status)));
    }
    Ok((parse_results(&fetched.body), false))
}

fn parse_results(body: &str) -> Vec<MediaItem> {
    let Ok(resp) = serde_json::from_str::<InatResp>(body) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for obs in resp.results.unwrap_or_default() {
        let Some(photo) = obs.photos.and_then(|p| p.into_iter().next()) else {
            continue;
        };
        let Some(raw_url) = photo
            .url
            .map(|s| s.trim().to_string())
            .filter(|s| s.starts_with("http"))
        else {
            continue;
        };
        let thumb_url = raw_url.replace("square.", "medium.");
        let full_url = raw_url.replace("square.", "large.");
        if !seen.insert(full_url.clone()) {
            continue;
        }
        let title = obs
            .species_guess
            .or_else(|| {
                obs.taxon
                    .and_then(|t| t.preferred_common_name.or(t.name))
            })
            .unwrap_or_else(|| "Nature Photo".into())
            .trim()
            .to_string();
        let (ext, _) = infer_format(&full_url, "image/jpeg");
        out.push(MediaItem {
            id: make_id("inaturalist", &full_url),
            title,
            source: "inaturalist".into(),
            source_label: "iNaturalist".into(),
            source_page_url: obs.uri.unwrap_or_else(|| full_url.clone()),
            thumb_url,
            full_url,
            width: 0,
            height: 0,
            extension: ext,
            has_alpha_hint: false,
            license_hint: photo.license_code.map(|l| l.to_uppercase()),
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
    fn parses_inaturalist_photos() {
        let json = r#"{"results":[{"uri":"https://www.inaturalist.org/observations/1","species_guess":"Monarch Butterfly","photos":[{"url":"https://static.inaturalist.org/photos/1/square.jpeg","license_code":"cc-by"}]}]}"#;
        let items = parse_results(json);
        assert_eq!(items.len(), 1);
        assert!(items[0].full_url.contains("large.jpeg"));
        assert!(items[0].thumb_url.contains("medium.jpeg"));
    }
}
