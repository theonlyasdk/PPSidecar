use super::{
    CacheState, MediaItem, infer_alpha_hint, infer_format, is_challenge, make_id,
};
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
    query: &str,
) -> Result<(Vec<MediaItem>, bool, Option<String>), String> {
    let url = format!(
        "https://commons.wikimedia.org/w/api.php?action=query&format=json&origin=*&generator=search&gsrnamespace=6&gsrlimit=20&gsrsearch={}&prop=imageinfo&iiprop=url|size|mime&iiurlwidth=480",
        urlencoding::encode(query)
    );
    let resp = client
        .get(&url)
        .header(
            "User-Agent",
            "PPSidecar/0.3.0 (https://github.com/theonlyasdk/PPSidecar)",
        )
        .header("Accept", "application/json")
        .timeout(Duration::from_secs(9))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    let body = resp.text().await.map_err(|e| e.to_string())?;
    if is_challenge(status, &body) {
        return Ok((vec![], true, Some("rate-limited".into())));
    }
    if !(200..300).contains(&status) {
        return Err(format!("HTTP {status}"));
    }

    let data: WikiResp = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    if let Some(err) = data.error {
        return Ok((vec![], true, err.info.or(err.code)));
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
