use super::{BROWSER_UA, CacheState, MediaItem, is_challenge, make_id, slugify_query};
use regex::Regex;
use reqwest::Client;
use std::collections::HashSet;
use std::sync::OnceLock;
use std::time::Duration;

pub async fn search(client: &Client, query: &str) -> Result<(Vec<MediaItem>, bool), String> {
    let slug = slugify_query(query);
    if slug.is_empty() {
        return Ok((vec![], false));
    }
    let url = format!("https://giphy.com/search/{slug}");
    let resp = client
        .get(&url)
        .header("User-Agent", BROWSER_UA)
        .header("Accept", "text/html,application/xhtml+xml")
        .header("Accept-Language", "en-US,en;q=0.9")
        .timeout(Duration::from_secs(9))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    let html = resp.text().await.map_err(|e| e.to_string())?;
    if is_challenge(status, &html) {
        return Ok((vec![], true));
    }
    if !(200..300).contains(&status) {
        return Err(format!("HTTP {status}"));
    }

    static GIPHY_RE: OnceLock<Regex> = OnceLock::new();
    let re = GIPHY_RE.get_or_init(|| {
        Regex::new(r#"media\d*\.giphy\.com/media/(?:v1\.[^/"'\\]+/)?([A-Za-z0-9]{8,22})"#).unwrap()
    });

    let mut seen_ids = HashSet::new();
    let mut results = Vec::new();
    for cap in re.captures_iter(&html) {
        let Some(id_cap) = cap.get(1) else { continue };
        let gid = id_cap.as_str();
        if !seen_ids.insert(gid.to_string()) {
            continue;
        }
        let full_url = format!("https://media.giphy.com/media/{gid}/giphy.gif");
        let thumb_url = format!("https://media.giphy.com/media/{gid}/200w.gif");
        results.push(MediaItem {
            id: make_id("giphy", &full_url),
            title: format!("{query} GIF"),
            source: "giphy".into(),
            source_label: "Giphy".into(),
            source_page_url: format!("https://giphy.com/gifs/{gid}"),
            thumb_url,
            full_url,
            width: 0,
            height: 0,
            extension: "gif".into(),
            has_alpha_hint: false,
            license_hint: None,
            quality_score: 0,
            cache_state: CacheState::Idle,
            cached_path: None,
            cache_error: None,
        });
        if results.len() >= 36 {
            break;
        }
    }

    Ok((results, false))
}
