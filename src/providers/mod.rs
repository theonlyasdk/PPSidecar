pub mod archive;
pub mod artic;
pub mod bing;
pub mod cleveland;
pub mod custom_page;
pub mod duckduckgo;
pub mod flickr;
pub mod giphy;
pub mod google;
pub mod guard;
pub mod inaturalist;
pub mod nasa;
pub mod openverse;
pub mod pexels;
pub mod pixabay;
pub mod tenor;
pub mod unsplash;
pub mod vam;
pub mod wallhaven;
pub mod wikimedia;
pub mod yahoo;

use crate::config::{CustomPageSource, SearchMode};
use guard::{GuardError, RequestGuard};
use reqwest::Client;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::task::JoinSet;

pub const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderCategory {
    WebSearch,
    OpenLibraries,
    Gifs,
    ApiKeys,
}

#[derive(Debug, Clone, Copy)]
pub struct ProviderDef {
    pub id: &'static str,
    pub label: &'static str,
    pub category: ProviderCategory,
    pub supports_images: bool,
    pub supports_gifs: bool,
    pub max_auto_pages: u32,
    pub default_enabled: bool,
    pub requires_key: bool,
    pub search_boost: i32,
}

pub const PROVIDER_DEFS: &[ProviderDef] = &[
    // Web Search
    ProviderDef { id: "bing", label: "Bing", category: ProviderCategory::WebSearch, supports_images: true, supports_gifs: true, max_auto_pages: 3, default_enabled: true, requires_key: false, search_boost: 16 },
    ProviderDef { id: "duckduckgo", label: "DuckDuckGo", category: ProviderCategory::WebSearch, supports_images: true, supports_gifs: true, max_auto_pages: 3, default_enabled: true, requires_key: false, search_boost: 16 },
    ProviderDef { id: "yahoo", label: "Yahoo", category: ProviderCategory::WebSearch, supports_images: true, supports_gifs: false, max_auto_pages: 2, default_enabled: true, requires_key: false, search_boost: 12 },
    ProviderDef { id: "google", label: "Google", category: ProviderCategory::WebSearch, supports_images: true, supports_gifs: false, max_auto_pages: 1, default_enabled: false, requires_key: false, search_boost: 16 },
    // Open Libraries & Media
    ProviderDef { id: "openverse", label: "Openverse", category: ProviderCategory::OpenLibraries, supports_images: true, supports_gifs: false, max_auto_pages: 1, default_enabled: true, requires_key: false, search_boost: 9 },
    ProviderDef { id: "wikimedia", label: "Wikimedia", category: ProviderCategory::OpenLibraries, supports_images: true, supports_gifs: false, max_auto_pages: 2, default_enabled: true, requires_key: false, search_boost: 7 },
    ProviderDef { id: "wallhaven", label: "Wallhaven", category: ProviderCategory::OpenLibraries, supports_images: true, supports_gifs: false, max_auto_pages: 3, default_enabled: true, requires_key: false, search_boost: 14 },
    ProviderDef { id: "flickr", label: "Flickr", category: ProviderCategory::OpenLibraries, supports_images: true, supports_gifs: false, max_auto_pages: 1, default_enabled: true, requires_key: false, search_boost: 8 },
    ProviderDef { id: "archive", label: "Internet Archive", category: ProviderCategory::OpenLibraries, supports_images: true, supports_gifs: false, max_auto_pages: 2, default_enabled: true, requires_key: false, search_boost: 4 },
    ProviderDef { id: "nasa", label: "NASA", category: ProviderCategory::OpenLibraries, supports_images: true, supports_gifs: false, max_auto_pages: 2, default_enabled: true, requires_key: false, search_boost: 8 },
    ProviderDef { id: "inaturalist", label: "iNaturalist", category: ProviderCategory::OpenLibraries, supports_images: true, supports_gifs: false, max_auto_pages: 2, default_enabled: true, requires_key: false, search_boost: 6 },
    ProviderDef { id: "artic", label: "Art Institute", category: ProviderCategory::OpenLibraries, supports_images: true, supports_gifs: false, max_auto_pages: 2, default_enabled: true, requires_key: false, search_boost: 5 },
    ProviderDef { id: "cleveland", label: "Cleveland Art", category: ProviderCategory::OpenLibraries, supports_images: true, supports_gifs: false, max_auto_pages: 2, default_enabled: true, requires_key: false, search_boost: 5 },
    ProviderDef { id: "vam", label: "V&A Museum", category: ProviderCategory::OpenLibraries, supports_images: true, supports_gifs: false, max_auto_pages: 2, default_enabled: true, requires_key: false, search_boost: 5 },
    // GIFs
    ProviderDef { id: "tenor", label: "Tenor", category: ProviderCategory::Gifs, supports_images: false, supports_gifs: true, max_auto_pages: 1, default_enabled: true, requires_key: false, search_boost: 16 },
    ProviderDef { id: "giphy", label: "Giphy", category: ProviderCategory::Gifs, supports_images: false, supports_gifs: true, max_auto_pages: 1, default_enabled: true, requires_key: false, search_boost: 16 },
    // Optional API-key stock sources (disabled by default)
    ProviderDef { id: "pexels", label: "Pexels", category: ProviderCategory::ApiKeys, supports_images: true, supports_gifs: false, max_auto_pages: 2, default_enabled: false, requires_key: true, search_boost: 15 },
    ProviderDef { id: "pixabay", label: "Pixabay", category: ProviderCategory::ApiKeys, supports_images: true, supports_gifs: false, max_auto_pages: 2, default_enabled: false, requires_key: true, search_boost: 15 },
    ProviderDef { id: "unsplash", label: "Unsplash", category: ProviderCategory::ApiKeys, supports_images: true, supports_gifs: false, max_auto_pages: 2, default_enabled: false, requires_key: true, search_boost: 15 },
];

