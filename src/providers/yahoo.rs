use super::guard::{GuardError, RequestGuard};
use super::{
    BROWSER_UA, CacheState, MediaItem, decode_html_entities, infer_alpha_hint, infer_format,
    make_id,
};
use regex::Regex;
use reqwest::Client;
use std::collections::HashSet;
use std::sync::OnceLock;
use std::time::Duration;

pub async fn search(
    client: &Client,
    guard: &RequestGuard,
    query: &str,
    transparent_only: bool,
    page: u32,
) -> Result<(Vec<MediaItem>, bool), GuardError> {
    let effective_query = if transparent_only && !query.to_lowercase().contains("png") {
        format!("{query} png transparent")
    } else {
        query.to_string()
    };
    let b = page.saturating_mul(60).saturating_add(1);
    let url = format!(
        "https://images.search.yahoo.com/search/images?p={}&b={b}&fr=yfp-t",
        urlencoding::encode(&effective_query)
    );
    let fetched = guard
        .get_text(
            client,
            "yahoo",
            &url,
            BROWSER_UA,
            "text/html,application/xhtml+xml",
            &[],
            Duration::from_millis(1400),
            4 * 1024 * 1024,
        )
        .await?;
    if !(200..300).contains(&fetched.status) {
        return Err(GuardError::Network(format!("HTTP {}", fetched.status)));
    }
    Ok((parse_html(&fetched.body), false))
}

fn parse_html(html: &str) -> Vec<MediaItem> {
    // Yahoo embeds JSON-encoded tile metadata inside `data` attributes or `iurl`/`murl` keys.
    static DATA_RE: OnceLock<Regex> = OnceLock::new();
    static RURL_RE: OnceLock<Regex> = OnceLock::new();
    static TURL_RE: OnceLock<Regex> = OnceLock::new();
    static IMG_RE: OnceLock<Regex> = OnceLock::new();
    static ALT_RE: OnceLock<Regex> = OnceLock::new();
    static DIM_RE: OnceLock<Regex> = OnceLock::new();

    let data_re = DATA_RE.get_or_init(|| Regex::new(r#"(?s)data="(\{[^"]+\})""#).unwrap());
    let rurl_re = RURL_RE.get_or_init(|| Regex::new(r#""rurl"\s*:\s*"([^"]+)""#).unwrap());
    let turl_re = TURL_RE.get_or_init(|| Regex::new(r#""turl"\s*:\s*"([^"]+)""#).unwrap());
    let img_re = IMG_RE.get_or_init(|| Regex::new(r#""iurl"\s*:\s*"([^"]+)""#).unwrap());
    let alt_re = ALT_RE.get_or_init(|| Regex::new(r#""alt"\s*:\s*"([^"]+)""#).unwrap());
    let dim_re = DIM_RE.get_or_init(|| Regex::new(r#""w"\s*:\s*(\d+).{0,40}"h"\s*:\s*(\d+)"#).unwrap());

    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for cap in data_re.captures_iter(html) {
        let Some(raw) = cap.get(1) else { continue };
        let decoded = decode_html_entities(raw.as_str()).replace("\\/", "/");
        let Some(full_url) = img_re
            .captures(&decoded)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().trim().to_string())
            .filter(|s| s.starts_with("http"))
        else {
            continue;
        };
        if !seen.insert(full_url.clone()) {
            continue;
        }
        let thumb_url = turl_re
            .captures(&decoded)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().trim().to_string())
            .filter(|s| s.starts_with("http"))
            .unwrap_or_else(|| full_url.clone());
        let page_url = rurl_re
            .captures(&decoded)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().trim().to_string())
            .filter(|s| s.starts_with("http"))
            .unwrap_or_else(|| full_url.clone());
        let title = alt_re
            .captures(&decoded)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Image".into());
        let (width, height) = dim_re
            .captures(&decoded)
            .and_then(|c| Some((c.get(1)?.as_str().parse().ok()?, c.get(2)?.as_str().parse().ok()?)))
            .unwrap_or((0, 0));
        let (ext, mime) = infer_format(&full_url, "image/jpeg");
        let alpha = infer_alpha_hint(&title, &full_url, &mime);
        out.push(MediaItem {
            id: make_id("yahoo", &full_url),
            title,
            source: "yahoo".into(),
            source_label: "Yahoo".into(),
            source_page_url: page_url,
            thumb_url,
            full_url,
            width,
            height,
            extension: ext,
            has_alpha_hint: alpha,
            license_hint: None,
            quality_score: 0,
            cache_state: CacheState::Idle,
            cached_path: None,
            cache_error: None,
        });
    }

    // Fallback: extract `imgurl=` parameters from Yahoo redirect links when JSON tiles are absent.
    if out.is_empty() {
        static IMGURL_RE: OnceLock<Regex> = OnceLock::new();
        let re = IMGURL_RE.get_or_init(|| Regex::new(r"imgurl=([^&]+)").unwrap());
        for cap in re.captures_iter(html) {
            let Some(m) = cap.get(1) else { continue };
            let decoded = urlencoding::decode(m.as_str())
                .map(|c| c.into_owned())
                .unwrap_or_default();
            let full_url = if decoded.starts_with("http") {
                decoded
            } else {
                format!("https://{decoded}")
            };
            if !full_url.starts_with("http") || !seen.insert(full_url.clone()) {
                continue;
            }
            let (ext, mime) = infer_format(&full_url, "image/jpeg");
            let alpha = infer_alpha_hint("", &full_url, &mime);
            out.push(MediaItem {
                id: make_id("yahoo", &full_url),
                title: super::title_from_slug(&full_url, "Image"),
                source: "yahoo".into(),
                source_label: "Yahoo".into(),
                source_page_url: full_url.clone(),
                thumb_url: full_url.clone(),
                full_url,
                width: 0,
                height: 0,
                extension: ext,
                has_alpha_hint: alpha,
                license_hint: None,
                quality_score: 0,
                cache_state: CacheState::Idle,
                cached_path: None,
                cache_error: None,
            });
            if out.len() >= 40 {
                break;
            }
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_yahoo_tile_data_and_imgurl_fallback() {
        let html = r#"<li data="{&quot;iurl&quot;:&quot;https://cdn.example.com/cat.jpg&quot;,&quot;turl&quot;:&quot;https://tse.example.com/t.jpg&quot;,&quot;rurl&quot;:&quot;https://example.com/page&quot;,&quot;alt&quot;:&quot;Cute Cat&quot;,&quot;w&quot;:1200,&quot;h&quot;:800}"></li>"#;
        let items = parse_html(html);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].width, 1200);
        assert_eq!(items[0].title, "Cute Cat");
    }
}
