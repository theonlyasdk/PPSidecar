use super::guard::{GuardError, RequestGuard};
use super::{
    BROWSER_UA, CacheState, MediaItem, decode_html_entities, infer_alpha_hint, infer_format,
    make_id, title_from_slug,
};
use regex::Regex;
use reqwest::{Client, Url};
use serde_json::Value;
use std::collections::HashSet;
use std::net::IpAddr;
use std::sync::OnceLock;
use std::time::Duration;

const MAX_ITEMS_PER_PAGE: usize = 120;
const MAX_PAGE_BYTES: usize = 5 * 1024 * 1024;

pub fn is_direct_url(input: &str) -> bool {
    let t = input.trim();
    !t.contains(' ') && (t.starts_with("http://") || t.starts_with("https://"))
}

pub fn validate_public_url(raw: &str) -> Result<Url, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Enter a web page URL".into());
    }
    let normalized = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else if trimmed.contains("://") {
        return Err("Only http:// and https:// pages are supported".into());
    } else if trimmed.contains('.') && !trimmed.contains(' ') {
        format!("https://{trimmed}")
    } else {
        return Err("URL must start with https:// or http://".into());
    };
    let parsed = Url::parse(&normalized).map_err(|_| "Invalid URL format".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("Only http:// and https:// pages are supported".into());
    }
    let Some(host) = parsed.host_str() else {
        return Err("URL is missing a host name".into());
    };
    let lower_host = host.to_ascii_lowercase();
    if lower_host == "localhost"
        || lower_host.ends_with(".localhost")
        || lower_host.ends_with(".local")
    {
        return Err("Local network addresses cannot be fetched".into());
    }
    let stripped_v6 = lower_host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = stripped_v6.parse::<IpAddr>() {
        if is_non_public_ip(ip) {
            return Err("Private or local IP addresses cannot be fetched".into());
        }
    }
    Ok(parsed)
}

fn is_non_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_documentation()
        }
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_non_public_ip(IpAddr::V4(mapped));
            }
            let seg0 = v6.segments()[0];
            v6.is_loopback()
                || v6.is_unspecified()
                || (seg0 & 0xfe00) == 0xfc00 // fc00::/7 unique local
                || (seg0 & 0xffc0) == 0xfe80 // fe80::/10 link-local
        }
    }
}