pub fn provider_def(id: &str) -> Option<&'static ProviderDef> {
    PROVIDER_DEFS.iter().find(|d| d.id == id)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheState {
    Idle,
    Downloading,
    Cached,
    Error,
}

#[derive(Debug, Clone)]
pub struct MediaItem {
    pub id: String,
    pub title: String,
    pub source: String,
    pub source_label: String,
    pub source_page_url: String,
    pub thumb_url: String,
    pub full_url: String,
    pub width: u32,
    pub height: u32,
    pub extension: String,
    pub has_alpha_hint: bool,
    pub license_hint: Option<String>,
    pub quality_score: u32,
    pub cache_state: CacheState,
    pub cached_path: Option<String>,
    pub cache_error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderState {
    Ok,
    Empty,
    Throttled,
    Error,
}

#[derive(Debug, Clone)]
pub struct ProviderStatus {
    pub id: String,
    #[allow(dead_code)]
    pub label: String,
    pub state: ProviderState,
    #[allow(dead_code)]
    pub count: usize,
    #[allow(dead_code)]
    pub message: Option<String>,
}

pub struct SearchResponse {
    pub results: Vec<MediaItem>,
    pub statuses: Vec<ProviderStatus>,
    pub providers_with_more: Vec<String>,
}

pub fn fnv1a_hex(input: &str) -> String {
    let mut hash: u32 = 0x811c9dc5;
    for b in input.bytes() {
        hash ^= b as u32;
        hash = hash.wrapping_mul(0x01000193);
    }
    format!("{hash:08x}")
}

pub fn make_id(source: &str, url: &str) -> String {
    format!("{source}_{}", fnv1a_hex(url))
}

pub fn slugify_query(query: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in query.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
    }
    out.trim_matches('-').to_string()
}

pub fn title_from_slug(url: &str, fallback: &str) -> String {
    let file = url.split('/').next_back().unwrap_or(fallback);
    let stem = file.split('?').next().unwrap_or(file);
    let stem = stem.rsplit_once('.').map(|(a, _)| a).unwrap_or(stem);
    let cleaned = stem.replace(['-', '_'], " ").trim().to_string();
    if cleaned.len() < 3 { fallback.into() } else { cleaned }
}

