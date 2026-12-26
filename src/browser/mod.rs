pub mod cookies;
pub mod webview2;

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Structured, user-friendly browser error displayed inside the Browser view
/// whenever WebView2 fails to initialize, crashes, or fails to load a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserErrorInfo {
    pub title: String,
    pub detail: String,
    pub fatal: bool,
    pub url: Option<String>,
}

impl BrowserErrorInfo {
    pub fn new(title: impl Into<String>, detail: impl Into<String>, fatal: bool) -> Self {
        Self {
            title: title.into(),
            detail: detail.into(),
            fatal,
            url: None,
        }
    }

    pub fn with_url(mut self, url: Option<String>) -> Self {
        self.url = url;
        self
    }
}

/// Normalizes user input into a safe `http://` or `https://` URL (or Google Images search).
/// Blocks unsafe schemes (`javascript:`, `vbscript:`, `file:`, `data:`) from the omnibox.
pub fn normalize_url(raw: &str) -> String {
    normalize_url_with_engine(raw, crate::config::BrowserSearchEngine::GoogleImages, "https://www.google.com/imghp")
}

/// Normalizes user input using the configured search engine and home page URL.
pub fn normalize_url_with_engine(
    raw: &str,
    engine: crate::config::BrowserSearchEngine,
    home_url: &str,
) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        let h = home_url.trim();
        return if h.starts_with("http://") || h.starts_with("https://") {
            h.to_string()
        } else {
            "https://www.google.com/imghp".to_string()
        };
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return trimmed.to_string();
    }
    if lower.starts_with("javascript:")
        || lower.starts_with("vbscript:")
        || lower.starts_with("file:")
        || lower.starts_with("data:")
    {
        return "https://www.google.com/imghp".to_string();
    }
    if trimmed.contains('.') && !trimmed.contains(' ') {
        return format!("https://{trimmed}");
    }
    engine.search_url(trimmed)
}

/// Maps WebView2 `COREWEBVIEW2_WEB_ERROR_STATUS` integer values to friendly messages.
/// Returns `None` for benign cancellations, `about:blank`, or aborted sub-navigations.
pub fn friendly_web_error(status: i32, url: Option<&str>) -> Option<BrowserErrorInfo> {
    if let Some(u) = url {
        let low = u.trim().to_ascii_lowercase();
        if low.is_empty() || low == "about:blank" || is_blocked_tracker_url(u) {
            return None;
        }
    }
    let (title, detail) = match status {
        // COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED (14)
        // COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED (9) — frequent on SPA/popup redirects
        14 | 9 => return None,
        // CERTIFICATE_COMMON_NAME_IS_INCORRECT (1), EXPIRED (2), CLIENT_CERT (3), REVOKED (4), INVALID (5)
        1..=5 => (
            "Security certificate issue",
            "This site's HTTPS certificate couldn't be verified.",
        ),
        // SERVER_UNREACHABLE (6)
        6 => ("Site unreachable", "The server didn't respond. Try again shortly."),
        // TIMEOUT (7)
        7 => ("Request timed out", "The page took too long to load."),
        // ERROR_HTTP_INVALID_SERVER_RESPONSE (8)
        8 => ("Unexpected response", "The website sent an invalid response."),
        // CONNECTION_RESET (10)
        10 => ("Connection reset", "The site closed the connection unexpectedly."),
        // DISCONNECTED (11)
        11 => ("You're offline", "Check your internet connection and retry."),
        // CANNOT_CONNECT (12)
        12 => ("Can't connect", "Couldn't open a connection to this website."),
        // HOST_NAME_NOT_RESOLVED (13)
        13 => ("Address not found", "Double-check the URL or your connection."),
        // REDIRECT_FAILED (15)
        15 => ("Too many redirects", "This page kept redirecting without finishing."),
        // VALID_AUTHENTICATION_CREDENTIALS_REQUIRED (17) / PROXY (18)
        17 | 18 => ("Sign-in required", "This server asked for authentication."),
        // UNEXPECTED_ERROR (16) / UNKNOWN (0) / anything else
        _ => ("Couldn't load page", "Something went wrong while opening this site."),
    };
    Some(BrowserErrorInfo::new(title, detail, false).with_url(url.map(String::from)))
}

/// Maps WebView2 `COREWEBVIEW2_PROCESS_FAILED_KIND` values to friendly crash messages.
pub fn friendly_process_error(kind: i32) -> BrowserErrorInfo {
    match kind {
        // BROWSER_PROCESS_EXITED (0)
        0 => BrowserErrorInfo::new(
            "Browser restarted",
            "The browser engine closed unexpectedly.",
            true,
        ),
        // RENDER_PROCESS_UNRESPONSIVE (2)
        2 => BrowserErrorInfo::new(
            "Page isn't responding",
            "This tab froze under heavy load. Reload to recover.",
            false,
        ),
        // GPU_PROCESS_EXITED (4)
        4 => BrowserErrorInfo::new(
            "Display reset",
            "Graphics recovered automatically. Reload if visuals look off.",
            false,
        ),
        // RENDER_PROCESS_EXITED (1), FRAME_RENDER_PROCESS_EXITED (3), others
        _ => BrowserErrorInfo::new(
            "Tab crashed",
            "This page ran out of resources or crashed.",
            false,
        ),
    }
}

