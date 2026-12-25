use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::Semaphore;

use super::MediaItem;

const HEALTH_FILE: &str = "provider_health.json";
const SEARCH_CACHE_DIR: &str = "SearchCache";
const SEARCH_CACHE_TTL_SECS: u64 = 24 * 60 * 60;
const SEARCH_CACHE_MAX_BYTES: u64 = 25 * 1024 * 1024;
const SEARCH_CACHE_MAX_FILES: usize = 400;
const ROBOTS_TTL_SECS: u64 = 24 * 60 * 60;
const VQD_TTL_SECS: u64 = 30 * 60;

pub const APP_USER_AGENT: &str =
    "PPSidecar/0.3.0 (+https://github.com/theonlyasdk/PPSidecar)";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum HealthState {
    #[default]
    Idle,
    Ok,
    Empty,
    Throttled,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProviderHealth {
    pub state: HealthState,
    pub last_count: usize,
    pub cooldown_until_unix: u64,
    pub consecutive_throttles: u32,
    pub last_ok_unix: u64,
    pub message: Option<String>,
}

impl ProviderHealth {
    pub fn remaining_cooldown_secs(&self, now: u64) -> u64 {
        self.cooldown_until_unix.saturating_sub(now)
    }

    pub fn is_cooling_down(&self, now: u64) -> bool {
        self.cooldown_until_unix > now
    }
}

#[derive(Debug, Clone)]
pub struct FetchedText {
    pub status: u16,
    pub final_url: String,
    pub body: String,
}

#[derive(Debug, Clone)]
pub enum GuardError {
    Throttled {
        retry_after_secs: u64,
        reason: String,
    },
    Network(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CachedSearchEntry {
    saved_at_unix: u64,
    items: Vec<CachedMediaItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CachedMediaItem {
    id: String,
    title: String,
    source: String,
    source_label: String,
    source_page_url: String,
    thumb_url: String,
    full_url: String,
    width: u32,
    height: u32,
    extension: String,
    has_alpha_hint: bool,
    license_hint: Option<String>,
    quality_score: u32,
}

impl CachedMediaItem {
    fn from_media(m: &MediaItem) -> Self {
        Self {
            id: m.id.clone(),
            title: m.title.clone(),
            source: m.source.clone(),
            source_label: m.source_label.clone(),
            source_page_url: m.source_page_url.clone(),
            thumb_url: m.thumb_url.clone(),
            full_url: m.full_url.clone(),
            width: m.width,
            height: m.height,
            extension: m.extension.clone(),
            has_alpha_hint: m.has_alpha_hint,
            license_hint: m.license_hint.clone(),
            quality_score: m.quality_score,
        }
    }

    fn into_media(self) -> MediaItem {
        MediaItem {
            id: self.id,
            title: self.title,
            source: self.source,
            source_label: self.source_label,
            source_page_url: self.source_page_url,
            thumb_url: self.thumb_url,
            full_url: self.full_url,
            width: self.width,
            height: self.height,
            extension: self.extension,
            has_alpha_hint: self.has_alpha_hint,
            license_hint: self.license_hint,
            quality_score: self.quality_score,
            cache_state: super::CacheState::Idle,
            cached_path: None,
            cache_error: None,
        }
    }
}

#[derive(Debug, Clone, Default)]
struct RobotsRules {
    disallow: Vec<String>,
    allow: Vec<String>,
}

impl RobotsRules {
    fn parse(body: &str) -> Self {
        let mut rules = Self::default();
        let mut in_wildcard = false;
        let mut saw_rule_in_group = false;

        for raw_line in body.lines() {
            let line = raw_line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let Some((k, v)) = line.split_once(':') else {
                continue;
            };
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            if key == "user-agent" {
                if saw_rule_in_group {
                    in_wildcard = false;
                    saw_rule_in_group = false;
                }
                if val == "*" || val.eq_ignore_ascii_case("ppsidecar") {
                    in_wildcard = true;
                }
            } else if in_wildcard {
                saw_rule_in_group = true;
                if key == "disallow" && !val.is_empty() {
                    rules.disallow.push(val.to_string());
                } else if key == "allow" && !val.is_empty() {
                    rules.allow.push(val.to_string());
                }
            }
        }
        rules
    }

    fn is_allowed(&self, path_and_query: &str) -> bool {
        let path = if path_and_query.is_empty() {
            "/"
        } else {
            path_and_query
        };
        let mut best_allow = 0usize;
        for pat in &self.allow {
            if robots_pattern_matches(pat, path) {
                best_allow = best_allow.max(pat.len());
            }
        }
        let mut best_disallow = 0usize;
        for pat in &self.disallow {
            if robots_pattern_matches(pat, path) {
                best_disallow = best_disallow.max(pat.len());
            }
        }
        if best_disallow == 0 {
            return true;
        }
        best_allow >= best_disallow
    }
}

fn robots_pattern_matches(pattern: &str, path: &str) -> bool {
    let anchored_end = pattern.ends_with('$');
    let core = pattern.strip_suffix('$').unwrap_or(pattern);
    if !core.contains('*') {
        return if anchored_end {
            path == core
        } else {
            path.starts_with(core)
        };
    }
    let parts: Vec<&str> = core.split('*').collect();
    let mut pos = 0usize;
    for (idx, part) in parts.iter().enumerate() {
        if part.is_empty() {
            continue;
        }
        if idx == 0 {
            if !path[pos..].starts_with(part) {
                return false;
            }
            pos += part.len();
        } else if let Some(found) = path[pos..].find(part) {
            pos += found + part.len();
        } else {
            return false;
        }
    }
    if anchored_end {
        if let Some(last) = parts.last() {
            if !last.is_empty() && !path.ends_with(last) {
                return false;
            }
        }
    }
    true
}

#[derive(Default)]
struct GuardInner {
    health: HashMap<String, ProviderHealth>,
    host_last_req: HashMap<String, tokio::time::Instant>,
    host_sems: HashMap<String, Arc<Semaphore>>,
    vqd_cache: HashMap<String, (String, u64)>,
    robots_cache: HashMap<String, (RobotsRules, u64)>,
    mem_search_cache: HashMap<String, CachedSearchEntry>,
    rng_state: u64,
    daily_counts: HashMap<String, (String, u32)>,
}

pub struct RequestGuard {
    data_root: Option<PathBuf>,
    inner: Mutex<GuardInner>,
    thumb_sem: Arc<Semaphore>,
}

impl RequestGuard {
    pub fn new(data_root: PathBuf) -> Self {
        let health_path = data_root.join(HEALTH_FILE);
        let now = now_unix();
        let mut health: HashMap<String, ProviderHealth> = std::fs::read_to_string(&health_path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        // Clear expired cooldowns on load so stale pause states never linger.
        for h in health.values_mut() {
            if h.cooldown_until_unix <= now && h.state == HealthState::Throttled {
                h.cooldown_until_unix = 0;
                h.state = HealthState::Idle;
                h.message = None;
            }
        }
        Self {
            data_root: Some(data_root),
            inner: Mutex::new(GuardInner {
                health,
                rng_state: now_nanos() ^ 0x9e37_79b9_7f4a_7c15,
                ..Default::default()
            }),
            thumb_sem: Arc::new(Semaphore::new(6)),
        }
    }

    #[cfg(test)]
    pub fn in_memory() -> Self {
        Self {
            data_root: None,
            inner: Mutex::new(GuardInner {
                rng_state: now_nanos() ^ 0x9e37_79b9_7f4a_7c15,
                ..Default::default()
            }),
            thumb_sem: Arc::new(Semaphore::new(6)),
        }
    }

    pub fn thumb_semaphore(&self) -> Arc<Semaphore> {
        self.thumb_sem.clone()
    }

    pub fn health_snapshot(&self) -> HashMap<String, ProviderHealth> {
        self.inner
            .lock()
            .map(|g| g.health.clone())
            .unwrap_or_default()
    }

    pub fn provider_cooldown_remaining(&self, provider_id: &str) -> Option<(u64, String)> {
        let now = now_unix();
        let g = self.inner.lock().ok()?;
        let h = g.health.get(provider_id)?;
        if h.is_cooling_down(now) {
            Some((
                h.remaining_cooldown_secs(now),
                h.message
                    .clone()
                    .unwrap_or_else(|| "Paused due to rate limit".into()),
            ))
        } else {
            None
        }
    }

    pub fn reset_cooldown(&self, provider_id: &str) {
        let snap = {
            let Ok(mut g) = self.inner.lock() else {
                return;
            };
            if let Some(h) = g.health.get_mut(provider_id) {
                h.cooldown_until_unix = 0;
                h.consecutive_throttles = 0;
                if h.state == HealthState::Throttled || h.state == HealthState::Error {
                    h.state = HealthState::Idle;
                    h.message = None;
                }
            }
            g.health.clone()
        };
        self.persist_health(&snap);
    }

    pub fn reset_all_cooldowns(&self) {
        let snap = {
            let Ok(mut g) = self.inner.lock() else {
                return;
            };
            for h in g.health.values_mut() {
                h.cooldown_until_unix = 0;
                h.consecutive_throttles = 0;
                if h.state == HealthState::Throttled || h.state == HealthState::Error {
                    h.state = HealthState::Idle;
                    h.message = None;
                }
            }
            g.health.clone()
        };
        self.persist_health(&snap);
    }

    pub fn record_ok(&self, provider_id: &str, count: usize) {
        let now = now_unix();
        let snap = {
            let Ok(mut g) = self.inner.lock() else {
                return;
            };
            let entry = g.health.entry(provider_id.to_string()).or_default();
            entry.state = if count > 0 {
                HealthState::Ok
            } else {
                HealthState::Empty
            };
            entry.last_count = count;
            entry.cooldown_until_unix = 0;
            entry.consecutive_throttles = 0;
            entry.last_ok_unix = now;
            entry.message = None;
            g.health.clone()
        };
        self.persist_health(&snap);
    }

    pub fn record_error(&self, provider_id: &str, message: String) {
        let snap = {
            let Ok(mut g) = self.inner.lock() else {
                return;
            };
            let entry = g.health.entry(provider_id.to_string()).or_default();
            if entry.is_cooling_down(now_unix()) {
                return;
            }
            entry.state = HealthState::Error;
            entry.last_count = 0;
            entry.message = Some(message);
            g.health.clone()
        };
        self.persist_health(&snap);
    }

    pub fn record_throttle(
        &self,
        provider_id: &str,
        retry_after_secs: Option<u64>,
        hard_block: bool,
        reason: &str,
    ) -> u64 {
        let now = now_unix();
        let (wait_secs, snap) = {
            let Ok(mut g) = self.inner.lock() else {
                return 300;
            };
            let entry = g.health.entry(provider_id.to_string()).or_default();
            entry.consecutive_throttles = entry.consecutive_throttles.saturating_add(1);
            let escalated = match entry.consecutive_throttles {
                1 => 5 * 60,
                2 => 15 * 60,
                _ => 60 * 60,
            };
            let base = if hard_block {
                escalated.max(30 * 60)
            } else {
                escalated
            };
            let chosen = retry_after_secs
                .map(|r| r.clamp(30, 3600).max(if hard_block { 30 * 60 } else { 30 }))
                .unwrap_or(base);
            entry.state = HealthState::Throttled;
            entry.last_count = 0;
            entry.cooldown_until_unix = now.saturating_add(chosen);
            entry.message = Some(reason.to_string());
            (chosen, g.health.clone())
        };
        self.persist_health(&snap);
        wait_secs
    }

    fn persist_health(&self, snap: &HashMap<String, ProviderHealth>) {
        let Some(root) = &self.data_root else {
            return;
        };
        let path = root.join(HEALTH_FILE);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(snap) {
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, &json).is_ok() && std::fs::rename(&tmp, &path).is_err() {
                let _ = std::fs::write(&path, &json);
                let _ = std::fs::remove_file(&tmp);
            }
        }
    }

    fn jitter_ms(&self, max_jitter_ms: u64) -> u64 {
        if max_jitter_ms == 0 {
            return 0;
        }
        let Ok(mut g) = self.inner.lock() else {
            return 0;
        };
        let mut x = g.rng_state;
        x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
        g.rng_state = x;
        let mut z = x;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        z % max_jitter_ms
    }

    fn host_semaphore(&self, host: &str) -> Arc<Semaphore> {
        let Ok(mut g) = self.inner.lock() else {
            return Arc::new(Semaphore::new(1));
        };
        g.host_sems
            .entry(host.to_lowercase())
            .or_insert_with(|| Arc::new(Semaphore::new(1)))
            .clone()
    }

    /// Soft daily budget check for strict anonymous APIs (e.g., Openverse 200 req/day).
    pub fn check_daily_budget(&self, provider_id: &str, max_per_day: u32) -> bool {
        let day_key = format!("{}", now_unix() / 86_400);
        let Ok(mut g) = self.inner.lock() else {
            return true;
        };
        let entry = g
            .daily_counts
            .entry(provider_id.to_string())
            .or_insert_with(|| (day_key.clone(), 0));
        if entry.0 != day_key {
            *entry = (day_key, 0);
        }
        if entry.1 >= max_per_day {
            return false;
        }
        entry.1 += 1;
        true
    }

    pub fn get_cached_vqd(&self, query: &str) -> Option<String> {
        let key = query.trim().to_lowercase();
        let now = now_unix();
        let g = self.inner.lock().ok()?;
        let (vqd, exp) = g.vqd_cache.get(&key)?;
        if *exp > now { Some(vqd.clone()) } else { None }
    }

    pub fn put_cached_vqd(&self, query: &str, vqd: String) {
        let key = query.trim().to_lowercase();
        let exp = now_unix().saturating_add(VQD_TTL_SECS);
        if let Ok(mut g) = self.inner.lock() {
            if g.vqd_cache.len() > 200 {
                g.vqd_cache.retain(|_, (_, e)| *e > now_unix());
            }
            g.vqd_cache.insert(key, (vqd, exp));
        }
    }

    pub fn get_search_cache(&self, key: &str) -> Option<Vec<MediaItem>> {
        let now = now_unix();
        if let Ok(g) = self.inner.lock() {
            if let Some(entry) = g.mem_search_cache.get(key) {
                if now.saturating_sub(entry.saved_at_unix) < SEARCH_CACHE_TTL_SECS {
                    return Some(
                        entry
                            .items
                            .iter()
                            .cloned()
                            .map(CachedMediaItem::into_media)
                            .collect(),
                    );
                }
            }
        }
        let root = self.data_root.as_ref()?;
        let path = root.join(SEARCH_CACHE_DIR).join(format!("{key}.json"));
        let raw = std::fs::read_to_string(&path).ok()?;
        let entry: CachedSearchEntry = serde_json::from_str(&raw).ok()?;
        if now.saturating_sub(entry.saved_at_unix) >= SEARCH_CACHE_TTL_SECS {
            let _ = std::fs::remove_file(&path);
            return None;
        }
        if let Ok(mut g) = self.inner.lock() {
            if g.mem_search_cache.len() > 160 {
                g.mem_search_cache.clear();
            }
            g.mem_search_cache.insert(key.to_string(), entry.clone());
        }
        Some(
            entry
                .items
                .into_iter()
                .map(CachedMediaItem::into_media)
                .collect(),
        )
    }

    pub fn put_search_cache(&self, key: &str, items: &[MediaItem]) {
        if items.is_empty() {
            return;
        }
        let entry = CachedSearchEntry {
            saved_at_unix: now_unix(),
            items: items.iter().map(CachedMediaItem::from_media).collect(),
        };
        if let Ok(mut g) = self.inner.lock() {
            if g.mem_search_cache.len() > 160 {
                g.mem_search_cache.clear();
            }
            g.mem_search_cache.insert(key.to_string(), entry.clone());
        }
        let Some(root) = &self.data_root else {
            return;
        };
        let dir = root.join(SEARCH_CACHE_DIR);
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join(format!("{key}.json"));
        if let Ok(json) = serde_json::to_string(&entry) {
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, &json).is_ok() && std::fs::rename(&tmp, &path).is_err() {
                let _ = std::fs::write(&path, &json);
                let _ = std::fs::remove_file(&tmp);
            }
        }
        prune_search_cache(&dir);
    }

    pub fn clear_search_cache(&self) {
        if let Ok(mut g) = self.inner.lock() {
            g.mem_search_cache.clear();
            g.vqd_cache.clear();
        }
        if let Some(root) = &self.data_root {
            let dir = root.join(SEARCH_CACHE_DIR);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// Checks `robots.txt` for `<origin>` (cached 24h) before fetching a custom user webpage.
    pub async fn is_allowed_by_robots(&self, client: &Client, url: &reqwest::Url) -> bool {
        let Some(host) = url.host_str() else {
            return false;
        };
        let origin = match url.port() {
            Some(p) => format!("{}://{host}:{p}", url.scheme()),
            None => format!("{}://{host}", url.scheme()),
        };
        let now = now_unix();
        let cached = self
            .inner
            .lock()
            .ok()
            .and_then(|g| g.robots_cache.get(&origin).cloned())
            .filter(|(_, exp)| *exp > now)
            .map(|(rules, _)| rules);

        let rules = if let Some(r) = cached {
            r
        } else {
            let robots_url = format!("{origin}/robots.txt");
            let fetched = client
                .get(&robots_url)
                .header("User-Agent", APP_USER_AGENT)
                .timeout(Duration::from_secs(5))
                .send()
                .await;
            let parsed = match fetched {
                Ok(resp) if resp.status().is_success() => {
                    let text = resp.text().await.unwrap_or_default();
                    let limited: String = text.chars().take(128 * 1024).collect();
                    RobotsRules::parse(&limited)
                }
                _ => RobotsRules::default(),
            };
            if let Ok(mut g) = self.inner.lock() {
                if g.robots_cache.len() > 200 {
                    g.robots_cache.retain(|_, (_, exp)| *exp > now);
                }
                g.robots_cache
                    .insert(origin, (parsed.clone(), now.saturating_add(ROBOTS_TTL_SECS)));
            }
            parsed
        };

        let pq = match url.query() {
            Some(q) => format!("{}?{q}", url.path()),
            None => url.path().to_string(),
        };
        rules.is_allowed(&pq)
    }

    /// Polite, paced HTTP GET with cooldown check, per-host concurrency limit,
    /// jittered spacing, bounded body reading, and fail-fast challenge detection.
    #[allow(clippy::too_many_arguments)]
    pub async fn get_text(
        &self,
        client: &Client,
        provider_id: &str,
        url: &str,
        user_agent: &str,
        accept: &str,
        extra_headers: &[(&str, &str)],
        min_spacing: Duration,
        max_bytes: usize,
    ) -> Result<FetchedText, GuardError> {
        if let Some((secs, reason)) = self.provider_cooldown_remaining(provider_id) {
            return Err(GuardError::Throttled {
                retry_after_secs: secs,
                reason,
            });
        }

        let host = reqwest::Url::parse(url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_lowercase))
            .unwrap_or_else(|| provider_id.to_lowercase());

        let sem = self.host_semaphore(&host);
        let _permit = sem
            .acquire_owned()
            .await
            .map_err(|_| GuardError::Network("Request cancelled".into()))?;

        // Re-check cooldown after acquiring the per-host slot.
        if let Some((secs, reason)) = self.provider_cooldown_remaining(provider_id) {
            return Err(GuardError::Throttled {
                retry_after_secs: secs,
                reason,
            });
        }

        // Jittered per-host minimum spacing.
        let wait_for = {
            let jitter = Duration::from_millis(self.jitter_ms(320));
            let target_gap = min_spacing + jitter;
            let now_inst = tokio::time::Instant::now();
            let Ok(mut g) = self.inner.lock() else {
                return Err(GuardError::Network("Guard lock error".into()));
            };
            let wait = g
                .host_last_req
                .get(&host)
                .map(|last| target_gap.saturating_sub(now_inst.saturating_duration_since(*last)))
                .unwrap_or(Duration::ZERO);
            g.host_last_req.insert(host.clone(), now_inst + wait);
            wait
        };
        if !wait_for.is_zero() {
            tokio::time::sleep(wait_for).await;
        }

        // Retry at most once ONLY for transient network errors / 500 / 502 / 504.
        let mut last_err = String::new();
        for attempt in 0..2 {
            if attempt > 0 {
                let backoff = 450 + self.jitter_ms(400);
                tokio::time::sleep(Duration::from_millis(backoff)).await;
            }
            let mut req = client
                .get(url)
                .header("User-Agent", user_agent)
                .header("Accept", accept)
                .header("Accept-Language", "en-US,en;q=0.9")
                .timeout(Duration::from_secs(10));
            for (k, v) in extra_headers {
                req = req.header(*k, *v);
            }

            let resp = match req.send().await {
                Ok(r) => r,
                Err(e) => {
                    last_err = e.to_string();
                    continue;
                }
            };

            let status = resp.status().as_u16();
            let final_url = resp.url().to_string();
            let retry_after = resp
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(parse_retry_after);

            if matches!(status, 500 | 502 | 504) && attempt == 0 {
                last_err = format!("HTTP {status}");
                continue;
            }

            let mut buf = Vec::new();
            let mut r = resp;
            while let Some(chunk) = r.chunk().await.map_err(|e| GuardError::Network(e.to_string()))?
            {
                let remaining = max_bytes.saturating_sub(buf.len());
                if remaining == 0 {
                    break;
                }
                let take = chunk.len().min(remaining);
                buf.extend_from_slice(&chunk[..take]);
                if take < chunk.len() {
                    break;
                }
            }
            let body = String::from_utf8_lossy(&buf).into_owned();

            // Fail fast on 403 / 429 / 503 / challenge pages — never bypass or spin.
            if matches!(status, 429 | 503) {
                let reason = format!("HTTP {status} — rate-limited");
                let secs = self.record_throttle(provider_id, retry_after, false, &reason);
                return Err(GuardError::Throttled {
                    retry_after_secs: secs,
                    reason,
                });
            }
            if status == 403 || is_challenge(status, &body) {
                let reason = if status == 403 {
                    "HTTP 403 — blocked automated request".to_string()
                } else {
                    "Bot/verification challenge detected — paused".to_string()
                };
                let secs = self.record_throttle(provider_id, retry_after, true, &reason);
                return Err(GuardError::Throttled {
                    retry_after_secs: secs,
                    reason,
                });
            }

            return Ok(FetchedText {
                status,
                final_url,
                body,
            });
        }

        Err(GuardError::Network(last_err))
    }
}

pub fn is_challenge(status: u16, body: &str) -> bool {
    if matches!(status, 403 | 429 | 503) {
        return true;
    }
    let head: String = body.chars().take(6000).collect();
    let lower = head.to_lowercase();
    [
        "cf-challenge",
        "cf-mitigated",
        "captcha",
        "recaptcha",
        "hcaptcha",
        "turnstile",
        "verify you are human",
        "unusual traffic",
        "anomaly-modal",
        "datadome",
        "consent.google.com",
        "before you continue to google",
        "httpservice/retry/enablejs",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

/// Parses HTTP `Retry-After` as delta-seconds or RFC 1123 HTTP-date.
pub fn parse_retry_after(raw: &str) -> Option<u64> {
    let trimmed = raw.trim();
    if let Ok(secs) = trimmed.parse::<u64>() {
        return Some(secs);
    }
    parse_http_date_delta(trimmed)
}

fn parse_http_date_delta(s: &str) -> Option<u64> {
    // Minimal RFC 1123 parser: "Wed, 21 Oct 2015 07:28:00 GMT"
    let after_comma = s.split_once(',').map(|(_, r)| r.trim()).unwrap_or(s);
    let parts: Vec<&str> = after_comma.split_whitespace().collect();
    if parts.len() < 4 {
        return None;
    }
    let day: i64 = parts[0].parse().ok()?;
    let month: i64 = match parts[1].to_ascii_lowercase().as_str() {
        "jan" => 1,
        "feb" => 2,
        "mar" => 3,
        "apr" => 4,
        "may" => 5,
        "jun" => 6,
        "jul" => 7,
        "aug" => 8,
        "sep" => 9,
        "oct" => 10,
        "nov" => 11,
        "dec" => 12,
        _ => return None,
    };
    let year: i64 = parts[2].parse().ok()?;
    let hms: Vec<&str> = parts[3].split(':').collect();
    if hms.len() != 3 {
        return None;
    }
    let hour: i64 = hms[0].parse().ok()?;
    let min: i64 = hms[1].parse().ok()?;
    let sec: i64 = hms[2].parse().ok()?;
    let days = days_from_civil(year, month, day);
    let target = (days * 86_400 + hour * 3600 + min * 60 + sec).max(0) as u64;
    let now = now_unix();
    Some(target.saturating_sub(now))
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    // Howard Hinnant's civil-from-days inverse
    let y = y - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn format_cooldown(secs: u64) -> String {
    if secs >= 3600 {
        format!("{}h {}m", secs / 3600, (secs % 3600) / 60)
    } else if secs >= 60 {
        format!("{}m", secs.div_ceil(60))
    } else {
        format!("{secs}s")
    }
}

fn prune_search_cache(dir: &Path) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
    let mut total = 0u64;
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()) != Some("json") {
            continue;
        }
        if let Ok(meta) = e.metadata() {
            let len = meta.len();
            let modified = meta.modified().unwrap_or(UNIX_EPOCH);
            total = total.saturating_add(len);
            entries.push((p, len, modified));
        }
    }
    if total <= SEARCH_CACHE_MAX_BYTES && entries.len() <= SEARCH_CACHE_MAX_FILES {
        return;
    }
    entries.sort_by_key(|(_, _, t)| *t);
    let mut remaining_count = entries.len();
    for (p, len, _) in entries {
        if total <= SEARCH_CACHE_MAX_BYTES && remaining_count <= SEARCH_CACHE_MAX_FILES {
            break;
        }
        if std::fs::remove_file(&p).is_ok() {
            total = total.saturating_sub(len);
            remaining_count = remaining_count.saturating_sub(1);
        }
    }
}

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn now_nanos() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_retry_after_seconds_and_http_date() {
        assert_eq!(parse_retry_after("120"), Some(120));
        assert_eq!(parse_retry_after(" 45 "), Some(45));
        assert!(parse_retry_after("invalid").is_none());
        assert!(parse_retry_after("Wed, 01 Jan 2020 00:00:00 GMT").is_some());
    }

    #[test]
    fn escalating_cooldown_and_reset_work() {
        let g = RequestGuard::in_memory();
        let c1 = g.record_throttle("bing", None, false, "HTTP 429");
        assert_eq!(c1, 300);
        assert!(g.provider_cooldown_remaining("bing").is_some());

        let c2 = g.record_throttle("bing", None, false, "HTTP 429");
        assert_eq!(c2, 900);

        let c3 = g.record_throttle("bing", None, true, "CAPTCHA");
        assert_eq!(c3, 3600);

        g.reset_cooldown("bing");
        assert!(g.provider_cooldown_remaining("bing").is_none());
    }

    #[test]
    fn detects_challenges_and_parses_robots() {
        assert!(is_challenge(429, "too many requests"));
        assert!(is_challenge(200, "<html>Please verify you are human</html>"));
        assert!(is_challenge(200, "<script src='turnstile/v0'></script>"));
        assert!(!is_challenge(200, "<html><body><img src='/a.jpg'></body></html>"));

        let rules = RobotsRules::parse(
            "User-agent: *\nDisallow: /private/\nDisallow: /secret$\nAllow: /private/public/\n",
        );
        assert!(rules.is_allowed("/gallery/index.html"));
        assert!(!rules.is_allowed("/private/photo.jpg"));
        assert!(rules.is_allowed("/private/public/ok.jpg"));
        assert!(!rules.is_allowed("/secret"));
        assert!(rules.is_allowed("/secret-open"));
    }

    #[test]
    fn search_cache_round_trips_in_temp_dir() {
        let dir = std::env::temp_dir().join(format!("ppsidecar_scache_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let g = RequestGuard::new(dir.clone());
        let item = MediaItem {
            id: "t1".into(),
            title: "Test".into(),
            source: "nasa".into(),
            source_label: "NASA".into(),
            source_page_url: "https://images.nasa.gov/1".into(),
            thumb_url: "https://images.nasa.gov/1t.jpg".into(),
            full_url: "https://images.nasa.gov/1.jpg".into(),
            width: 800,
            height: 600,
            extension: "jpg".into(),
            has_alpha_hint: false,
            license_hint: Some("Public Domain".into()),
            quality_score: 65,
            cache_state: super::super::CacheState::Idle,
            cached_path: None,
            cache_error: None,
        };
        g.put_search_cache("abc123", &[item]);
        let g2 = RequestGuard::new(dir.clone());
        let loaded = g2.get_search_cache("abc123").expect("cache hit");
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].id, "t1");
        g2.clear_search_cache();
        assert!(g2.get_search_cache("abc123").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
