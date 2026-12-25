use super::guard::{GuardError, RequestGuard};
use super::{BROWSER_UA, CacheState, MediaItem, infer_alpha_hint, infer_format, make_id};
use regex::Regex;
use reqwest::Client;
use std::collections::HashSet;
use std::sync::OnceLock;
use std::time::Duration;

/// Best-effort public HTML parser for Google Images (`udm=2`).
/// Immediately enters cooldown on consent pages, JS walls, HTTP 403/429, or CAPTCHAs — never bypasses.
pub async fn search(
    client: &Client,
    guard: &RequestGuard,
    query: &str,
    transparent_only: bool,
) -> Result<(Vec<MediaItem>, bool), GuardError> {
    let effective_query = if transparent_only && !query.to_lowercase().contains("png") {
        format!("{query} png transparent")
    } else {
        query.to_string()
    };
    let tbs = if transparent_only { "&tbs=ic:trans" } else { "" };
    let url = format!(
        "https://www.google.com/search?udm=2&q={}&safe=active{tbs}",
        urlencoding::encode(&effective_query)
    );
    let fetched = guard
        .get_text(
            client,
            "google",
            &url,
            BROWSER_UA,
            "text/html,application/xhtml+xml",
            &[],
            Duration::from_millis(2000),
            4 * 1024 * 1024,
        )
        .await?;
    if !(200..300).contains(&fetched.status) {
        return Err(GuardError::Network(format!("HTTP {}", fetched.status)));
    }
    if fetched.final_url.contains("consent.google.") || fetched.final_url.contains("/sorry/") {
        guard.record_throttle(
            "google",
            None,
            true,
            "Consent/verification gate detected — paused",
        );
        return Ok((vec![], true));
    }
    Ok((parse_html(&fetched.body), false))
}

fn parse_html(html: &str) -> Vec<MediaItem> {
    // Public SSR image tuples occasionally carry `["https://...jpg", height, width]`.
    static TUPLE_RE: OnceLock<Regex> = OnceLock::new();
    let re = TUPLE_RE.get_or_init(|| {
        Regex::new(r#"\[\s*"(https?://[^"\\]+\.(?:jpe?g|png|webp|gif)(?:\?[^"\\]*)?)"\s*,\s*(\d{2,5})\s*,\s*(\d{2,5})\s*\]"#).unwrap()
    });

    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for cap in re.captures_iter(html) {
        let Some(u) = cap.get(1) else { continue };
        let url = u.as_str().replace("\\u003d", "=").replace("\\u0026", "&");
        if url.contains("encrypted-tbn")
            || url.contains("gstatic.com")
            || url.contains("google.com/images")
        {
            continue;
        }
        let h: u32 = cap.get(2).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
        let w: u32 = cap.get(3).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
        if w < 180 && h < 180 {
            continue;
        }
        if !seen.insert(url.clone()) {
            continue;
        }
        let title = super::title_from_slug(&url, "Image");
        let (ext, mime) = infer_format(&url, "image/jpeg");
        let alpha = infer_alpha_hint(&title, &url, &mime);
        out.push(MediaItem {
            id: make_id("google", &url),
            title,
            source: "google".into(),
            source_label: "Google".into(),
            source_page_url: url.clone(),
            thumb_url: url.clone(),
            full_url: url,
            width: w,
            height: h,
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
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_public_image_tuples_and_skips_thumbnails() {
        let html = r#"["https://encrypted-tbn0.gstatic.com/images.jpg",200,200],["https://cdn.site.org/mountain-peak.jpg",1080,1920]"#;
        let items = parse_html(html);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].width, 1920);
        assert_eq!(items[0].height, 1080);
    }
}
