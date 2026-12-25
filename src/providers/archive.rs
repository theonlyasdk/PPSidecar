use super::guard::{APP_USER_AGENT, GuardError, RequestGuard};
use super::{CacheState, MediaItem, make_id};
use reqwest::Client;
use serde::Deserialize;
use std::collections::HashSet;
use std::time::Duration;

#[derive(Deserialize)]
struct ArchiveResp {
    response: Option<ArchiveBody>,
}

#[derive(Deserialize)]
struct ArchiveBody {
    docs: Option<Vec<ArchiveDoc>>,
}

#[derive(Deserialize)]
struct ArchiveDoc {
    identifier: Option<String>,
    title: Option<String>,
}

pub async fn search(
    client: &Client,
    guard: &RequestGuard,
    query: &str,
    page: u32,
) -> Result<(Vec<MediaItem>, bool), GuardError> {
    let api_page = page.saturating_add(1);
    let q = format!("({query}) AND mediatype:image");
    let url = format!(
        "https://archive.org/advancedsearch.php?q={}&fl[]=identifier&fl[]=title&rows=25&page={api_page}&output=json",
        urlencoding::encode(&q)
    );
    let fetched = guard
        .get_text(
            client,
            "archive",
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
    Ok((parse_results(&fetched.body), false))
}

fn parse_results(body: &str) -> Vec<MediaItem> {
    let Ok(resp) = serde_json::from_str::<ArchiveResp>(body) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for doc in resp.response.and_then(|r| r.docs).unwrap_or_default() {
        let Some(ident) = doc
            .identifier
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let img_url = format!("https://archive.org/services/img/{ident}");
        if !seen.insert(img_url.clone()) {
            continue;
        }
        let title = doc
            .title
            .unwrap_or_else(|| ident.clone())
            .trim()
            .to_string();
        out.push(MediaItem {
            id: make_id("archive", &img_url),
            title,
            source: "archive".into(),
            source_label: "Internet Archive".into(),
            source_page_url: format!("https://archive.org/details/{ident}"),
            thumb_url: img_url.clone(),
            full_url: img_url,
            width: 0,
            height: 0,
            extension: "jpg".into(),
            has_alpha_hint: false,
            license_hint: Some("Archive".into()),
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
    fn parses_archive_docs() {
        let json = r#"{"response":{"docs":[{"identifier":"vintage-poster-1","title":"Vintage Poster"}]}}"#;
        let items = parse_results(json);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].full_url, "https://archive.org/services/img/vintage-poster-1");
    }
}