pub fn infer_format(url: &str, fallback_mime: &str) -> (String, String) {
    let clean = url
        .split('?')
        .next()
        .unwrap_or(url)
        .split('#')
        .next()
        .unwrap_or(url)
        .to_lowercase();
    if clean.ends_with(".gif") {
        return ("gif".into(), "image/gif".into());
    }
    if clean.ends_with(".png") {
        return ("png".into(), "image/png".into());
    }
    if clean.ends_with(".webp") {
        return ("webp".into(), "image/webp".into());
    }
    if clean.ends_with(".svg") {
        return ("svg".into(), "image/svg+xml".into());
    }
    if clean.ends_with(".avif") {
        return ("avif".into(), "image/avif".into());
    }
    if clean.ends_with(".jpeg") || clean.ends_with(".jpg") {
        return ("jpg".into(), "image/jpeg".into());
    }
    let m = fallback_mime.to_lowercase();
    if m.contains("gif") {
        ("gif".into(), "image/gif".into())
    } else if m.contains("png") {
        ("png".into(), "image/png".into())
    } else if m.contains("webp") {
        ("webp".into(), "image/webp".into())
    } else if m.contains("svg") {
        ("svg".into(), "image/svg+xml".into())
    } else {
        ("jpg".into(), "image/jpeg".into())
    }
}

pub fn infer_alpha_hint(title: &str, url: &str, mime: &str) -> bool {
    if mime == "image/svg+xml" {
        return true;
    }
    let hay = format!("{title} {url}").to_lowercase();
    if mime == "image/png" || hay.contains(".png") {
        return [
            "transparent",
            "no background",
            "nobg",
            "cutout",
            "icon",
            "logo",
            "sticker",
            "overlay",
            "png",
        ]
        .iter()
        .any(|k| hay.contains(k));
    }
    false
}

pub fn decode_html_entities(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
}

/// Canonical URL key for cross-provider deduplication (strips tracking & resize params).
pub fn canonical_dedupe_key(url: &str) -> String {
    let trimmed = url.trim();
    let Ok(parsed) = reqwest::Url::parse(trimmed) else {
        return trimmed.split('?').next().unwrap_or(trimmed).to_lowercase();
    };
    let host = parsed
        .host_str()
        .unwrap_or("")
        .to_ascii_lowercase()
        .trim_start_matches("www.")
        .to_string();
    let path = parsed.path().trim_end_matches('/').to_ascii_lowercase();
    let mut kept: Vec<String> = Vec::new();
    for (k, v) in parsed.query_pairs() {
        let kl = k.to_ascii_lowercase();
        let drop_param = matches!(
            kl.as_str(),
            "w" | "h" | "width" | "height" | "quality" | "q" | "cb" | "v" | "fit" | "auto" | "fm" | "dpr" | "crop"
        ) || kl.starts_with("utm_");
        if !drop_param {
            kept.push(format!("{kl}={}", v.to_ascii_lowercase()));
        }
    }
    kept.sort();
    if kept.is_empty() {
        format!("{host}{path}")
    } else {
        format!("{host}{path}?{}", kept.join("&"))
    }
}

pub fn score_item(item: &MediaItem, query: &str) -> u32 {
    let mut s: i32 = 45;
    if let Some(def) = provider_def(&item.source) {
        s += def.search_boost;
    } else if item.source.starts_with("custom_") {
        s += 10;
    }
    let max_dim = item.width.max(item.height);
    if max_dim >= 1280 {
        s += 14;
    } else if max_dim >= 720 || max_dim == 0 {
        s += 10;
    } else if max_dim < 350 {
        s -= 20;
    }
    let toks: Vec<String> = query
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| t.len() >= 2)
        .map(String::from)
        .collect();
    if !toks.is_empty() {
        let tl = item.title.to_lowercase();
        let hits = toks.iter().filter(|t| tl.contains(t.as_str())).count();
        s += ((hits as f64 / toks.len() as f64) * 18.0).round() as i32;
    }
    s.clamp(0, 100) as u32
}