pub fn default_label_for_url(url: &Url) -> String {
    url.host_str()
        .map(|h| h.trim_start_matches("www.").to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Custom Page".into())
}

pub async fn extract_from_page(
    client: &Client,
    guard: &RequestGuard,
    provider_id: &str,
    label: &str,
    raw_url: &str,
    query_filter: Option<&str>,
    match_all: bool,
) -> Result<Vec<MediaItem>, String> {
    let url = validate_public_url(raw_url)?;
    if !guard.is_allowed_by_robots(client, &url).await {
        return Err("Site disallows automated fetching (robots.txt)".into());
    }

    let fetched = guard
        .get_text(
            client,
            provider_id,
            url.as_str(),
            BROWSER_UA,
            "text/html,application/xhtml+xml,image/*;q=0.8",
            &[],
            Duration::from_millis(1200),
            MAX_PAGE_BYTES,
        )
        .await
        .map_err(|e| match e {
            GuardError::Throttled { reason, .. } => reason,
            GuardError::Network(m) => m,
        })?;

    if fetched.status == 401 {
        return Err("This page requires a login. Only paste public pages.".into());
    }
    if !(200..300).contains(&fetched.status) {
        return Err(format!("HTTP {}", fetched.status));
    }

    let final_url = Url::parse(&fetched.final_url).unwrap_or(url);
    let extracted = extract_images_from_html(&final_url, &fetched.body, provider_id, label);
    if looks_like_login_wall(&final_url, &fetched.body, extracted.len()) {
        return Err("This page appears to require a login. Only paste public pages.".into());
    }

    let filtered = match query_filter.map(str::trim).filter(|q| !q.is_empty()) {
        None => extracted,
        Some(_) if match_all => extracted,
        Some(q) => {
            let ql = q.to_lowercase();
            let domain = default_label_for_url(&final_url).to_lowercase();
            let label_l = label.to_lowercase();
            if domain.contains(&ql) || label_l.contains(&ql) {
                extracted
            } else {
                let toks: Vec<String> = ql
                    .split(|c: char| !c.is_alphanumeric())
                    .filter(|t| t.len() >= 2)
                    .map(String::from)
                    .collect();
                if toks.is_empty() {
                    extracted
                } else {
                    let page_title = extract_page_title(&fetched.body).to_lowercase();
                    let page_matches = toks.iter().all(|t| page_title.contains(t.as_str()));
                    if page_matches {
                        extracted
                    } else {
                        extracted
                            .into_iter()
                            .filter(|it| {
                                let hay = format!("{} {}", it.title, it.full_url).to_lowercase();
                                toks.iter().any(|t| hay.contains(t.as_str()))
                            })
                            .collect()
                    }
                }
            }
        }
    };

    Ok(filtered)
}

fn looks_like_login_wall(final_url: &Url, html: &str, found_images: usize) -> bool {
    let path_l = final_url.path().to_ascii_lowercase();
    let redirected_to_auth = [
        "/login",
        "/signin",
        "/sign-in",
        "/log-in",
        "/accounts/login",
        "/auth/",
        "/oauth/",
    ]
    .iter()
    .any(|p| path_l.contains(p));
    if redirected_to_auth && found_images < 3 {
        return true;
    }
    let head: String = html.chars().take(60_000).collect();
    let lower = head.to_lowercase();
    let has_pw = lower.contains("type=\"password\"") || lower.contains("type='password'");
    has_pw && found_images < 2
}

fn extract_page_title(html: &str) -> String {
    static TITLE_RE: OnceLock<Regex> = OnceLock::new();
    let re = TITLE_RE.get_or_init(|| Regex::new(r"(?is)<title[^>]*>(.*?)</title>").unwrap());
    re.captures(html)
        .and_then(|c| c.get(1))
        .map(|m| decode_html_entities(m.as_str()).trim().to_string())
        .unwrap_or_default()
}

pub fn extract_images_from_html(
    base_url: &Url,
    html: &str,
    provider_id: &str,
    source_label: &str,
) -> Vec<MediaItem> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let page_url_str = base_url.to_string();
    let mut push = |raw: &str, alt: &str, w: u32, h: u32| {
        if out.len() >= MAX_ITEMS_PER_PAGE {
            return;
        }
        let cleaned = decode_html_entities(raw.trim());
        if cleaned.is_empty()
            || cleaned.starts_with("data:")
            || cleaned.starts_with("javascript:")
            || cleaned.starts_with("blob:")
        {
            return;
        }
        let Ok(resolved) = base_url.join(&cleaned) else {
            return;
        };
        if !matches!(resolved.scheme(), "http" | "https") {
            return;
        }
        let full_url = resolved.to_string();
        if is_junk_image(&full_url, alt, w, h) {
            return;
        }
        if !seen.insert(full_url.clone()) {
            return;
        }
        let title = {
            let t = decode_html_entities(alt.trim());
            if t.len() >= 2 {
                t
            } else {
                title_from_slug(&full_url, source_label)
            }
        };
        let (ext, mime) = infer_format(&full_url, "image/jpeg");
        if ext == "svg" {
            return;
        }
        let alpha = infer_alpha_hint(&title, &full_url, &mime);
        out.push(MediaItem {
            id: make_id(provider_id, &full_url),
            title,
            source: provider_id.to_string(),
            source_label: source_label.to_string(),
            source_page_url: page_url_str.clone(),
            thumb_url: full_url.clone(),
            full_url,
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
    };

    static META_RE: OnceLock<Regex> = OnceLock::new();
    static IMG_RE: OnceLock<Regex> = OnceLock::new();
    static SRCSET_TAG_RE: OnceLock<Regex> = OnceLock::new();
    static LD_RE: OnceLock<Regex> = OnceLock::new();
    static ANCHOR_RE: OnceLock<Regex> = OnceLock::new();
    static ATTR_CONTENT_RE: OnceLock<Regex> = OnceLock::new();
    static ATTR_ALT_RE: OnceLock<Regex> = OnceLock::new();
    static ATTR_W_RE: OnceLock<Regex> = OnceLock::new();
    static ATTR_H_RE: OnceLock<Regex> = OnceLock::new();
    static ATTR_SRCSET_RE: OnceLock<Regex> = OnceLock::new();

    // 1) OpenGraph / Twitter meta images
    let meta_re = META_RE.get_or_init(|| {
        Regex::new(r#"(?is)<meta\s+[^>]*?(?:property|name)=["'](?:og:image(?::secure_url)?|twitter:image(?::src)?)["'][^>]*>"#).unwrap()
    });
    let content_re = ATTR_CONTENT_RE
        .get_or_init(|| Regex::new(r#"(?is)\scontent=["']([^"']+)["']"#).unwrap());
    let page_title = extract_page_title(html);
    for m in meta_re.find_iter(html) {
        if let Some(c) = content_re.captures(m.as_str()).and_then(|c| c.get(1)) {
            push(c.as_str(), &page_title, 0, 0);
        }
    }

    // 2) JSON-LD structured image references
    let ld_re = LD_RE.get_or_init(|| {
        Regex::new(r#"(?is)<script[^>]*type=["']application/ld\+json["'][^>]*>(.*?)</script>"#)
            .unwrap()
    });
    for cap in ld_re.captures_iter(html) {
        if let Some(raw_json) = cap.get(1) {
            if let Ok(val) = serde_json::from_str::<Value>(raw_json.as_str().trim()) {
                collect_json_ld_images(&val, &page_title, &mut push);
            }
        }
    }

    // 3) <img> tags (prefer highest-res srcset / lazy data-* attrs)
    let img_re = IMG_RE.get_or_init(|| Regex::new(r"(?is)<img\s+[^>]+>").unwrap());
    let alt_re = ATTR_ALT_RE.get_or_init(|| Regex::new(r#"(?is)\salt=["']([^"']*)["']"#).unwrap());
    let w_re = ATTR_W_RE.get_or_init(|| Regex::new(r#"(?is)\swidth=["']?(\d{1,5})"#).unwrap());
    let h_re = ATTR_H_RE.get_or_init(|| Regex::new(r#"(?is)\sheight=["']?(\d{1,5})"#).unwrap());
    let srcset_re = ATTR_SRCSET_RE
        .get_or_init(|| Regex::new(r#"(?is)\s(?:data-)?srcset=["']([^"']+)["']"#).unwrap());

    for m in img_re.find_iter(html) {
        let tag = m.as_str();
        let alt = alt_re
            .captures(tag)
            .and_then(|c| c.get(1))
            .map(|x| x.as_str())
            .unwrap_or("");
        let w: u32 = w_re
            .captures(tag)
            .and_then(|c| c.get(1)?.as_str().parse().ok())
            .unwrap_or(0);
        let h: u32 = h_re
            .captures(tag)
            .and_then(|c| c.get(1)?.as_str().parse().ok())
            .unwrap_or(0);
        if let Some(ss) = srcset_re.captures(tag).and_then(|c| c.get(1)) {
            if let Some(best) = best_srcset_url(ss.as_str()) {
                push(best, alt, w, h);
                continue;
            }
        }
        let best_attr = extract_img_src_attr(tag);
        if let Some(src) = best_attr {
            push(&src, alt, w, h);
        }
    }

    // 4) <source srcset="..."> inside <picture>
    let source_re =
        SRCSET_TAG_RE.get_or_init(|| Regex::new(r"(?is)<source\s+[^>]+>").unwrap());
    for m in source_re.find_iter(html) {
        if let Some(ss) = srcset_re.captures(m.as_str()).and_then(|c| c.get(1)) {
            if let Some(best) = best_srcset_url(ss.as_str()) {
                push(best, "", 0, 0);
            }
        }
    }

    // 5) Direct image <a href="..."> links
    let anchor_re = ANCHOR_RE.get_or_init(|| {
        Regex::new(r#"(?is)<a\s+[^>]*href=["']([^"']+\.(?:jpe?g|png|webp|gif)(?:\?[^"']*)?)["'][^>]*>"#).unwrap()
    });
    for cap in anchor_re.captures_iter(html) {
        if let Some(href) = cap.get(1) {
            push(href.as_str(), "", 0, 0);
        }
    }

    out
}

fn extract_img_src_attr(tag: &str) -> Option<String> {
    static ATTR_HI: OnceLock<Regex> = OnceLock::new();
    static ATTR_ORIG: OnceLock<Regex> = OnceLock::new();
    static ATTR_DATA: OnceLock<Regex> = OnceLock::new();
    static ATTR_LAZY: OnceLock<Regex> = OnceLock::new();
    static ATTR_SRC: OnceLock<Regex> = OnceLock::new();

    for re in [
        ATTR_HI.get_or_init(|| Regex::new(r#"(?is)\sdata-hi-res-src=["']([^"']+)["']"#).unwrap()),
        ATTR_ORIG.get_or_init(|| Regex::new(r#"(?is)\sdata-original=["']([^"']+)["']"#).unwrap()),
        ATTR_DATA.get_or_init(|| Regex::new(r#"(?is)\sdata-src=["']([^"']+)["']"#).unwrap()),
        ATTR_LAZY.get_or_init(|| Regex::new(r#"(?is)\sdata-lazy-src=["']([^"']+)["']"#).unwrap()),
        ATTR_SRC.get_or_init(|| Regex::new(r#"(?is)\ssrc=["']([^"']+)["']"#).unwrap()),
    ] {
        if let Some(v) = re.captures(tag).and_then(|c| c.get(1)) {
            let s = v.as_str().trim();
            if !s.is_empty() && !s.starts_with("data:") {
                return Some(s.to_string());
            }
        }
    }
    None
}

fn best_srcset_url(srcset: &str) -> Option<&str> {
    let mut best: Option<(&str, f32)> = None;
    for part in srcset.split(',') {
        let mut tokens = part.split_whitespace();
        let Some(url) = tokens.next() else { continue };
        if url.is_empty() || url.starts_with("data:") {
            continue;
        }
        let weight = match tokens.next() {
            Some(desc) if desc.ends_with('w') || desc.ends_with('W') => desc[..desc.len() - 1]
                .parse::<f32>()
                .unwrap_or(1.0),
            Some(desc) if desc.ends_with('x') || desc.ends_with('X') => {
                desc[..desc.len() - 1].parse::<f32>().unwrap_or(1.0) * 500.0
            }
            _ => 100.0,
        };
        if best.map(|(_, bw)| weight > bw).unwrap_or(true) {
            best = Some((url, weight));
        }
    }
    best.map(|(u, _)| u)
}

fn collect_json_ld_images(val: &Value, fallback_title: &str, push: &mut impl FnMut(&str, &str, u32, u32)) {
    match val {
        Value::Object(map) => {
            let title = map
                .get("name")
                .or_else(|| map.get("headline"))
                .and_then(Value::as_str)
                .unwrap_or(fallback_title);
            for key in ["image", "contentUrl", "thumbnailUrl"] {
                if let Some(v) = map.get(key) {
                    match v {
                        Value::String(s) => push(s, title, 0, 0),
                        Value::Object(_) | Value::Array(_) => {
                            collect_json_ld_images(v, title, push);
                        }
                        _ => {}
                    }
                }
            }
            if let Some(url) = map.get("url").and_then(Value::as_str) {
                let lower = url.to_ascii_lowercase();
                if [".jpg", ".jpeg", ".png", ".webp", ".gif"]
                    .iter()
                    .any(|ext| lower.contains(ext))
                {
                    push(url, title, 0, 0);
                }
            }
            if let Some(graph) = map.get("@graph") {
                collect_json_ld_images(graph, fallback_title, push);
            }
        }
        Value::Array(arr) => {
            for item in arr {
                collect_json_ld_images(item, fallback_title, push);
            }
        }
        _ => {}
    }
}

fn is_junk_image(url: &str, alt: &str, w: u32, h: u32) -> bool {
    if (w > 0 && w < 120) || (h > 0 && h < 120) {
        return true;
    }
    let lower = format!("{url} {alt}").to_lowercase();
    if lower.ends_with(".svg") || lower.contains(".svg?") || lower.ends_with(".ico") {
        return true;
    }
    [
        "favicon",
        "sprite",
        "pixel.gif",
        "spacer.gif",
        "1x1",
        "blank.gif",
        "spinner",
        "loading.",
        "emoji",
        "gravatar.com/avatar",
    ]
    .iter()
    .any(|bad| lower.contains(bad))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_public_urls_and_blocks_private_hosts() {
        assert!(validate_public_url("https://example.com/gallery").is_ok());
        assert!(validate_public_url("http://127.0.0.1/secret").is_err());
        assert!(validate_public_url("http://localhost:8080/").is_err());
        assert!(validate_public_url("http://192.168.1.5/nas").is_err());
        assert!(validate_public_url("http://10.0.0.1/internal").is_err());
        assert!(validate_public_url("file:///C:/Windows/win.ini").is_err());
        assert!(validate_public_url("http://[::1]/test").is_err());
    }

    #[test]
    fn extracts_og_jsonld_srcset_and_filters_junk() {
        let base = Url::parse("https://textures.example.com/pack/").unwrap();
        let html = r#"
            <html>
            <head>
                <title>Film Grains</title>
                <meta property="og:image" content="/og-cover.jpg">
                <script type="application/ld+json">{"@type":"ImageObject","name":"Grain 01","contentUrl":"https://cdn.example.com/grain01.png"}</script>
            </head>
            <body>
                <img src="/tiny.png" width="16" height="16" alt="icon">
                <img src="/sprite.png" alt="ui sprite">
                <img src="/low.jpg" srcset="/low.jpg 400w, /high.jpg 1600w" alt="High Res Grain">
                <img data-src="lazy-photo.webp" alt="Lazy Overlay">
                <a href="downloads/full-sheet.png">Download</a>
            </body>
            </html>
        "#;
        let items = extract_images_from_html(&base, html, "custom_1", "Textures");
        let urls: Vec<&str> = items.iter().map(|i| i.full_url.as_str()).collect();
        assert!(urls.contains(&"https://textures.example.com/og-cover.jpg"));
        assert!(urls.contains(&"https://cdn.example.com/grain01.png"));
        assert!(urls.contains(&"https://textures.example.com/high.jpg"));
        assert!(urls.contains(&"https://textures.example.com/pack/lazy-photo.webp"));
        assert!(urls.contains(&"https://textures.example.com/pack/downloads/full-sheet.png"));
        assert!(!urls.iter().any(|u| u.contains("tiny.png") || u.contains("sprite.png")));
    }

    #[test]
    fn detects_login_walls() {
        let login_url = Url::parse("https://site.example.com/accounts/login?next=/feed").unwrap();
        assert!(looks_like_login_wall(&login_url, "<html></html>", 0));
        let ok_url = Url::parse("https://site.example.com/gallery").unwrap();
        assert!(looks_like_login_wall(&ok_url, "<input type=\"password\">", 0));
        assert!(!looks_like_login_wall(&ok_url, "<input type=\"password\">", 8));
    }
}
