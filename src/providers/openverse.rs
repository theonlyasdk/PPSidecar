use super::guard::{APP_USER_AGENT, GuardError, RequestGuard};
use super::{CacheState, MediaItem, infer_alpha_hint, infer_format, make_id};
use reqwest::Client;
use serde::Deserialize;
use std::collections::HashSet;
use std::time::Duration;

#[derive(Deserialize)]
struct OpenverseResp {
    results: Option<Vec<OpenverseItem>>,
}

#[derive(Deserialize)]
struct OpenverseItem {
    title: Option<String>,
    url: Option<String>,
    thumbnail: Option<String>,
    foreign_landing_url: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    license: Option<String>,
    filetype: Option<String>,
}

pub async fn search(
    client: &Client,
    guard: &RequestGuard,
    query: &str,
    page: u32,
) -> Result<(Vec<MediaItem>, bool), GuardError> {
    if !guard.check_daily_budget("openverse", 180) {
        let secs = guard.record_throttle(
            "openverse",
            Some(3600),
            false,
            "Anonymous daily budget reached — paused to protect quota",
        );
        return Err(GuardError::Throttled {
            retry_after_secs: secs,
            reason: "Anonymous daily budget reached".into(),
        });
    }
    let api_page = page.saturating_add(1);
    let url = format!(
        "https://api.openverse.org/v1/images/?q={}&page={api_page}&page_size=20&mature=false",
        urlencoding::encode(query)
    );
    let fetched = guard
        .get_text(
            client,
            "openverse",
            &url,
            APP_USER_AGENT,
            "application/json",
            &[],
            Duration::from_millis(3500),
            2 * 1024 * 1024,
        )
        .await?;
    if !(200..300).contains(&fetched.status) {
        return Err(GuardError::Network(format!("HTTP {}", fetched.status)));
    }

    let data: OpenverseResp =
        serde_json::from_str(&fetched.body).map_err(|e| GuardError::Network(e.to_string()))?;
    let mut seen = HashSet::new();
    let mut results = Vec::new();
    for item in data.results.unwrap_or_default() {
        let Some(full_url) = item
            .url
            .map(|s| s.trim().to_string())
            .filter(|s| s.starts_with("http"))
        else {
            continue;
        };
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
            .unwrap_or_else(|| "Openverse Image".into())
            .trim()
            .to_string();
        let fallback_mime = item
            .filetype
            .map(|f| format!("image/{f}"))
            .unwrap_or_else(|| "image/jpeg".into());
        let (ext, mime) = infer_format(&full_url, &fallback_mime);
        let alpha = infer_alpha_hint(&title, &full_url, &mime);
        let license = item.license.map(|l| format!("CC-{}", l.to_uppercase()));

        results.push(MediaItem {
            id: make_id("openverse", &full_url),
            title,
            source: "openverse".into(),
            source_label: "Openverse".into(),
            source_page_url: item.foreign_landing_url.unwrap_or_else(|| full_url.clone()),
            thumb_url,
            full_url,
            width: item.width.unwrap_or(0),
            height: item.height.unwrap_or(0),
            extension: ext,
            has_alpha_hint: alpha,
            license_hint: license,
            quality_score: 0,
            cache_state: CacheState::Idle,
            cached_path: None,
            cache_error: None,
        });
    }

    Ok((results, false))
}