/// Round-robin interleaving across providers (each bucket sorted by quality score descending)
/// so the Bento grid shows rich variety instead of 35 items from one source stacked on top.
pub fn interleave_by_source(items: Vec<MediaItem>) -> Vec<MediaItem> {
    let mut buckets: HashMap<String, Vec<MediaItem>> = HashMap::new();
    for item in items {
        buckets.entry(item.source.clone()).or_default().push(item);
    }
    for list in buckets.values_mut() {
        list.sort_by_key(|a| std::cmp::Reverse(a.quality_score));
    }
    let mut order: Vec<String> = buckets.keys().cloned().collect();
    order.sort_by(|a, b| {
        let sa = buckets.get(a).and_then(|v| v.first()).map(|x| x.quality_score).unwrap_or(0);
        let sb = buckets.get(b).and_then(|v| v.first()).map(|x| x.quality_score).unwrap_or(0);
        sb.cmp(&sa).then_with(|| a.cmp(b))
    });

    let mut out = Vec::new();
    let mut round = 0usize;
    loop {
        let mut pushed = false;
        for src in &order {
            if let Some(list) = buckets.get(src) {
                if round < list.len() {
                    out.push(list[round].clone());
                    pushed = true;
                }
            }
        }
        if !pushed {
            break;
        }
        round += 1;
    }
    out
}

fn cache_key_for(provider_id: &str, mode: SearchMode, alpha_only: bool, query: &str, page: u32) -> String {
    let mode_tag = match mode {
        SearchMode::Gifs => "gif",
        _ => "img",
    };
    let alpha_tag = if alpha_only { "a" } else { "n" };
    let norm = query.trim().to_lowercase();
    format!(
        "{}_{}",
        provider_id,
        fnv1a_hex(&format!("{provider_id}|{mode_tag}|{alpha_tag}|{norm}|{page}"))
    )
}

