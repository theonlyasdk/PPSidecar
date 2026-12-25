use super::{BROWSER_UA, CacheState, MediaItem, is_challenge, make_id, slugify_query, title_from_slug};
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
    let url = format!("https://tenor.com/search/{slug}-gifs");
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

    static TENOR_RE: OnceLock<Regex> = OnceLock::new();
    let re = TENOR_RE.get_or_init(|| Regex::new(r#"https://media\d*\.tenor\.com/[^"'\s<>\\]+\.gif"#).unwrap());

    let mut seen_keys = HashSet::new();
    let mut results = Vec::new();
    for m in re.find_iter(&html) {
        let gif_url = m.as_str().to_string();
        let key = gif_url.split('/').next_back().unwrap_or(&gif_url).to_lowercase();
        if !seen_keys.insert(key) {
            continue;
        }
        let title = title_from_slug(&gif_url, &format!("{query} GIF"));
        let thumb_url = gif_url
            .replace("AAAAd/", "AAAAM/")
            .replace("AAAAC/", "AAAAM/");
        results.push(MediaItem {
            id: make_id("tenor", &gif_url),
            title,
            source: "tenor".into(),
            source_label: "Tenor".into(),
            source_page_url: url.clone(),
            thumb_url,
            full_url: gif_url,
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
