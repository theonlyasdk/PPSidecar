use super::guard::{APP_USER_AGENT, GuardError, RequestGuard};
use super::{CacheState, MediaItem, infer_alpha_hint, infer_format, make_id};
use reqwest::Client;
use serde::Deserialize;
use std::collections::HashMap;
use std::time::Duration;

#[derive(Deserialize)]
struct WikiResp {
    error: Option<WikiError>,
    query: Option<WikiQuery>,
}

#[derive(Deserialize)]
struct WikiError {
    code: Option<String>,
    info: Option<String>,
}

#[derive(Deserialize)]
struct WikiQuery {
    pages: Option<HashMap<String, WikiPage>>,
}

#[derive(Deserialize)]
struct WikiPage {
    title: Option<String>,
    imageinfo: Option<Vec<WikiInfo>>,
}

#[derive(Deserialize)]
struct WikiInfo {
    url: Option<String>,
    thumburl: Option<String>,
    descriptionurl: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    mime: Option<String>,
}

pub async fn search(
    client: &Client,
    guard: &RequestGuard,
    query: &str,
    page: u32,
) -> Result<(Vec<MediaItem>, bool, Option<String>), GuardError> {
    let offset = page.saturating_mul(40);
    let url = format!(
        "https://commons.wikimedia.org/w/api.php?action=query&format=json&origin=*&generator=search&gsrnamespace=6&gsrlimit=40&gsroffset={offset}&gsrsearch={}&prop=imageinfo&iiprop=url|size|mime&iiurlwidth=480",
        urlencoding::encode(query)
    );
    let fetched = guard
        .get_text(
            client,
            "wikimedia",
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

    let data: WikiResp =
        serde_json::from_str(&fetched.body).map_err(|e| GuardError::Network(e.to_string()))?;
    if let Some(err) = data.error {
        let msg = err.info.or(err.code).unwrap_or_else(|| "API rate limit".into());
        guard.record_throttle("wikimedia", None, false, &msg);
        return Ok((vec![], true, Some(msg)));
    }

    let mut results = Vec::new();
    if let Some(pages) = data.query.and_then(|q| q.pages) {
        for page in pages.into_values() {
            let Some(info) = page.imageinfo.and_then(|v| v.into_iter().next()) else {
                continue;
            };
            let Some(full_url) = info.url else { continue };
            let mime_raw = info.mime.unwrap_or_default();
            if !mime_raw.starts_with("image/") {
                continue;
            }
            let lower_mime = mime_raw.to_lowercase();
            if lower_mime.contains("tiff")
                || lower_mime.contains("bmp")
                || lower_mime.contains("djvu")
            {
                continue;
            }
            let thumb_url = info.thumburl.unwrap_or_else(|| full_url.clone());
            let raw_title = page.title.unwrap_or_else(|| "Wikimedia Image".into());
            let title = raw_title
                .strip_prefix("File:")
                .unwrap_or(&raw_title)
                .rsplit_once('.')
                .map(|(stem, _)| stem.to_string())
                .unwrap_or(raw_title);
            let (ext, mime) = infer_format(&full_url, &mime_raw);
            let alpha = infer_alpha_hint(&title, &full_url, &mime);

            results.push(MediaItem {
                id: make_id("wikimedia", &full_url),
                title,
                source: "wikimedia".into(),
                source_label: "Wikimedia".into(),
                source_page_url: info.descriptionurl.unwrap_or_else(|| full_url.clone()),
                thumb_url,
                full_url,
                width: info.width.unwrap_or(0),
                height: info.height.unwrap_or(0),
                extension: ext,
                has_alpha_hint: alpha,
                license_hint: Some("Commons".into()),
                quality_score: 0,
                cache_state: CacheState::Idle,
                cached_path: None,
                cache_error: None,
            });
        }
    }

    Ok((results, false, None))
}