#[allow(clippy::too_many_arguments)]
async fn run_one_provider(
    client: Client,
    guard: Arc<RequestGuard>,
    id: String,
    label: String,
    query: String,
    aug_query: String,
    mode: SearchMode,
    alpha_only: bool,
    page: u32,
    api_key: String,
) -> (Vec<MediaItem>, ProviderStatus) {
    let ckey = cache_key_for(&id, mode, alpha_only, &query, page);
    if let Some(cached) = guard.get_search_cache(&ckey) {
        let count = cached.len();
        guard.record_ok(&id, count);
        return (
            cached,
            ProviderStatus {
                id,
                label,
                state: if count > 0 { ProviderState::Ok } else { ProviderState::Empty },
                count,
                message: None,
            },
        );
    }

    if let Some((secs, reason)) = guard.provider_cooldown_remaining(&id) {
        return (
            vec![],
            ProviderStatus {
                id,
                label,
                state: ProviderState::Throttled,
                count: 0,
                message: Some(format!("{reason} ({})", guard::format_cooldown(secs))),
            },
        );
    }

    let is_gif = mode == SearchMode::Gifs;
    let res: Result<(Vec<MediaItem>, bool), GuardError> = match id.as_str() {
        "bing" => bing::search(&client, &guard, &query, is_gif, alpha_only, page).await,
        "duckduckgo" => duckduckgo::search(&client, &guard, &query, is_gif, alpha_only, page).await,
        "yahoo" => yahoo::search(&client, &guard, &query, alpha_only, page).await,
        "google" => google::search(&client, &guard, &query, alpha_only).await,
        "openverse" => openverse::search(&client, &guard, &aug_query, page).await,
        "wikimedia" => wikimedia::search(&client, &guard, &aug_query, page)
            .await
            .map(|(items, throttled, _)| (items, throttled)),
        "wallhaven" => wallhaven::search(&client, &guard, &query, page).await,
        "flickr" => flickr::search(&client, &guard, &query).await,
        "archive" => archive::search(&client, &guard, &query, page).await,
        "nasa" => nasa::search(&client, &guard, &query, page).await,
        "inaturalist" => inaturalist::search(&client, &guard, &query, page).await,
        "artic" => artic::search(&client, &guard, &query, page).await,
        "cleveland" => cleveland::search(&client, &guard, &query, page).await,
        "vam" => vam::search(&client, &guard, &query, page).await,
        "tenor" => tenor::search(&client, &guard, &query).await,
        "giphy" => giphy::search(&client, &guard, &query).await,
        "pexels" => pexels::search(&client, &guard, &api_key, &query, page).await,
        "pixabay" => pixabay::search(&client, &guard, &api_key, &query, alpha_only, page).await,
        "unsplash" => unsplash::search(&client, &guard, &api_key, &query, page).await,
        _ => Ok((vec![], false)),
    };

    match res {
        Ok((_items, true)) => (
            vec![],
            ProviderStatus {
                id,
                label,
                state: ProviderState::Throttled,
                count: 0,
                message: Some("Paused due to rate limit".into()),
            },
        ),
        Ok((items, false)) => {
            let count = items.len();
            if count > 0 {
                guard.put_search_cache(&ckey, &items);
            }
            guard.record_ok(&id, count);
            (
                items,
                ProviderStatus {
                    id,
                    label,
                    state: if count > 0 { ProviderState::Ok } else { ProviderState::Empty },
                    count,
                    message: None,
                },
            )
        }
        Err(GuardError::Throttled { retry_after_secs, reason }) => (
            vec![],
            ProviderStatus {
                id,
                label,
                state: ProviderState::Throttled,
                count: 0,
                message: Some(format!("{reason} ({})", guard::format_cooldown(retry_after_secs))),
            },
        ),
        Err(GuardError::Network(msg)) => {
            guard.record_error(&id, msg.clone());
            (
                vec![],
                ProviderStatus {
                    id,
                    label,
                    state: ProviderState::Error,
                    count: 0,
                    message: Some(msg),
                },
            )
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn search_page(
    client: &Client,
    guard: &Arc<RequestGuard>,
    query: &str,
    mode: SearchMode,
    enabled_providers: &[String],
    api_keys: &HashMap<String, String>,
    custom_pages: &[CustomPageSource],
    page: u32,
    alpha_only: bool,
) -> SearchResponse {
    let q = query.trim();
    if q.is_empty() || matches!(mode, SearchMode::Video | SearchMode::Sfx | SearchMode::Music) {
        return SearchResponse {
            results: vec![],
            statuses: vec![],
            providers_with_more: vec![],
        };
    }

    let lower_q = q.to_lowercase();
    let aug_q = if mode == SearchMode::Images
        && alpha_only
        && !lower_q.contains("png")
        && !lower_q.contains("transparent")
    {
        format!("{q} transparent png")
    } else {
        q.to_string()
    };

    let mut set = JoinSet::new();
    for pid in enabled_providers {
        let Some(def) = provider_def(pid) else {
            continue;
        };
        if page >= def.max_auto_pages && page > 0 {
            continue;
        }
        // On manual "Load more" past max_auto_pages, still skip single-page feeds.
        if def.max_auto_pages == 1 && page > 0 {
            continue;
        }
        let api_key = api_keys.get(pid).cloned().unwrap_or_default();
        if def.requires_key && api_key.trim().is_empty() {
            continue;
        }
        set.spawn(run_one_provider(
            client.clone(),
            guard.clone(),
            def.id.to_string(),
            def.label.to_string(),
            q.to_string(),
            aug_q.clone(),
            mode,
            alpha_only,
            page,
            api_key,
        ));
    }

    // Include user-configured public custom web pages on page 0.
    if page == 0 {
        for cp in custom_pages.iter().filter(|p| p.enabled) {
            let client_c = client.clone();
            let guard_c = guard.clone();
            let id = format!("custom_{}", cp.id);
            let label = cp.label.clone();
            let url = cp.url.clone();
            let q_own = q.to_string();
            let match_all = cp.match_all;
            set.spawn(async move {
                match custom_page::extract_from_page(
                    &client_c,
                    &guard_c,
                    &id,
                    &label,
                    &url,
                    Some(&q_own),
                    match_all,
                )
                .await
                {
                    Ok(items) => {
                        let count = items.len();
                        guard_c.record_ok(&id, count);
                        (
                            items,
                            ProviderStatus {
                                id,
                                label,
                                state: if count > 0 { ProviderState::Ok } else { ProviderState::Empty },
                                count,
                                message: None,
                            },
                        )
                    }
                    Err(e) => {
                        guard_c.record_error(&id, e.clone());
                        (
                            vec![],
                            ProviderStatus {
                                id,
                                label,
                                state: ProviderState::Error,
                                count: 0,
                                message: Some(e),
                            },
                        )
                    }
                }
            });
        }
    }

    let mut raw_results = Vec::new();
    let mut statuses = Vec::new();
    let mut with_more = Vec::new();
    while let Some(joined) = set.join_next().await {
        if let Ok((items, st)) = joined {
            if st.state == ProviderState::Ok {
                if let Some(def) = provider_def(&st.id) {
                    if page + 1 < def.max_auto_pages {
                        with_more.push(st.id.clone());
                    }
                }
            }
            raw_results.extend(items);
            statuses.push(st);
        }
    }

    // Deduplicate canonically, keeping the highest-resolution version of duplicates.
    let mut dedup_map: HashMap<String, MediaItem> = HashMap::new();
    for mut item in raw_results {
        item.quality_score = score_item(&item, q);
        let key = canonical_dedupe_key(&item.full_url);
        let pixels = (item.width as u64) * (item.height as u64);
        match dedup_map.get(&key) {
            Some(existing) if (existing.width as u64) * (existing.height as u64) >= pixels => {}
            _ => {
                dedup_map.insert(key, item);
            }
        }
    }

    let interleaved = interleave_by_source(dedup_map.into_values().collect());
    SearchResponse {
        results: interleaved,
        statuses,
        providers_with_more: with_more,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn infers_formats_and_slugs() {
        assert_eq!(
            infer_format("/assets/sample.webp?x=1", "image/jpeg"),
            ("webp".into(), "image/webp".into())
        );
        assert_eq!(slugify_query("Lo-Fi Beats 2026!"), "lo-fi-beats-2026");
        assert_eq!(decode_html_entities("&quot;a &amp; b&quot;"), "\"a & b\"");
    }

    #[test]
    fn canonical_dedupe_strips_resize_and_tracking_params() {
        let a = canonical_dedupe_key("https://www.example.com/photo.jpg?w=400&utm_source=bing");
        let b = canonical_dedupe_key("https://example.com/photo.jpg?w=1600&quality=90");
        assert_eq!(a, b);
    }

    #[test]
    fn interleaves_round_robin_across_sources() {
        let make = |id: &str, src: &str, score: u32| MediaItem {
            id: id.into(),
            title: id.into(),
            source: src.into(),
            source_label: src.into(),
            source_page_url: String::new(),
            thumb_url: String::new(),
            full_url: format!("https://example.com/{id}.jpg"),
            width: 800,
            height: 600,
            extension: "jpg".into(),
            has_alpha_hint: false,
            license_hint: None,
            quality_score: score,
            cache_state: CacheState::Idle,
            cached_path: None,
            cache_error: None,
        };
        let mixed = interleave_by_source(vec![
            make("b1", "bing", 90),
            make("b2", "bing", 85),
            make("n1", "nasa", 88),
            make("n2", "nasa", 70),
        ]);
        assert_eq!(mixed[0].source, "bing");
        assert_eq!(mixed[1].source, "nasa");
        assert_eq!(mixed[2].source, "bing");
        assert_eq!(mixed[3].source, "nasa");
    }
}