/// Converts raw WebView2 initialization errors into user-friendly text.
pub fn friendly_init_error(raw: &str) -> BrowserErrorInfo {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("not found")
        || lower.contains("0x80070002")
        || lower.contains("unavailable")
    {
        BrowserErrorInfo::new(
            "WebView2 Runtime missing",
            "Install Microsoft Edge WebView2 to use the embedded browser.",
            true,
        )
    } else if lower.contains("in use") || lower.contains("0x800700aa") || lower.contains("access") {
        BrowserErrorInfo::new(
            "Browser profile busy",
            "Close any other instance and click Restart.",
            true,
        )
    } else {
        BrowserErrorInfo::new(
            "Browser couldn't start",
            "Click Restart to try starting the browser again.",
            true,
        )
    }
}

/// Tracks recent renderer crashes so auto-recovery never enters an infinite reload loop.
#[derive(Debug)]
pub struct CrashGuard {
    timestamps: VecDeque<Instant>,
    max_restarts: usize,
    window: Duration,
}

impl CrashGuard {
    pub fn new(max_restarts: usize, window: Duration) -> Self {
        Self {
            timestamps: VecDeque::new(),
            max_restarts,
            window,
        }
    }

    pub fn allow_auto_recover(&mut self, now: Instant) -> bool {
        while let Some(&front) = self.timestamps.front() {
            if now.saturating_duration_since(front) > self.window {
                self.timestamps.pop_front();
            } else {
                break;
            }
        }
        if self.timestamps.len() >= self.max_restarts {
            return false;
        }
        self.timestamps.push_back(now);
        true
    }

    pub fn reset(&mut self) {
        self.timestamps.clear();
    }
}

impl Default for CrashGuard {
    fn default() -> Self {
        Self::new(3, Duration::from_secs(30))
    }
}

const AD_TRACKER_HOSTS: &[&str] = &[
    "doubleclick.net",
    "googlesyndication.com",
    "googleadservices.com",
    "googletagmanager.com",
    "google-analytics.com",
    "adservice.google.com",
    "pagead2.googlesyndication.com",
    "taboola.com",
    "outbrain.com",
    "criteo.com",
    "criteo.net",
    "adnxs.com",
    "pubmatic.com",
    "rubiconproject.com",
    "openx.net",
    "scorecardresearch.com",
    "hotjar.com",
    "clarity.ms",
    "mixpanel.com",
    "amplitude.com",
    "quantserve.com",
    "popads.net",
    "popcash.net",
    "propellerads.com",
    "mgid.com",
    "revcontent.com",
    "amazon-adsystem.com",
    "media.net",
    "adsrvr.org",
];

/// Returns true for popup URLs that require a real browser popup window
/// (e.g., OAuth/SSO sign-in flows or blank script-controlled popups preserving `window.opener`).
pub fn should_allow_native_popup(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return true;
    }
    let low = trimmed.to_ascii_lowercase();
    if low == "about:blank" {
        return true;
    }
    if !(low.starts_with("http://") || low.starts_with("https://")) {
        return false;
    }
    let auth_hints = [
        "accounts.google.",
        "login.microsoftonline.",
        "login.live.",
        "appleid.apple.",
        "github.com/login",
        "facebook.com/dialog",
        "facebook.com/login",
        "/oauth",
        "/signin",
        "/sign-in",
        "/sso/",
        "/auth/",
        "auth.",
    ];
    auth_hints.iter().any(|h| low.contains(h))
}

/// Extracts the normalized hostname used for favicon caching (e.g. `"www.pexels.com"`).
pub fn favicon_domain(url: &str) -> Option<String> {
    let parsed = reqwest::Url::parse(url.trim()).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let host = parsed.host_str()?.trim().to_ascii_lowercase();
    if host.is_empty() || host == "localhost" {
        return None;
    }
    Some(host)
}

/// Candidate URLs for fetching a crisp site favicon (prefers high-DPI PNG service, falls back to `/favicon.ico`).
pub fn favicon_urls(host: &str) -> Vec<String> {
    let enc = urlencoding::encode(host);
    vec![
        format!("https://www.google.com/s2/favicons?domain={enc}&sz=64"),
        format!("https://icons.duckduckgo.com/ip3/{enc}.ico"),
        format!("https://{host}/favicon.ico"),
    ]
}

/// Sanitizes a hostname into a safe filename stem for disk caching.
pub fn favicon_cache_key(host: &str) -> String {
    host.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '.' { c } else { '_' })
        .collect()
}

