use super::guard::{APP_USER_AGENT, GuardError, RequestGuard};
use super::{CacheState, MediaItem, make_id};
use reqwest::Client;
use serde::Deserialize;
use std::collections::HashSet;
use std::time::Duration;

#[derive(Deserialize)]
struct VamResp {
    records: Option<Vec<VamRecord>>,
}

#[derive(Deserialize)]
struct VamRecord {
    #[serde(rename = "systemNumber")]
    system_number: Option<String>,
    #[serde(rename = "_primaryTitle")]
    primary_title: Option<String>,
    #[serde(rename = "_primaryImageId")]
    primary_image_id: Option<String>,
    #[serde(rename = "_images")]
    images: Option<VamImages>,
}

#[derive(Deserialize)]
struct VamImages {
    #[serde(rename = "_iiif_image_base_url")]
    iiif_base: Option<String>,
    #[serde(rename = "_primary_thumbnail")]
    primary_thumbnail: Option<String>,
}

pub async fn search(
    client: &Client,
    guard: &RequestGuard,
    query: &str,
    page: u32,
) -> Result<(Vec<MediaItem>, bool), GuardError> {
    let api_page = page.saturating_add(1);
    let url = format!(
        "https://api.vam.ac.uk/v2/objects/search?q={}&images_exist=1&page_size=25&page={api_page}",
        urlencoding::encode(query)
    );
    let fetched = guard
        .get_text(
            client,
            "vam",
            &url,
            APP_USER_AGENT,
            "application/json",
            &[],
            Duration::from_millis(550),
            2 * 1024 * 1024,
        )
        .await?;
    if !(200..300).contains(&fetched.status) {
        return Err(GuardError::Network(format!("HTTP {}", fetched.status)));
    }
    Ok((parse_results(&fetched.body), false))
}

fn parse_results(body: &str) -> Vec<MediaItem> {
    let Ok(resp) = serde_json::from_str::<VamResp>(body) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for rec in resp.records.unwrap_or_default() {
        let base = rec
            .images
            .as_ref()
            .and_then(|i| i.iiif_base.clone())
            .filter(|s| s.starts_with("http"));
        let thumb_opt = rec
            .images
            .as_ref()
            .and_then(|i| i.primary_thumbnail.clone())
            .filter(|s| s.starts_with("http"));
        let (thumb_url, full_url) = if let Some(b) = base {
            let trimmed = b.trim_end_matches('/');
            (
                format!("{trimmed}/full/!400,400/0/default.jpg"),
                format!("{trimmed}/full/!1000,1000/0/default.jpg"),
            )
        } else if let Some(img_id) = rec.primary_image_id.as_deref().filter(|s| s.len() >= 6) {
            (
                format!("https://framemark.vam.ac.uk/collections/{img_id}/full/!400,400/0/default.jpg"),
                format!("https://framemark.vam.ac.uk/collections/{img_id}/full/!1000,1000/0/default.jpg"),
            )
        } else if let Some(t) = thumb_opt {
            (t.clone(), t)
        } else {
            continue;
        };
        if !seen.insert(full_url.clone()) {
            continue;
        }
        let sys_num = rec.system_number.unwrap_or_default();
        let page_url = if sys_num.is_empty() {
            full_url.clone()
        } else {
            format!("https://collections.vam.ac.uk/item/{sys_num}/")
        };
        let title = rec
            .primary_title
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "V&A Object".into())
            .trim()
            .to_string();
        out.push(MediaItem {
            id: make_id("vam", &full_url),
            title,
            source: "vam".into(),
            source_label: "V&A Museum".into(),
            source_page_url: page_url,
            thumb_url,
            full_url,
            width: 0,
            height: 0,
            extension: "jpg".into(),
            has_alpha_hint: false,
            license_hint: Some("V&A".into()),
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
    fn parses_vam_records() {
        let json = r#"{"records":[{"systemNumber":"O123","_primaryTitle":"Art Poster","_images":{"_iiif_image_base_url":"https://framemark.vam.ac.uk/collections/2018AB1234/"}}]}"#;
        let items = parse_results(json);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Art Poster");
        assert!(items[0].full_url.contains("!1000,1000"));
    }
}