/// Zero-allocation host extractor + suffix match for WebView2 request filtering.
pub fn is_blocked_tracker_url(url: &str) -> bool {
    let bytes = url.as_bytes();
    let Some(scheme_pos) = url.find("://") else {
        return false;
    };
    let rest = &url[scheme_pos + 3..];
    let host_end = rest
        .find(['/', '?', '#', ':'])
        .unwrap_or(rest.len());
    let mut host = &rest[..host_end];
    // Strip optional userinfo (`user:pass@host`)
    if let Some(at) = host.rfind('@') {
        host = &host[at + 1..];
    }
    if host.is_empty() || bytes.len() < 8 {
        return false;
    }
    AD_TRACKER_HOSTS.iter().any(|bad| {
        if host.len() == bad.len() {
            host.eq_ignore_ascii_case(bad)
        } else if host.len() > bad.len() {
            let prefix_len = host.len() - bad.len();
            host.as_bytes()[prefix_len - 1] == b'.'
                && host[prefix_len..].eq_ignore_ascii_case(bad)
        } else {
            false
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_urls_and_queries() {
        assert_eq!(normalize_url(""), "https://www.google.com/imghp");
        assert_eq!(normalize_url("pexels.com"), "https://pexels.com");
        assert_eq!(normalize_url("https://example.com/a"), "https://example.com/a");
        assert_eq!(
            normalize_url("film grain overlay"),
            "https://www.google.com/search?tbm=isch&q=film%20grain%20overlay"
        );
        assert_eq!(
            normalize_url("javascript:alert(1)"),
            "https://www.google.com/imghp"
        );
        assert_eq!(
            normalize_url("file:///C:/Windows/System32"),
            "https://www.google.com/imghp"
        );
    }

    #[test]
    fn maps_web_and_process_errors_friendly() {
        assert!(friendly_web_error(14, None).is_none()); // cancelled
        assert!(friendly_web_error(9, Some("https://example.com")).is_none()); // aborted redirect
        assert!(friendly_web_error(6, Some("about:blank")).is_none()); // blank popup
        assert!(friendly_web_error(6, Some("https://ads.doubleclick.net/x")).is_none());
        let dns = friendly_web_error(13, Some("https://bad.invalid")).unwrap();
        assert_eq!(dns.title, "Address not found");
        assert!(!dns.fatal);
        let offline = friendly_web_error(11, None).unwrap();
        assert_eq!(offline.title, "You're offline");
        let browser_dead = friendly_process_error(0);
        assert!(browser_dead.fatal);
        let hung = friendly_process_error(2);
        assert!(!hung.fatal);
        assert_eq!(hung.title, "Page isn't responding");
        let init_missing = friendly_init_error("ERROR_FILE_NOT_FOUND 0x80070002");
        assert!(init_missing.title.contains("WebView2"));
    }

    #[test]
    fn detects_native_oauth_and_blank_popups() {
        assert!(should_allow_native_popup(""));
        assert!(should_allow_native_popup("about:blank"));
        assert!(should_allow_native_popup("https://accounts.google.com/o/oauth2/auth"));
        assert!(should_allow_native_popup("https://example.com/oauth/authorize"));
        assert!(!should_allow_native_popup("https://unsplash.com/photos/abc"));
        assert!(!should_allow_native_popup("javascript:alert(1)"));
    }

    #[test]
    fn crash_guard_prevents_restart_loops() {
        let mut g = CrashGuard::new(3, Duration::from_secs(30));
        let t0 = Instant::now();
        assert!(g.allow_auto_recover(t0));
        assert!(g.allow_auto_recover(t0 + Duration::from_secs(1)));
        assert!(g.allow_auto_recover(t0 + Duration::from_secs(2)));
        assert!(!g.allow_auto_recover(t0 + Duration::from_secs(3)));
        assert!(g.allow_auto_recover(t0 + Duration::from_secs(35)));
    }

    #[test]
    fn tracker_matcher_handles_subdomains_and_avoids_false_positives() {
        assert!(is_blocked_tracker_url("https://ads.doubleclick.net/pixel.gif?id=1"));
        assert!(is_blocked_tracker_url("https://DOUBLECLICK.NET/x"));
        assert!(is_blocked_tracker_url("https://www.google-analytics.com/collect"));
        assert!(!is_blocked_tracker_url("https://notdoubleclick.net/img.png"));
        assert!(!is_blocked_tracker_url("https://unsplash.com/photos/doubleclick.net"));
        assert!(!is_blocked_tracker_url("https://images.pexels.com/photo.jpg"));
    }

    #[test]
    fn extracts_favicon_domain_and_candidates() {
        assert_eq!(
            favicon_domain("https://www.pexels.com/search/cats/"),
            Some("www.pexels.com".into())
        );
        assert_eq!(favicon_domain("about:blank"), None);
        assert_eq!(favicon_domain("javascript:void(0)"), None);
        let urls = favicon_urls("unsplash.com");
        assert!(urls.iter().any(|u| u.contains("s2/favicons")));
        assert!(urls.iter().any(|u| u.ends_with("/favicon.ico")));
        assert_eq!(favicon_cache_key("a.b:8080"), "a.b_8080");
    }
}
