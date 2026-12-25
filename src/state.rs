use crate::browser;
use crate::browser::cookies::{DetectedBrowser, ImportedCookie};
use crate::browser::webview2::{BrowserEvent, WebView2Host};
use crate::cache::{self, CacheRequest, CacheStats, ImportQueueItem};
use crate::config::{
    self, AppConfig, BrowserBookmark, CustomPageSource, DockMode, FavouritesDisplay, MediaViewMode,
    PinnedTab, SearchMode,
};
use crate::favorites::{self, FavoritesStore};
use crate::notes::{self, NotesStore};
use crate::platform::bridge;
use crate::platform::docking::{DockRuntime, EDGE_OVERHANG, MIN_EXPANDED_WIDTH};
use crate::platform::tray::TrayHandles;
use crate::platform::updater::{self, UpdateInfo};
use crate::platform::win32;
use crate::providers::guard::{ProviderHealth, RequestGuard};
use crate::providers::{self, CacheState, MediaItem, ProviderStatus, custom_page};
use rune::{AnimationControl, AppHandle, Image, ImageCache, PointerPress, TextEdit, Tx, Waker};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Sources,
    Browser,
    Storage,
    About,
}

impl SettingsTab {
    pub fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Sources => "Sources",
            Self::Browser => "Browser",
            Self::Storage => "Storage",
            Self::About => "About",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Home,
    Media,
    Notes,
    Browser,
    Settings(SettingsTab),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteViewMode {
    Edit,
    Split,
    Preview,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortMode {
    Smart,
    Resolution,
}

impl SortMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Smart => "Smart",
            Self::Resolution => "Resolution",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AspectFilter {
    Any,
    Ratio16x9,
    Ratio9x16,
    Ratio1x1,
}

impl AspectFilter {
    pub fn label(self) -> &'static str {
        match self {
            Self::Any => "Any",
            Self::Ratio16x9 => "16:9",
            Self::Ratio9x16 => "9:16",
            Self::Ratio1x1 => "1:1",
        }
    }

    pub fn matches(self, item: &MediaItem) -> bool {
        if self == Self::Any {
            return true;
        }
        // Keep items whose dimensions are still being sniffed from downloaded headers.
        if item.width == 0 || item.height == 0 {
            return true;
        }
        let ratio = (item.width as f64) / (item.height as f64);
        let target = match self {
            Self::Any => return true,
            Self::Ratio16x9 => 16.0 / 9.0,
            Self::Ratio9x16 => 9.0 / 16.0,
            Self::Ratio1x1 => 1.0,
        };
        (ratio / target).ln().abs() < 0.24
    }
}

pub fn dock_to_u8(m: DockMode) -> u8 {
    match m {
        DockMode::Off => 0,
        DockMode::Left => 1,
        DockMode::Right => 2,
    }
}

pub fn u8_to_dock(v: u8) -> DockMode {
    match v {
        1 => DockMode::Left,
        2 => DockMode::Right,
        _ => DockMode::Off,
    }
}

pub struct SharedRuntime {
    pub exiting: Arc<AtomicBool>,
    pub auto_hide_premiere: Arc<AtomicBool>,
    pub hide_to_tray: Arc<AtomicBool>,
    pub manual_override: Arc<AtomicBool>,
    pub dock_mode: Arc<AtomicU8>,
    pub auto_collapse: Arc<AtomicBool>,
    pub collapsed: Arc<AtomicBool>,
    pub panel_busy: Arc<AtomicBool>,
    pub dragging: Arc<AtomicBool>,
    pub expanded_width: Arc<AtomicI32>,
    pub browser_auto_import: Arc<AtomicBool>,
    pub browser_adblock: Arc<AtomicBool>,
    pub premiere_open: Arc<AtomicBool>,
    pub dock_attached: Arc<AtomicBool>,
    pub has_edge_overhang: Arc<AtomicBool>,
    pub watcher_active: Arc<AtomicBool>,
    pub host_label: Arc<Mutex<&'static str>>,
    pub override_root: Arc<Mutex<Option<String>>>,
    pub dock_rt: Arc<Mutex<DockRuntime>>,
}

impl SharedRuntime {
    pub fn from_config(cfg: &AppConfig) -> Self {
        let override_opt = cfg.override_root_opt().map(String::from);
        Self {
            exiting: Arc::new(AtomicBool::new(false)),
            auto_hide_premiere: Arc::new(AtomicBool::new(cfg.auto_hide_premiere)),
            hide_to_tray: Arc::new(AtomicBool::new(cfg.hide_to_tray)),
            manual_override: Arc::new(AtomicBool::new(true)),
            dock_mode: Arc::new(AtomicU8::new(dock_to_u8(cfg.dock_mode))),
            auto_collapse: Arc::new(AtomicBool::new(cfg.auto_collapse)),
            collapsed: Arc::new(AtomicBool::new(false)),
            panel_busy: Arc::new(AtomicBool::new(false)),
            dragging: Arc::new(AtomicBool::new(false)),
            expanded_width: Arc::new(AtomicI32::new(
                cfg.expanded_width
                    .clamp(MIN_EXPANDED_WIDTH, crate::platform::docking::MAX_EXPANDED_WIDTH),
            )),
            browser_auto_import: Arc::new(AtomicBool::new(cfg.browser_auto_import)),
            browser_adblock: Arc::new(AtomicBool::new(cfg.browser_adblock)),
            premiere_open: Arc::new(AtomicBool::new(false)),
            dock_attached: Arc::new(AtomicBool::new(false)),
            has_edge_overhang: Arc::new(AtomicBool::new(false)),
            watcher_active: Arc::new(AtomicBool::new(false)),
            host_label: Arc::new(Mutex::new("Premiere Pro")),
            override_root: Arc::new(Mutex::new(override_opt)),
            dock_rt: Arc::new(Mutex::new(DockRuntime::default())),
        }
    }
}

pub struct AppState {
    pub config: AppConfig,
    pub route: Route,
    pub search_mode: SearchMode,
    pub home_query: TextEdit,
    pub media_query: TextEdit,
    pub browser_url: TextEdit,
    pub override_root_edit: TextEdit,
    pub settings_search: TextEdit,

    pub sort_mode: SortMode,
    pub aspect_filter: AspectFilter,
    pub alpha_only: bool,

    pub searching: bool,
    pub loading_more: bool,
    pub has_more: bool,
    pub search_page: u32,
    pub search_seq: u64,
    pub last_searched_query: String,
    pub search_empty_notice: Option<String>,
    pub thumb_fetch_limit: usize,
    pub results: Vec<MediaItem>,
    pub statuses: Vec<ProviderStatus>,
    pub provider_health: HashMap<String, ProviderHealth>,
    pub selected_id: Option<String>,
    pub active_search_task: Option<tokio::task::AbortHandle>,
    pub active_followup_tasks: Vec<tokio::task::AbortHandle>,
    pub active_thumb_tasks: Vec<tokio::task::AbortHandle>,
    pub request_guard: Arc<RequestGuard>,

    pub custom_page_url_edit: TextEdit,
    pub custom_page_label_edit: TextEdit,
    pub custom_page_error: Option<String>,
    pub api_key_edits: HashMap<String, TextEdit>,

    pub thumbs: HashMap<String, Image>,
    pub thumb_anims: HashMap<String, AnimationControl>,
    pub thumb_loading: HashSet<String>,
    pub thumb_failed: HashSet<String>,
    pub image_cache: Option<ImageCache>,

    pub hovered_card_id: Option<String>,
    pub cached_flash: HashMap<String, Instant>,
    pub lightbox_id: Option<String>,
    pub lightbox_image: Option<Image>,
    pub lightbox_loading: bool,
    pub lightbox_zoom: f32,
    pub lightbox_pan: (f32, f32),
    pub lightbox_pan_start: Option<(f32, f32)>,
    pub lightbox_file_size: Option<u64>,
    pub shimmer_phase: f32,

    pub home_search_focused: bool,
    pub media_search_focused: bool,
    pub browser_url_focused: bool,
    pub hovered_ac_item: Option<String>,
    pub ac_list_hovered: bool,
    pub settings_rail_drag_start: Option<f32>,
    pub nav_drag: Option<(PinnedTab, usize, Vec<PinnedTab>)>,
    pub nav_hold: Option<(PinnedTab, Instant)>,
    pub nav_lifted: Option<PinnedTab>,
    pub home_mode_drag_origin: Option<SearchMode>,
    pub shortcut_recording: bool,
    pub bm_ctx_menu: Option<(Option<usize>, PointerPress)>,
    pub show_new_pack_input: bool,

    pub cache_stats_images: CacheStats,
    pub cache_stats_gifs: CacheStats,

    pub browser_current_url: String,
    pub browser_downloads: Vec<ImportQueueItem>,
    pub browser_error: Option<String>,

    pub detected_browsers: Vec<DetectedBrowser>,
    pub selected_browser_id: Option<String>,
    pub cookie_import_busy: bool,
    pub cookie_status: Option<String>,
    pub pending_cookies: Vec<ImportedCookie>,

    pub premiere_installed: bool,
    pub premiere_open: bool,
    pub host_label: &'static str,
    pub dock_attached: bool,
    pub has_edge_overhang: bool,
    pub bridge_installed: bool,
    pub bridge_version: Option<String>,
    pub dismiss_ppro_warning: bool,
    pub dismiss_bridge_offer: bool,

    pub favorites: FavoritesStore,
    pub show_saved: bool,
    pub active_pack_filter: Option<String>,
    pub new_pack_name: TextEdit,

    pub notes: NotesStore,
    pub note_title_edit: TextEdit,
    pub note_body_edit: TextEdit,
    pub note_view_mode: NoteViewMode,
    pub note_ctx_menu: Option<(String, PointerPress)>,
    pub note_delete_confirm: Option<(String, String)>,

    pub palette_open: bool,
    pub palette_query: TextEdit,
    pub palette_selected: usize,

    pub update_available: Option<UpdateInfo>,
    pub update_checking: bool,
    pub update_downloading: bool,
    pub dismiss_update_banner: bool,

    pub toast: Option<(String, bool, Instant)>,
    pub run_at_startup: bool,
    pub collapsed_ui: bool,
    pub open_overlay: Option<String>,
    pub pin_ctx_menu: Option<(Option<PinnedTab>, PointerPress)>,
    pub sidebar_open: bool,
    pub persist_config: bool,

    pub browser_rect_px: Cell<(i32, i32, i32, i32)>,

    pub shared: Arc<SharedRuntime>,
    pub tray: Option<Arc<Mutex<TrayHandles>>>,
    pub webview: WebView2Host,
    pub http: reqwest::Client,
    pub tokio_rt: Arc<tokio::runtime::Runtime>,
    pub app_handle: Option<AppHandle<AppState>>,
    pub waker: Option<Waker>,
}

impl AppState {
    pub fn new(
        config: AppConfig,
        shared: Arc<SharedRuntime>,
        http: reqwest::Client,
        tokio_rt: Arc<tokio::runtime::Runtime>,
    ) -> Self {
        let default_root = cache::app_data_root(None).to_string_lossy().to_string();
        let initial_root = if config.override_root.trim().is_empty() {
            default_root
        } else {
            config.override_root.clone()
        };
        let override_edit = TextEdit::new(initial_root);
        let browser_initial = "https://www.google.com/imghp";
        let webview = WebView2Host::new(
            shared.browser_auto_import.clone(),
            shared.browser_adblock.clone(),
            shared.override_root.clone(),
            http.clone(),
            tokio_rt.handle().clone(),
        );
        let premiere_installed = win32::is_any_host_installed();
        let host_found = win32::find_host_window();
        let premiere_open = host_found.is_some();
        let host_label = host_found.map(|(h, _)| h.label()).unwrap_or("Premiere Pro");
        if let Ok(mut g) = shared.host_label.lock() {
            *g = host_label;
        }
        shared.premiere_open.store(premiere_open, Ordering::Relaxed);
        let bridge_installed = bridge::is_bridge_installed();
        let bridge_version = bridge::installed_bridge_version();
        let favorites = favorites::load(config.override_root_opt());
        let notes = notes::load(config.override_root_opt());
        let (init_nt, init_nb) = notes
            .active()
            .map(|n| (n.title.clone(), n.body.clone()))
            .unwrap_or_default();
        let detected_browsers = browser::cookies::detect_browsers();
        let selected_browser_id = detected_browsers.first().map(|b| b.id.clone());
        let data_root = cache::app_data_root(config.override_root_opt());
        let request_guard = Arc::new(RequestGuard::new(data_root));
        let provider_health = request_guard.health_snapshot();
        let mut api_key_edits = HashMap::new();
        for def in providers::PROVIDER_DEFS.iter().filter(|d| d.requires_key) {
            let val = config
                .provider_api_keys
                .get(def.id)
                .cloned()
                .unwrap_or_default();
            api_key_edits.insert(def.id.to_string(), TextEdit::new(val));
        }
        Self {
            config,
            route: Route::Home,
            search_mode: SearchMode::Images,
            home_query: TextEdit::new(""),
            media_query: TextEdit::new(""),
            browser_url: TextEdit::new(browser_initial),
            override_root_edit: override_edit,
            settings_search: TextEdit::new(""),
            sort_mode: SortMode::Smart,
            aspect_filter: AspectFilter::Any,
            alpha_only: false,
            searching: false,
            loading_more: false,
            has_more: false,
            search_page: 0,
            search_seq: 0,
            last_searched_query: String::new(),
            search_empty_notice: None,
            thumb_fetch_limit: 200,
            results: Vec::new(),
            statuses: Vec::new(),
            provider_health,
            selected_id: None,
            active_search_task: None,
            active_followup_tasks: Vec::new(),
            active_thumb_tasks: Vec::new(),
            request_guard,
            custom_page_url_edit: TextEdit::new(""),
            custom_page_label_edit: TextEdit::new(""),
            custom_page_error: None,
            api_key_edits,
            thumbs: HashMap::new(),
            thumb_anims: HashMap::new(),
            thumb_loading: HashSet::new(),
            thumb_failed: HashSet::new(),
            image_cache: None,
            hovered_card_id: None,
            cached_flash: HashMap::new(),
            lightbox_id: None,
            lightbox_image: None,
            lightbox_loading: false,
            lightbox_zoom: 1.0,
            lightbox_pan: (0.0, 0.0),
            lightbox_pan_start: None,
            lightbox_file_size: None,
            shimmer_phase: 0.0,
            home_search_focused: false,
            media_search_focused: false,
            browser_url_focused: false,
            hovered_ac_item: None,
            ac_list_hovered: false,
            settings_rail_drag_start: None,
            nav_drag: None,
            nav_hold: None,
            nav_lifted: None,
            home_mode_drag_origin: None,
            shortcut_recording: false,
            bm_ctx_menu: None,
            show_new_pack_input: false,
            cache_stats_images: CacheStats::default(),
            cache_stats_gifs: CacheStats::default(),
            browser_current_url: browser_initial.into(),
            browser_downloads: Vec::new(),
            browser_error: None,
            detected_browsers,
            selected_browser_id,
            cookie_import_busy: false,
            cookie_status: None,
            pending_cookies: Vec::new(),
            premiere_installed,
            premiere_open,
            host_label,
            dock_attached: false,
            has_edge_overhang: false,
            bridge_installed,
            bridge_version,
            dismiss_ppro_warning: false,
            dismiss_bridge_offer: false,
            favorites,
            show_saved: false,
            active_pack_filter: None,
            new_pack_name: TextEdit::new(""),
            notes,
            note_title_edit: TextEdit::new(init_nt),
            note_body_edit: TextEdit::new(init_nb),
            note_view_mode: NoteViewMode::Edit,
            note_ctx_menu: None,
            note_delete_confirm: None,
            palette_open: false,
            palette_query: TextEdit::new(""),
            palette_selected: 0,
            update_available: None,
            update_checking: false,
            update_downloading: false,
            dismiss_update_banner: false,
            toast: None,
            run_at_startup: win32::get_run_at_startup(),
            collapsed_ui: false,
            open_overlay: None,
            pin_ctx_menu: None,
            sidebar_open: false,
            persist_config: true,
            browser_rect_px: Cell::new((0, 0, 520, 600)),
            shared,
            tray: None,
            webview,
            http,
            tokio_rt,
            app_handle: None,
            waker: None,
        }
    }

    #[cfg(test)]
    pub fn for_headless_test() -> Self {
        let cfg = AppConfig::default();
        let shared = Arc::new(SharedRuntime::from_config(&cfg));
        let http = reqwest::Client::builder().build().expect("http client");
        let rt = Arc::new(tokio::runtime::Runtime::new().expect("tokio runtime"));
        let mut st = Self::new(cfg, shared, http, rt);
        st.persist_config = false;
        st.request_guard = Arc::new(RequestGuard::in_memory());
        st.provider_health.clear();
        st.premiere_installed = true;
        st.bridge_installed = true;
        st.premiere_open = false;
        st.dock_attached = false;
        st
    }

    pub fn show_toast(&mut self, msg: impl Into<String>, is_error: bool) {
        self.toast = Some((msg.into(), is_error, Instant::now()));
    }

    pub fn save_config(&self) {
        if self.persist_config {
            config::save(&self.config);
        }
    }

    pub fn navigate(&mut self, route: Route, tx: &mut Tx) {
        self.open_overlay = None;
        self.pin_ctx_menu = None;
        self.route = route;
        match route {
            Route::Settings(SettingsTab::Sources) => {
                self.provider_health = self.request_guard.health_snapshot();
            }
            Route::Settings(SettingsTab::Storage) => {
                self.bridge_installed = bridge::is_bridge_installed();
                self.bridge_version = bridge::installed_bridge_version();
                self.refresh_cache_stats();
            }
            Route::Settings(SettingsTab::Browser) => {
                self.refresh_detected_browsers();
            }
            Route::Browser => {
                self.sync_webview(true);
            }
            _ => {}
        }
        if route != Route::Browser {
            self.sync_webview(false);
        }
        let focused_in_browser = route == Route::Browser;
        self.shared
            .panel_busy
            .store(focused_in_browser, Ordering::Relaxed);
        tx.instant();
    }

    pub fn set_search_mode(&mut self, mode: SearchMode) {
        if self.search_mode == mode {
            return;
        }
        self.cancel_active_media_tasks();
        self.search_mode = mode;
        self.selected_id = None;
        self.search_empty_notice = None;
        if self.route == Route::Media && !self.media_query.text.trim().is_empty() {
            self.results.clear();
            self.statuses.clear();
            self.thumbs.clear();
            self.thumb_anims.clear();
            self.thumb_loading.clear();
            self.thumb_failed.clear();
            self.lightbox_id = None;
            self.lightbox_image = None;
            self.start_search();
        }
    }

    pub fn cancel_active_media_tasks(&mut self) {
        if let Some(h) = self.active_search_task.take() {
            h.abort();
        }
        for h in self.active_followup_tasks.drain(..) {
            h.abort();
        }
        for h in self.active_thumb_tasks.drain(..) {
            h.abort();
        }
        self.loading_more = false;
    }

    pub fn webview_should_be_visible(&self) -> bool {
        // Do not blank the entire embedded browser on transient toasts.
        self.route == Route::Browser
            && !self.collapsed_ui
            && self.open_overlay.is_none()
            && self.pin_ctx_menu.is_none()
            && self.bm_ctx_menu.is_none()
            && !self.browser_url_focused
            && self.lightbox_id.is_none()
            && !self.palette_open
    }

    pub fn set_ui_scale(&mut self, scale: f32) {
        let clamped = if scale.is_finite() {
            scale.clamp(0.75, 1.5)
        } else {
            1.0
        };
        self.config.ui_scale = clamped;
        self.save_config();
        self.sync_webview(self.route == Route::Browser);
    }

    pub fn sync_webview(&mut self, should_show: bool) {
        let visible = should_show && self.webview_should_be_visible();
        if visible {
            if let Some(hwnd) = win32::find_self_window() {
                let url = browser::normalize_url(&self.browser_url.text);
                self.webview.ensure_init(hwnd, &url);
            }
        }
        let rect = self.browser_rect_px.get();
        self.webview.set_bounds_and_visible(rect, visible);
    }

    pub fn navigate_browser(&mut self) {
        let normalized = browser::normalize_url(&self.browser_url.text);
        self.browser_url = TextEdit::new(normalized.clone());
        self.browser_current_url = normalized.clone();
        self.browser_url_focused = false;
        self.browser_error = None;
        self.config.push_browser_history(&normalized);
        self.save_config();
        if let Some(hwnd) = win32::find_self_window() {
            self.webview.ensure_init(hwnd, &normalized);
        }
        self.webview.navigate(&normalized);
        self.sync_webview(self.route == Route::Browser);
    }

    pub fn remove_recent_query(&mut self, query: &str) {
        let mode = self.search_mode;
        self.config.remove_recent(mode, query);
        self.save_config();
    }

    pub fn toggle_bookmarks_bar(&mut self) {
        self.config.show_bookmarks_bar = !self.config.show_bookmarks_bar;
        self.save_config();
        self.sync_webview(self.route == Route::Browser);
    }

    pub fn browser_url_suggestions(&self, query: &str) -> Vec<(String, String, bool)> {
        let q = query.trim().to_lowercase();
        let mut out: Vec<(String, String, bool)> = Vec::new();
        for bm in &self.config.bookmarks {
            if q.is_empty()
                || bm.title.to_lowercase().contains(&q)
                || bm.url.to_lowercase().contains(&q)
            {
                out.push((bm.title.clone(), bm.url.clone(), true));
            }
        }
        for url in &self.config.browser_history {
            if out.iter().any(|(_, u, _)| u.eq_ignore_ascii_case(url)) {
                continue;
            }
            if q.is_empty() || url.to_lowercase().contains(&q) {
                out.push((url.clone(), url.clone(), false));
            }
        }
        out.truncate(7);
        out
    }

    pub fn copy_to_clipboard(&mut self, text: &str, msg: &str) {
        use std::io::Write;
        use std::process::{Command, Stdio};
        #[cfg(windows)]
        use std::os::windows::process::CommandExt;
        let mut cmd = Command::new("clip");
        cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        if let Ok(mut child) = cmd.spawn() {
            if let Some(mut stdin) = child.stdin.take() {
                if stdin.write_all(text.as_bytes()).is_ok() {
                    drop(stdin);
                    let _ = child.wait();
                    self.show_toast(msg, false);
                    return;
                }
            }
        }
        self.show_toast("Could not copy to clipboard", true);
    }

    pub fn submit_home_search(&mut self, tx: &mut Tx) {
        let q = self.home_query.text.trim().to_string();
        if q.is_empty() {
            self.navigate(Route::Media, tx);
            return;
        }
        self.media_query = TextEdit::new(q);
        self.navigate(Route::Media, tx);
        self.start_search();
    }

    pub fn start_search(&mut self) {
        let q = self.media_query.text.trim().to_string();
        if q.is_empty() {
            return;
        }
        self.cancel_active_media_tasks();
        self.search_seq = self.search_seq.wrapping_add(1);
        let seq = self.search_seq;
        let mode = self.search_mode;
        let override_root = self.config.override_root_opt().map(String::from);

        self.searching = true;
        self.loading_more = false;
        self.has_more = false;
        self.search_page = 0;
        self.thumb_fetch_limit = 200;
        self.last_searched_query = q.clone();
        self.search_empty_notice = None;
        self.selected_id = None;
        self.thumbs.clear();
        self.thumb_anims.clear();
        self.thumb_loading.clear();
        self.thumb_failed.clear();
        self.lightbox_id = None;
        self.lightbox_image = None;
        self.home_search_focused = false;
        self.media_search_focused = false;

        let Some(handle) = self.app_handle.clone() else {
            return;
        };
        let http = self.http.clone();
        let guard = self.request_guard.clone();

        // Direct public URL paste -> one-shot extraction (no keyword filtering, no login walls).
        if custom_page::is_direct_url(&q) {
            let jh = self.tokio_rt.spawn(async move {
                let res = custom_page::extract_from_page(
                    &http,
                    &guard,
                    "custom_direct",
                    "Web Page",
                    &q,
                    None,
                    true,
                )
                .await;
                let (mut items, notice) = match res {
                    Ok(list) => {
                        let msg = if list.is_empty() {
                            Some("No usable images found on this public page.".into())
                        } else {
                            None
                        };
                        (list, msg)
                    }
                    Err(e) => (vec![], Some(e)),
                };
                if !items.is_empty() {
                    let urls: Vec<String> = items.iter().map(|it| it.full_url.clone()).collect();
                    let cached_map =
                        cache::lookup_many(mode.sub_module(), &urls, override_root.as_deref()).await;
                    for item in &mut items {
                        if let Some(path) = cached_map.get(&item.full_url) {
                            item.cache_state = CacheState::Cached;
                            item.cached_path = Some(path.clone());
                        }
                    }
                }
                handle.update_if(move |s, tx| {
                    if s.search_seq != seq {
                        return false;
                    }
                    s.searching = false;
                    s.active_search_task = None;
                    s.has_more = false;
                    s.results = items;
                    s.statuses.clear();
                    s.search_empty_notice = notice;
                    s.prefetch_visible_thumbs_and_cache();
                    tx.instant();
                    true
                });
            });
            self.active_search_task = Some(jh.abort_handle());
            return;
        }

        let enabled = self.config.enabled_list(mode);
        let api_keys = self.config.provider_api_keys.clone();
        let custom_pages = self.config.custom_pages.clone();
        let search_depth = self.config.search_depth.clamp(1, 3);
        self.config.push_recent(mode, &q);
        self.save_config();

        let alpha_only = self.alpha_only;
        let rt_handle = self.tokio_rt.handle().clone();
        let jh = self.tokio_rt.spawn(async move {
            let mut resp = providers::search_page(
                &http,
                &guard,
                &q,
                mode,
                &enabled,
                &api_keys,
                &custom_pages,
                0,
                alpha_only,
            )
            .await;
            let urls: Vec<String> = resp.results.iter().map(|it| it.full_url.clone()).collect();
            let cached_map =
                cache::lookup_many(mode.sub_module(), &urls, override_root.as_deref()).await;
            for item in &mut resp.results {
                if let Some(path) = cached_map.get(&item.full_url) {
                    item.cache_state = CacheState::Cached;
                    item.cached_path = Some(path.clone());
                }
            }
            let health_snap = guard.health_snapshot();
            let more_ids = resp.providers_with_more.clone();
            let can_load_more = !more_ids.is_empty();
            let handle_for_followups = handle.clone();
            handle.update_if(move |s, tx| {
                if s.search_seq != seq {
                    return false;
                }
                s.searching = false;
                s.active_search_task = None;
                s.has_more = can_load_more;
                s.results = resp.results;
                s.statuses = resp.statuses;
                s.provider_health = health_snap;
                s.prefetch_visible_thumbs_and_cache();

                // Progressive, non-bursty deeper pages (pages 1..search_depth)
                if search_depth > 1 && !more_ids.is_empty() {
                    let next_limit = search_depth.saturating_sub(1);
                    let mut eligible = more_ids;
                    for page_idx in 1..=next_limit {
                        let ids_for_page = eligible.clone();
                        let http_f = s.http.clone();
                        let guard_f = s.request_guard.clone();
                        let q_f = q.clone();
                        let keys_f = api_keys.clone();
                        let root_f = override_root.clone();
                        let h_f = handle_for_followups.clone();
                        let delay_ms = 650u64.saturating_mul(page_idx as u64);
                        let fj = rt_handle.spawn(async move {
                            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                            let mut fresp = providers::search_page(
                                &http_f,
                                &guard_f,
                                &q_f,
                                mode,
                                &ids_for_page,
                                &keys_f,
                                &[],
                                page_idx,
                                alpha_only,
                            )
                            .await;
                            if fresp.results.is_empty() {
                                return;
                            }
                            let furls: Vec<String> =
                                fresp.results.iter().map(|it| it.full_url.clone()).collect();
                            let cmap =
                                cache::lookup_many(mode.sub_module(), &furls, root_f.as_deref())
                                    .await;
                            for item in &mut fresp.results {
                                if let Some(path) = cmap.get(&item.full_url) {
                                    item.cache_state = CacheState::Cached;
                                    item.cached_path = Some(path.clone());
                                }
                            }
                            let fhealth = guard_f.health_snapshot();
                            let still_more = !fresp.providers_with_more.is_empty();
                            h_f.update_if(move |st, _| {
                                if st.search_seq != seq {
                                    return false;
                                }
                                st.search_page = st.search_page.max(page_idx);
                                st.provider_health = fhealth;
                                st.merge_new_results(fresp.results);
                                st.has_more = still_more || st.has_more;
                                st.prefetch_visible_thumbs_and_cache();
                                true
                            });
                        });
                        s.active_followup_tasks.push(fj.abort_handle());
                        // Narrow eligible list to providers allowed past `page_idx`.
                        eligible.retain(|pid| {
                            providers::provider_def(pid)
                                .map(|d| page_idx + 1 < d.max_auto_pages)
                                .unwrap_or(false)
                        });
                        if eligible.is_empty() {
                            break;
                        }
                    }
                }

                tx.instant();
                true
            });
        });
        self.active_search_task = Some(jh.abort_handle());
    }

    pub fn merge_new_results(&mut self, incoming: Vec<MediaItem>) -> usize {
        let mut existing: HashSet<String> = self
            .results
            .iter()
            .map(|it| providers::canonical_dedupe_key(&it.full_url))
            .collect();
        let mut added = 0usize;
        for it in incoming {
            let key = providers::canonical_dedupe_key(&it.full_url);
            if existing.insert(key) {
                self.results.push(it);
                added += 1;
            }
        }
        added
    }

    pub fn load_more_results(&mut self) {
        if self.searching || self.loading_more || !self.has_more {
            return;
        }
        let q = self.last_searched_query.trim().to_string();
        if q.is_empty() || custom_page::is_direct_url(&q) {
            return;
        }
        let next_page = self.search_page.saturating_add(1);
        let seq = self.search_seq;
        let mode = self.search_mode;
        let enabled = self.config.enabled_list(mode);
        let api_keys = self.config.provider_api_keys.clone();
        let override_root = self.config.override_root_opt().map(String::from);
        let Some(handle) = self.app_handle.clone() else {
            return;
        };
        self.loading_more = true;
        self.thumb_fetch_limit = self.thumb_fetch_limit.saturating_add(120).min(480);
        let http = self.http.clone();
        let guard = self.request_guard.clone();
        let alpha_only = self.alpha_only;
        let jh = self.tokio_rt.spawn(async move {
            let mut resp = providers::search_page(
                &http,
                &guard,
                &q,
                mode,
                &enabled,
                &api_keys,
                &[],
                next_page,
                alpha_only,
            )
            .await;
            let urls: Vec<String> = resp.results.iter().map(|it| it.full_url.clone()).collect();
            let cached_map =
                cache::lookup_many(mode.sub_module(), &urls, override_root.as_deref()).await;
            for item in &mut resp.results {
                if let Some(path) = cached_map.get(&item.full_url) {
                    item.cache_state = CacheState::Cached;
                    item.cached_path = Some(path.clone());
                }
            }
            let health_snap = guard.health_snapshot();
            handle.update_if(move |s, _| {
                if s.search_seq != seq {
                    return false;
                }
                s.loading_more = false;
                s.active_search_task = None;
                s.search_page = next_page;
                s.provider_health = health_snap;
                let added = s.merge_new_results(resp.results);
                s.has_more = added > 0 && !resp.providers_with_more.is_empty();
                if added > 0 {
                    s.prefetch_visible_thumbs_and_cache();
                }
                true
            });
        });
        self.active_search_task = Some(jh.abort_handle());
    }

    pub fn prefetch_visible_thumbs_and_cache(&mut self) {
        let Some(handle) = self.app_handle.clone() else {
            return;
        };
        if self.image_cache.is_none() {
            if let Some(w) = &self.waker {
                self.image_cache = Some(ImageCache::new(w.clone()));
            }
        }
        let seq = self.search_seq;
        let max_fetch = self.results.len().min(self.thumb_fetch_limit);
        let to_load: Vec<(String, String, bool)> = self
            .results
            .iter()
            .take(max_fetch)
            .filter(|it| {
                !self.thumbs.contains_key(&it.id)
                    && !self.thumb_loading.contains(&it.id)
                    && !self.thumb_failed.contains(&it.id)
            })
            .map(|it| {
                let is_gif = it.extension.eq_ignore_ascii_case("gif");
                (it.id.clone(), it.thumb_url.clone(), is_gif)
            })
            .collect();

        let thumb_sem = self.request_guard.thumb_semaphore();
        for (id, thumb_url, is_gif) in to_load {
            self.thumb_loading.insert(id.clone());
            let http = self.http.clone();
            let h = handle.clone();
            let sem = thumb_sem.clone();
            let jh = self.tokio_rt.spawn(async move {
                let _permit = sem.acquire_owned().await;
                let res = cache::fetch_image_bytes(&http, &thumb_url, 8 * 1024 * 1024).await;
                h.update_if(move |s, _| {
                    if s.search_seq != seq {
                        return false;
                    }
                    s.thumb_loading.remove(&id);
                    match res {
                        Ok((bytes, _, _)) => {
                            if cache::sniff_real_image(&bytes).is_none() {
                                s.thumb_failed.insert(id);
                                return true;
                            }
                            // Backfill missing dimensions (e.g. Tenor/Giphy GIFs) from real header bytes.
                            if let Some((dw, dh)) = cache::sniff_image_dimensions(&bytes) {
                                if let Some(item) = s.results.iter_mut().find(|it| it.id == id) {
                                    if item.width == 0 || item.height == 0 {
                                        item.width = dw;
                                        item.height = dh;
                                    }
                                }
                            }
                            if let Some(ic) = &s.image_cache {
                                let arc_bytes: Arc<[u8]> = bytes.into();
                                let img = if is_gif {
                                    ic.load(arc_bytes)
                                } else {
                                    ic.load_scaled(arc_bytes, 220.0, 2.0)
                                };
                                let ctrl = AnimationControl::new();
                                if s.hovered_card_id.as_deref() != Some(id.as_str()) {
                                    ctrl.pause();
                                }
                                s.thumb_anims.insert(id.clone(), ctrl);
                                s.thumbs.insert(id, img);
                                return true;
                            }
                            false
                        }
                        Err(_) => {
                            s.thumb_failed.insert(id);
                            true
                        }
                    }
                });
            });
            self.active_thumb_tasks.push(jh.abort_handle());
        }
    }

    pub fn set_card_hovered(&mut self, item_id: &str, hovered: bool) {
        if hovered {
            self.hovered_card_id = Some(item_id.to_string());
            if let Some(ctrl) = self.thumb_anims.get(item_id) {
                ctrl.play();
            }
        } else {
            if self.hovered_card_id.as_deref() == Some(item_id) {
                self.hovered_card_id = None;
            }
            if let Some(ctrl) = self.thumb_anims.get(item_id) {
                ctrl.pause();
            }
        }
    }

    pub fn open_lightbox(&mut self, item_id: &str, tx: &mut Tx) {
        let Some(item) = self.results.iter().find(|it| it.id == item_id).cloned() else {
            return;
        };
        self.selected_id = Some(item_id.to_string());
        self.lightbox_id = Some(item_id.to_string());
        self.lightbox_image = self.thumbs.get(item_id).cloned();
        self.lightbox_loading = true;
        self.lightbox_zoom = 1.0;
        self.lightbox_pan = (0.0, 0.0);
        self.lightbox_pan_start = None;
        self.lightbox_file_size = item
            .cached_path
            .as_deref()
            .and_then(|p| std::fs::metadata(p).ok())
            .map(|m| m.len());
        // Hero spring launch from the exact source element key (Bento or Cards).
        let source_key = if self.config.media_view_mode == MediaViewMode::Bento {
            format!("bento-{item_id}")
        } else {
            format!("thumb-{item_id}")
        };
        tx.launch(source_key, "lightbox-img");
        tx.animated();

        // Also ensure full-res image/GIF is loaded for crisp lightbox viewing.
        let Some(handle) = self.app_handle.clone() else {
            self.lightbox_loading = false;
            return;
        };
        let http = self.http.clone();
        let full_url = item.full_url.clone();
        let id_owned = item_id.to_string();
        let cached_path = item.cached_path.clone();
        self.tokio_rt.spawn(async move {
            let bytes_res = if let Some(p) = cached_path {
                tokio::fs::read(&p)
                    .await
                    .ok()
                    .filter(|b| cache::sniff_real_image(b).is_some())
            } else {
                None
            };
            let fetched = match bytes_res {
                Some(b) => Ok(b),
                None => cache::fetch_image_bytes(&http, &full_url, 16 * 1024 * 1024)
                    .await
                    .map(|(b, _, _)| b),
            };
            handle.update_if(move |s, _| {
                if s.lightbox_id.as_deref() != Some(id_owned.as_str()) {
                    return false;
                }
                s.lightbox_loading = false;
                if let Ok(bytes) = fetched {
                    if cache::sniff_real_image(&bytes).is_some() {
                        s.lightbox_file_size = Some(bytes.len() as u64);
                        if let Some(ic) = &s.image_cache {
                            let arc_bytes: Arc<[u8]> = bytes.into();
                            s.lightbox_image = Some(ic.load(arc_bytes));
                            return true;
                        }
                    }
                }
                false
            });
        });
    }

    pub fn close_lightbox(&mut self, tx: &mut Tx) {
        self.lightbox_id = None;
        self.lightbox_image = None;
        self.lightbox_loading = false;
        self.lightbox_zoom = 1.0;
        self.lightbox_pan = (0.0, 0.0);
        self.lightbox_pan_start = None;
        self.lightbox_file_size = None;
        tx.animated();
    }

    pub fn set_show_menu_button(&mut self, show: bool) {
        self.config.show_menu_button = show;
        self.save_config();
    }

    pub fn set_settings_rail_width(&mut self, width: f32) {
        let clamped = width.clamp(108.0, 280.0);
        if (self.config.settings_rail_width - clamped).abs() > 0.25 {
            self.config.settings_rail_width = clamped;
            self.save_config();
        }
    }

    pub fn recent_suggestions(&self, query: &str) -> Vec<String> {
        let q = query.trim().to_lowercase();
        self.config
            .recent_for(self.search_mode)
            .iter()
            .filter(|r| q.is_empty() || r.to_lowercase().contains(&q))
            .filter(|r| r.to_lowercase() != q)
            .cloned()
            .collect()
    }

    pub fn ensure_item_cached(&mut self, item_id: &str) {
        let Some(idx) = self.results.iter().position(|it| it.id == item_id) else {
            return;
        };
        if matches!(
            self.results[idx].cache_state,
            CacheState::Cached | CacheState::Downloading
        ) {
            return;
        }
        self.results[idx].cache_state = CacheState::Downloading;
        self.results[idx].cache_error = None;
        let item = self.results[idx].clone();
        let req = CacheRequest {
            sub_module: self.search_mode.sub_module().into(),
            url: item.full_url,
            thumb_url: Some(item.thumb_url),
            title: item.title,
            width: item.width,
            height: item.height,
            source: item.source,
            query: self.last_searched_query.clone(),
            override_root: self.config.override_root_opt().map(String::from),
            max_cache_bytes: self.config.max_cache_mb.saturating_mul(1024 * 1024),
        };

        let Some(handle) = self.app_handle.clone() else {
            return;
        };
        let http = self.http.clone();
        let id_owned = item_id.to_string();
        self.tokio_rt.spawn(async move {
            let res = cache::ensure_cached(&http, req).await;
            handle.update_if(move |s, _| {
                let Some(it) = s.results.iter_mut().find(|x| x.id == id_owned) else {
                    return false;
                };
                match res {
                    Ok(ok) => {
                        it.cache_state = CacheState::Cached;
                        it.cached_path = Some(ok.local_path);
                        it.cache_error = None;
                        s.cached_flash.insert(id_owned.clone(), Instant::now());
                        s.show_toast(format!("Cached {}", ok.file_name), false);
                    }
                    Err(e) => {
                        it.cache_state = CacheState::Error;
                        it.cache_error = Some(e.clone());
                        s.show_toast(format!("Cache failed: {e}"), true);
                    }
                }
                true
            });
        });
    }

    pub fn filtered_results(&self) -> Vec<&MediaItem> {
        let mut items: Vec<&MediaItem> = self
            .results
            .iter()
            .filter(|it| {
                // Hide entries whose thumbnail failed to fetch or failed image validation/decode.
                if self.thumb_failed.contains(&it.id) {
                    return false;
                }
                if self.alpha_only && !it.has_alpha_hint {
                    return false;
                }
                self.aspect_filter.matches(it)
            })
            .collect();

        match self.sort_mode {
            // Preserve the interleaved cross-source ordering produced by `providers::search_page`.
            SortMode::Smart => {}
            SortMode::Resolution => {
                items.sort_by(|a, b| {
                    let pa = (a.width as u64) * (a.height as u64);
                    let pb = (b.width as u64) * (b.height as u64);
                    pb.cmp(&pa)
                });
            }
        }
        items
    }

    pub fn set_search_depth(&mut self, depth: u32) {
        self.config.search_depth = depth.clamp(1, 3);
        self.save_config();
    }

    pub fn reset_provider_cooldown(&mut self, id: &str) {
        self.request_guard.reset_cooldown(id);
        self.provider_health = self.request_guard.health_snapshot();
    }

    pub fn reset_all_cooldowns(&mut self) {
        self.request_guard.reset_all_cooldowns();
        self.provider_health = self.request_guard.health_snapshot();
        self.show_toast("Cleared source cooldowns", false);
    }

    pub fn clear_search_cache(&mut self) {
        self.request_guard.clear_search_cache();
        self.show_toast("Cleared search cache", false);
    }

    pub fn apply_provider_api_key(&mut self, id: &str) {
        if let Some(edit) = self.api_key_edits.get(id) {
            let trimmed = edit.text.trim().to_string();
            if trimmed.is_empty() {
                self.config.provider_api_keys.remove(id);
            } else {
                self.config
                    .provider_api_keys
                    .insert(id.to_string(), trimmed);
            }
            self.save_config();
        }
    }

    pub fn add_custom_page(&mut self) {
        let raw_url = self.custom_page_url_edit.text.trim().to_string();
        let parsed = match custom_page::validate_public_url(&raw_url) {
            Ok(u) => u,
            Err(e) => {
                self.custom_page_error = Some(e);
                return;
            }
        };
        let normalized = parsed.to_string();
        if self
            .config
            .custom_pages
            .iter()
            .any(|p| p.url.eq_ignore_ascii_case(&normalized))
        {
            self.custom_page_error = Some("That web page is already added".into());
            return;
        }
        let raw_label = self.custom_page_label_edit.text.trim();
        let label = if raw_label.is_empty() {
            custom_page::default_label_for_url(&parsed)
        } else {
            raw_label.to_string()
        };
        let id = providers::fnv1a_hex(&normalized);
        self.config.custom_pages.push(CustomPageSource {
            id,
            label,
            url: normalized,
            enabled: true,
            match_all: false,
        });
        self.custom_page_url_edit = TextEdit::new("");
        self.custom_page_label_edit = TextEdit::new("");
        self.custom_page_error = None;
        self.save_config();
        self.show_toast("Added public web page", false);
    }

    pub fn remove_custom_page(&mut self, id: &str) {
        let cid = format!("custom_{id}");
        self.config.custom_pages.retain(|p| p.id != id);
        self.request_guard.reset_cooldown(&cid);
        self.provider_health = self.request_guard.health_snapshot();
        self.save_config();
    }

    pub fn toggle_custom_page(&mut self, id: &str) {
        if let Some(p) = self.config.custom_pages.iter_mut().find(|p| p.id == id) {
            p.enabled = !p.enabled;
            self.save_config();
        }
    }

    pub fn toggle_custom_page_match_all(&mut self, id: &str) {
        if let Some(p) = self.config.custom_pages.iter_mut().find(|p| p.id == id) {
            p.match_all = !p.match_all;
            self.save_config();
        }
    }

    pub fn refresh_cache_stats(&mut self) {
        let Some(handle) = self.app_handle.clone() else {
            return;
        };
        let override_root = self.config.override_root_opt().map(String::from);
        self.tokio_rt.spawn(async move {
            let imgs = cache::stats("ImageGetter", override_root.as_deref()).await;
            let gifs = cache::stats("GifFinder", override_root.as_deref()).await;
            handle.update_if(move |s, _| {
                s.cache_stats_images = imgs;
                s.cache_stats_gifs = gifs;
                true
            });
        });
    }

    pub fn clear_all_caches(&mut self) {
        let Some(handle) = self.app_handle.clone() else {
            return;
        };
        let override_root = self.config.override_root_opt().map(String::from);
        self.tokio_rt.spawn(async move {
            let r1 = cache::clear("ImageGetter", override_root.as_deref()).await;
            let r2 = cache::clear("GifFinder", override_root.as_deref()).await;
            let r3 = cache::clear("BrowserDrops", override_root.as_deref()).await;
            let imgs = cache::stats("ImageGetter", override_root.as_deref()).await;
            let gifs = cache::stats("GifFinder", override_root.as_deref()).await;
            handle.update_if(move |s, _| {
                s.cache_stats_images = imgs;
                s.cache_stats_gifs = gifs;
                for it in &mut s.results {
                    it.cache_state = CacheState::Idle;
                    it.cached_path = None;
                }
                if r1.is_ok() && r2.is_ok() && r3.is_ok() {
                    s.show_toast("Cleared PPSidecar caches", false);
                } else {
                    s.show_toast("Failed to clear some cache entries", true);
                }
                true
            });
        });
    }

    pub fn set_dock_mode(&mut self, mode: DockMode) {
        self.config.dock_mode = mode;
        self.shared.dock_mode.store(dock_to_u8(mode), Ordering::Relaxed);
        if let Ok(mut g) = self.shared.dock_rt.lock() {
            g.last_rect = None;
            g.leave_since = None;
        }
        if mode == DockMode::Off {
            self.dock_attached = false;
            self.has_edge_overhang = false;
            self.shared.dock_attached.store(false, Ordering::Relaxed);
            self.shared.has_edge_overhang.store(false, Ordering::Relaxed);
            self.set_collapsed(false);
        }
        if let Some(tray) = &self.tray {
            if let Ok(g) = tray.lock() {
                g.sync_dock(mode);
            }
        }
        if let Some(handle) = &self.app_handle {
            let min_w = if mode == DockMode::Off {
                MIN_EXPANDED_WIDTH as f32
            } else {
                (MIN_EXPANDED_WIDTH + EDGE_OVERHANG) as f32
            };
            handle.update(move |_, tx| {
                tx.set_window_size_limits(Some((min_w, 320.0)), None);
            });
        }
        self.save_config();
        self.sync_webview(self.route == Route::Browser);
    }

    pub fn set_auto_collapse(&mut self, enabled: bool) {
        self.config.auto_collapse = enabled;
        self.shared.auto_collapse.store(enabled, Ordering::Relaxed);
        if !enabled {
            self.set_collapsed(false);
        }
        if let Some(tray) = &self.tray {
            if let Ok(g) = tray.lock() {
                g.sync_collapse(enabled);
            }
        }
        self.save_config();
    }

    pub fn set_collapsed(&mut self, collapsed: bool) {
        self.collapsed_ui = collapsed;
        self.shared.collapsed.store(collapsed, Ordering::Relaxed);
        if let Ok(mut g) = self.shared.dock_rt.lock() {
            g.last_rect = None;
            if !collapsed {
                g.leave_since = None;
            }
        }
        self.sync_webview(!collapsed && self.route == Route::Browser);
    }

    pub fn set_pinned(&mut self, pinned: bool) {
        self.config.always_on_top = pinned;
        if let Some(hwnd) = win32::find_self_window() {
            win32::set_always_on_top(hwnd, pinned);
        }
        if let Some(tray) = &self.tray {
            if let Ok(g) = tray.lock() {
                g.sync_pin(pinned);
            }
        }
        self.save_config();
    }

    pub fn set_auto_hide_premiere(&mut self, enabled: bool) {
        self.config.auto_hide_premiere = enabled;
        self.shared
            .auto_hide_premiere
            .store(enabled, Ordering::Relaxed);
        if !enabled {
            if let Some(hwnd) = win32::find_self_window() {
                win32::set_window_visible(hwnd, true);
            }
        }
        if let Some(tray) = &self.tray {
            if let Ok(g) = tray.lock() {
                g.sync_autohide(enabled);
            }
        }
        self.save_config();
    }

    pub fn set_hide_to_tray(&mut self, enabled: bool) {
        self.config.hide_to_tray = enabled;
        self.shared.hide_to_tray.store(enabled, Ordering::Relaxed);
        if let Some(tray) = &self.tray {
            if let Ok(g) = tray.lock() {
                g.sync_hide_to_tray(enabled);
            }
        }
        self.save_config();
    }

    pub fn toggle_run_at_startup(&mut self) {
        let next = !self.run_at_startup;
        match win32::set_run_at_startup(next) {
            Ok(()) => {
                self.run_at_startup = win32::get_run_at_startup();
                self.show_toast(
                    if self.run_at_startup {
                        "Open at Windows startup enabled"
                    } else {
                        "Open at Windows startup disabled"
                    },
                    false,
                );
            }
            Err(e) => {
                self.run_at_startup = win32::get_run_at_startup();
                self.show_toast(e, true);
            }
        }
        if let Some(tray) = &self.tray {
            if let Ok(g) = tray.lock() {
                g.sync_startup(self.run_at_startup);
            }
        }
    }

    pub fn set_browser_auto_import(&mut self, enabled: bool) {
        self.config.browser_auto_import = enabled;
        self.shared
            .browser_auto_import
            .store(enabled, Ordering::Relaxed);
        self.save_config();
    }

    pub fn set_max_cache_mb(&mut self, mb: u64) {
        let clamped = mb.clamp(50, 10_240);
        self.config.max_cache_mb = clamped;
        self.save_config();
        let Some(handle) = self.app_handle.clone() else {
            return;
        };
        let override_root = self.config.override_root_opt().map(String::from);
        let max_bytes = clamped.saturating_mul(1024 * 1024);
        self.tokio_rt.spawn(async move {
            cache::prune_lru("ImageGetter", override_root.as_deref(), max_bytes).await;
            cache::prune_lru("GifFinder", override_root.as_deref(), max_bytes).await;
            cache::prune_lru("BrowserDrops", override_root.as_deref(), max_bytes).await;
            let imgs = cache::stats("ImageGetter", override_root.as_deref()).await;
            let gifs = cache::stats("GifFinder", override_root.as_deref()).await;
            handle.update_if(move |s, _| {
                s.cache_stats_images = imgs;
                s.cache_stats_gifs = gifs;
                true
            });
        });
    }

    pub fn apply_override_root_autosave(&mut self) {
        let raw = self.override_root_edit.text.trim().to_string();
        let default_root = cache::app_data_root(None).to_string_lossy().to_string();
        let persisted = if raw.is_empty() || raw.eq_ignore_ascii_case(&default_root) {
            String::new()
        } else {
            raw
        };
        if self.config.override_root == persisted {
            return;
        }
        self.config.override_root = persisted.clone();
        if let Ok(mut g) = self.shared.override_root.lock() {
            *g = if persisted.is_empty() {
                None
            } else {
                Some(persisted)
            };
        }
        self.save_config();
        self.refresh_cache_stats();
    }

    pub fn set_pinned_tab(&mut self, tab: PinnedTab, pinned: bool) {
        self.config.set_tab_pinned(tab, pinned);
        self.save_config();
    }

    pub fn toggle_pinned_tab(&mut self, tab: PinnedTab) {
        self.config.toggle_tab_pinned(tab);
        self.save_config();
    }

    pub fn set_favourites_display(&mut self, display: FavouritesDisplay) {
        if self.config.favourites_display == display {
            return;
        }
        self.config.favourites_display = display;
        self.save_config();
    }

    pub fn set_media_view_mode(&mut self, mode: MediaViewMode) {
        if self.config.media_view_mode == mode {
            return;
        }
        self.config.media_view_mode = mode;
        self.save_config();
    }

    pub fn install_premiere_bridge(&mut self) {
        match bridge::install_bridge() {
            Ok(_) => {
                self.bridge_installed = true;
                self.bridge_version = bridge::installed_bridge_version();
                self.dismiss_bridge_offer = true;
                self.show_toast("Bridge installed — restart Premiere / After Effects", false);
            }
            Err(e) => {
                self.show_toast(e, true);
            }
        }
    }

    // ---- Favorites / Saved Collections ----
    pub fn toggle_favorite(&mut self, item: &MediaItem) {
        let pack_id = self
            .active_pack_filter
            .clone()
            .unwrap_or_else(|| "saved".to_string());
        let added = self.favorites.toggle_in_pack(&pack_id, item);
        if self.persist_config {
            favorites::save(&self.favorites, self.config.override_root_opt());
        }
        self.show_toast(
            if added { "Saved to favorites" } else { "Removed from favorites" },
            false,
        );
    }

    pub fn create_favorite_pack(&mut self) {
        let name = self.new_pack_name.text.trim().to_string();
        if name.is_empty() {
            return;
        }
        if let Some(id) = self.favorites.add_pack(&name) {
            self.new_pack_name = TextEdit::new("");
            self.active_pack_filter = Some(id);
            if self.persist_config {
                favorites::save(&self.favorites, self.config.override_root_opt());
            }
            self.show_toast(format!("Created pack \"{name}\""), false);
        }
    }

    pub fn delete_favorite_pack(&mut self, pack_id: &str) {
        if self.favorites.remove_pack(pack_id) {
            if self.active_pack_filter.as_deref() == Some(pack_id) {
                self.active_pack_filter = None;
            }
            if self.persist_config {
                favorites::save(&self.favorites, self.config.override_root_opt());
            }
            self.show_toast("Deleted pack", false);
        }
    }

    // ---- Notepad ----
    pub fn select_note(&mut self, id: &str) {
        self.autosave_active_note();
        self.notes.active_id = id.to_string();
        if let Some(n) = self.notes.active() {
            self.note_title_edit = TextEdit::new(n.title.clone());
            self.note_body_edit = TextEdit::new(n.body.clone());
        }
        if self.persist_config {
            notes::save(&self.notes, self.config.override_root_opt());
        }
    }

    pub fn create_new_note(&mut self) {
        self.autosave_active_note();
        self.notes.create_note();
        if let Some(n) = self.notes.active() {
            self.note_title_edit = TextEdit::new(n.title.clone());
            self.note_body_edit = TextEdit::new(n.body.clone());
        }
        if self.persist_config {
            notes::save(&self.notes, self.config.override_root_opt());
        }
    }

    pub fn request_delete_note(&mut self, id: &str) {
        self.note_ctx_menu = None;
        if let Some(n) = self.notes.notes.iter().find(|n| n.id == id) {
            let label = if n.title.trim().is_empty() {
                "Untitled".to_string()
            } else {
                n.title.trim().to_string()
            };
            self.note_delete_confirm = Some((id.to_string(), label));
        }
    }

    pub fn confirm_delete_note(&mut self) {
        let Some((id, _)) = self.note_delete_confirm.take() else {
            return;
        };
        self.notes.delete_by_id(&id);
        if let Some(n) = self.notes.active() {
            self.note_title_edit = TextEdit::new(n.title.clone());
            self.note_body_edit = TextEdit::new(n.body.clone());
        }
        if self.persist_config {
            notes::save(&self.notes, self.config.override_root_opt());
        }
        self.show_toast("Deleted note", false);
    }

    pub fn duplicate_note(&mut self, id: &str) {
        self.autosave_active_note();
        self.note_ctx_menu = None;
        if self.notes.duplicate_note(id).is_some() {
            if let Some(n) = self.notes.active() {
                self.note_title_edit = TextEdit::new(n.title.clone());
                self.note_body_edit = TextEdit::new(n.body.clone());
            }
            if self.persist_config {
                notes::save(&self.notes, self.config.override_root_opt());
            }
            self.show_toast("Duplicated note", false);
        }
    }

    pub fn delete_active_note(&mut self) {
        let active = self.notes.active_id.clone();
        self.request_delete_note(&active);
    }

    pub fn autosave_active_note(&mut self) {
        self.notes
            .touch_active(&self.note_title_edit.text, &self.note_body_edit.text);
        if self.persist_config {
            notes::save(&self.notes, self.config.override_root_opt());
        }
    }

    pub fn copy_active_note(&mut self) {
        match win32::copy_text_to_clipboard(&self.note_body_edit.text) {
            Ok(()) => self.show_toast("Copied note to clipboard", false),
            Err(e) => self.show_toast(e, true),
        }
    }

    pub fn set_note_view_mode(&mut self, mode: NoteViewMode) {
        self.note_view_mode = mode;
    }

    pub fn toggle_note_task(&mut self, marker_offset: usize, checked: bool) {
        let mut src = self.note_body_edit.text.clone();
        if marker_offset + 2 < src.len() {
            let bytes = src.as_bytes();
            if bytes[marker_offset] == b'[' && bytes[marker_offset + 2] == b']' {
                let replacement = if checked { "x" } else { " " };
                src.replace_range(marker_offset + 1..marker_offset + 2, replacement);
                self.note_body_edit = TextEdit::new(src);
                self.autosave_active_note();
            }
        }
    }

    // ---- Browser bookmarks & adblock ----
    pub fn toggle_current_bookmark(&mut self) {
        let url = browser::normalize_url(&self.browser_url.text);
        if let Some(pos) = self.config.bookmarks.iter().position(|b| b.url == url) {
            self.config.bookmarks.remove(pos);
            self.show_toast("Removed bookmark", false);
        } else {
            let title = reqwest::Url::parse(&url)
                .ok()
                .and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_string()))
                .unwrap_or_else(|| "Site".into());
            self.config.bookmarks.push(BrowserBookmark { title, url });
            self.show_toast("Bookmarked site", false);
        }
        self.save_config();
    }

    pub fn remove_bookmark(&mut self, idx: usize) {
        if idx < self.config.bookmarks.len() {
            self.config.bookmarks.remove(idx);
            self.save_config();
        }
    }

    pub fn set_browser_adblock(&mut self, enabled: bool) {
        self.config.browser_adblock = enabled;
        self.shared.browser_adblock.store(enabled, Ordering::Relaxed);
        self.save_config();
    }

    // ---- Global hotkey & Command palette ----
    pub fn set_global_hotkey(&mut self, chord: &str) {
        self.config.global_hotkey = chord.to_string();
        self.save_config();
        self.show_toast("Shortcut saved — restart PPSidecar to apply", false);
    }

    pub fn open_palette(&mut self) {
        self.open_overlay = None;
        self.pin_ctx_menu = None;
        self.palette_open = true;
        self.palette_query = TextEdit::new("");
        self.palette_selected = 0;
        if self.route == Route::Browser {
            self.webview.set_bounds_and_visible(self.browser_rect_px.get(), false);
        }
    }

    pub fn close_palette(&mut self) {
        self.palette_open = false;
        if self.route == Route::Browser {
            self.sync_webview(true);
        }
    }

    pub fn execute_palette_action(&mut self, item: crate::ui::palette::PaletteItem, tx: &mut Tx) {
        use crate::ui::palette::PaletteAction;
        self.palette_open = false;
        match item.action {
            PaletteAction::Go(route) => {
                if item.key == "mode-saved" {
                    self.show_saved = true;
                } else if route == Route::Media {
                    self.show_saved = false;
                }
                self.navigate(route, tx);
            }
            PaletteAction::SearchMode(mode) => {
                self.show_saved = false;
                self.set_search_mode(mode);
                self.navigate(Route::Media, tx);
            }
            PaletteAction::NewNote => {
                self.create_new_note();
                self.navigate(Route::Notes, tx);
            }
            PaletteAction::ToggleSidebar => {
                self.sidebar_open = !self.sidebar_open;
            }
            PaletteAction::TogglePin => {
                self.set_pinned(!self.config.always_on_top);
            }
            PaletteAction::CheckUpdate => {
                self.check_for_updates(true);
            }
            PaletteAction::OpenDownloads => {
                let dir = cache::resolve_downloads_dir(self.config.override_root_opt());
                if let Err(e) = cache::open_folder_sync(&dir) {
                    self.show_toast(e, true);
                }
            }
            PaletteAction::OpenBookmark(url) => {
                self.open_url_in_browser(&url, tx);
            }
        }
    }

    // ---- GitHub Releases auto-updater ----
    pub fn set_auto_check_updates(&mut self, enabled: bool) {
        self.config.auto_check_updates = enabled;
        self.save_config();
    }

    pub fn check_for_updates(&mut self, manual: bool) {
        if self.update_checking {
            return;
        }
        let Some(handle) = self.app_handle.clone() else {
            return;
        };
        self.update_checking = true;
        let http = self.http.clone();
        self.tokio_rt.spawn(async move {
            let res = updater::check_for_update(&http).await;
            handle.update_if(move |s, _| {
                s.update_checking = false;
                match res {
                    Ok(Some(info)) => {
                        let ver = info.version.clone();
                        s.update_available = Some(info);
                        s.dismiss_update_banner = false;
                        s.show_toast(format!("Update available: v{ver}"), false);
                    }
                    Ok(None) => {
                        s.update_available = None;
                        if manual {
                            s.show_toast("You're on the latest version", false);
                        }
                    }
                    Err(e) => {
                        if manual {
                            s.show_toast(format!("Update check failed: {e}"), true);
                        }
                    }
                }
                true
            });
        });
    }

    pub fn install_available_update(&mut self) {
        let Some(info) = self.update_available.clone() else {
            return;
        };
        let Some(asset_url) = info.asset_url else {
            let _ = win32::open_external_url(&info.release_url);
            return;
        };
        if self.update_downloading {
            return;
        }
        let Some(handle) = self.app_handle.clone() else {
            return;
        };
        self.update_downloading = true;
        self.show_toast(format!("Downloading v{}…", info.version), false);
        let http = self.http.clone();
        self.tokio_rt.spawn(async move {
            let res = updater::download_and_install(&http, &asset_url).await;
            handle.update_if(move |s, tx| {
                s.update_downloading = false;
                match res {
                    Ok(()) => {
                        s.shared.exiting.store(true, Ordering::Relaxed);
                        tx.quit();
                    }
                    Err(e) => {
                        s.show_toast(format!("Update failed: {e}"), true);
                    }
                }
                true
            });
        });
    }

    pub fn refresh_detected_browsers(&mut self) {
        let list = browser::cookies::detect_browsers();
        let keep = self
            .selected_browser_id
            .as_deref()
            .filter(|id| list.iter().any(|b| b.id == *id))
            .map(String::from);
        self.selected_browser_id = keep.or_else(|| list.first().map(|b| b.id.clone()));
        self.detected_browsers = list;
    }

    pub fn import_cookies_from_selected(&mut self) {
        if self.cookie_import_busy {
            return;
        }
        let Some(sel_id) = self.selected_browser_id.clone() else {
            self.show_toast("Select a browser first", true);
            return;
        };
        let Some(browser) = self.detected_browsers.iter().find(|b| b.id == sel_id).cloned() else {
            self.show_toast("Browser profile not found", true);
            return;
        };
        self.cookie_import_busy = true;
        self.cookie_status = Some(format!("Reading cookies from {}…", browser.label));
        let Some(handle) = self.app_handle.clone() else {
            self.cookie_import_busy = false;
            return;
        };
        self.tokio_rt.spawn_blocking(move || {
            let res = browser::cookies::import_from_browser(&browser);
            handle.update_if(move |s, _| {
                s.cookie_import_busy = false;
                match res {
                    Ok(out) => {
                        let total = out.cookies.len();
                        let skipped_v20 = out.skipped_app_bound;
                        let skipped_other = out.skipped_other;
                        let suffix = match (skipped_v20, skipped_other) {
                            (0, 0) => String::new(),
                            (v, 0) => format!(" ({v} v20 app-bound skipped)"),
                            (0, o) => format!(" ({o} unreadable skipped)"),
                            (v, o) => format!(" ({v} v20, {o} unreadable skipped)"),
                        };
                        if total == 0 {
                            let msg = if skipped_v20 > 0 {
                                format!(
                                    "Skipped {skipped_v20} v20 app-bound cookies — try Firefox/Waterfox/Cromite or Import file"
                                )
                            } else {
                                format!("No cookies found in {}", out.browser_label)
                            };
                            s.cookie_status = Some(msg.clone());
                            s.show_toast(msg, skipped_v20 > 0);
                            return true;
                        }
                        if s.webview.is_ready() {
                            match s.webview.inject_cookies(&out.cookies) {
                                Ok(n) => {
                                    let msg = format!("Imported {n} cookies from {}{suffix}", out.browser_label);
                                    s.cookie_status = Some(msg.clone());
                                    s.show_toast(msg, false);
                                }
                                Err(e) => {
                                    s.cookie_status = Some(e.clone());
                                    s.show_toast(e, true);
                                }
                            }
                        } else {
                            s.pending_cookies = out.cookies;
                            if let Some(hwnd) = win32::find_self_window() {
                                let url = browser::normalize_url(&s.browser_url.text);
                                s.webview.ensure_init(hwnd, &url);
                            }
                            let msg = format!("Queued {total} cookies from {}{suffix}", out.browser_label);
                            s.cookie_status = Some(msg.clone());
                            s.show_toast(msg, false);
                        }
                    }
                    Err(e) => {
                        s.cookie_status = Some(e.clone());
                        s.show_toast(e, true);
                    }
                }
                true
            });
        });
    }

    pub fn import_cookies_from_file(&mut self) {
        if self.cookie_import_busy {
            return;
        }
        let owner = win32::find_self_window();
        let Some(path) = win32::pick_cookies_txt_file(owner) else {
            return;
        };
        match browser::cookies::import_from_netscape_file(&path) {
            Ok(out) => {
                let total = out.cookies.len();
                if total == 0 {
                    let msg = format!("No cookies found in {}", out.browser_label);
                    self.cookie_status = Some(msg.clone());
                    self.show_toast(msg, true);
                    return;
                }
                if self.webview.is_ready() {
                    match self.webview.inject_cookies(&out.cookies) {
                        Ok(n) => {
                            let msg = format!("Imported {n} cookies from {}", out.browser_label);
                            self.cookie_status = Some(msg.clone());
                            self.show_toast(msg, false);
                        }
                        Err(e) => {
                            self.cookie_status = Some(e.clone());
                            self.show_toast(e, true);
                        }
                    }
                } else {
                    self.pending_cookies = out.cookies;
                    if let Some(hwnd) = win32::find_self_window() {
                        let url = browser::normalize_url(&self.browser_url.text);
                        self.webview.ensure_init(hwnd, &url);
                    }
                    let msg = format!("Queued {total} cookies from {}", out.browser_label);
                    self.cookie_status = Some(msg.clone());
                    self.show_toast(msg, false);
                }
            }
            Err(e) => {
                self.cookie_status = Some(e.clone());
                self.show_toast(e, true);
            }
        }
    }

    pub fn toggle_window_visibility(&mut self) {
        if let Some(hwnd) = win32::find_self_window() {
            if win32::is_window_visible(hwnd) && !self.collapsed_ui {
                self.shared.manual_override.store(false, Ordering::Relaxed);
                self.sync_webview(false);
                win32::set_window_visible(hwnd, false);
            } else {
                self.shared.manual_override.store(true, Ordering::Relaxed);
                self.set_collapsed(false);
                win32::focus_window(hwnd);
                self.sync_webview(self.route == Route::Browser);
            }
        }
    }

    pub fn drain_runtime_events(&mut self) -> bool {
        let mut changed = false;

        if self.shared.watcher_active.load(Ordering::Relaxed) {
            let ppro_open = self.shared.premiere_open.load(Ordering::Relaxed);
            if ppro_open != self.premiere_open {
                self.premiere_open = ppro_open;
                if !ppro_open {
                    self.collapsed_ui = false;
                }
                changed = true;
            }
            let dock_att = self.shared.dock_attached.load(Ordering::Relaxed);
            if dock_att != self.dock_attached {
                self.dock_attached = dock_att;
                changed = true;
            }
            let overhang = self.shared.has_edge_overhang.load(Ordering::Relaxed);
            if overhang != self.has_edge_overhang {
                self.has_edge_overhang = overhang;
                changed = true;
            }
            if let Ok(g) = self.shared.host_label.lock() {
                if *g != self.host_label {
                    self.host_label = *g;
                    changed = true;
                }
            }
        }

        if self.webview.poll_attach() {
            if !self.pending_cookies.is_empty() {
                let pending = std::mem::take(&mut self.pending_cookies);
                if let Ok(n) = self.webview.inject_cookies(&pending) {
                    let msg = format!("Imported {n} cookies into Browser");
                    self.cookie_status = Some(msg.clone());
                    self.show_toast(msg, false);
                }
            }
            self.sync_webview(self.route == Route::Browser);
            changed = true;
        }

        // Keep panel marked busy while interacting with Browser or any open overlay/menu/palette
        // so auto-collapse never steals the window out from under the user.
        let busy_ui = self.route == Route::Browser
            || self.open_overlay.is_some()
            || self.palette_open
            || self.pin_ctx_menu.is_some()
            || self.note_ctx_menu.is_some()
            || self.note_delete_confirm.is_some()
            || self.lightbox_id.is_some();
        self.shared.panel_busy.store(busy_ui, Ordering::Relaxed);

        // Keep WebView2 bounds and overlay-aware visibility synchronized.
        if self.route == Route::Browser {
            let want_vis = self.webview_should_be_visible();
            if !want_vis || self.webview.current_bounds() != self.browser_rect_px.get() {
                self.webview
                    .set_bounds_and_visible(self.browser_rect_px.get(), want_vis);
            }
        }

        for ev in self.webview.drain_events() {
            changed = true;
            match ev {
                BrowserEvent::UrlChanged(url) => {
                    self.browser_current_url = url.clone();
                    self.browser_url = TextEdit::new(url);
                }
                BrowserEvent::DownloadStarted(name) => {
                    self.show_toast(format!("Downloading {name}…"), false);
                }
                BrowserEvent::DownloadFinished(item) => {
                    let msg = format!("Saved {}", item.file_name);
                    self.browser_downloads.insert(0, item);
                    if self.browser_downloads.len() > 20 {
                        self.browser_downloads.truncate(20);
                    }
                    self.sync_webview(self.route == Route::Browser);
                    self.toast = Some((msg, false, Instant::now()));
                }
                BrowserEvent::DragStarted => {
                    self.shared.dragging.store(true, Ordering::Relaxed);
                }
                BrowserEvent::DragEnded => {
                    self.shared.dragging.store(false, Ordering::Relaxed);
                    if let Ok(mut g) = self.shared.dock_rt.lock() {
                        g.leave_since = Some(Instant::now());
                    }
                }
                BrowserEvent::Error(err) => {
                    self.browser_error = Some(err.clone());
                    self.show_toast(err, true);
                }
            }
        }

        let shared_collapsed = self.shared.collapsed.load(Ordering::Relaxed);
        if shared_collapsed != self.collapsed_ui {
            self.collapsed_ui = shared_collapsed;
            self.sync_webview(!shared_collapsed && self.route == Route::Browser);
            changed = true;
        }

        // Prune any thumbnails that Rune failed to decode so broken cards never stay visible.
        let bad_ids: Vec<String> = self
            .thumbs
            .iter()
            .filter_map(|(id, img)| img.error().map(|_| id.clone()))
            .collect();
        if !bad_ids.is_empty() {
            for id in bad_ids {
                self.thumbs.remove(&id);
                self.thumb_anims.remove(&id);
                self.thumb_failed.insert(id);
            }
            changed = true;
        }

        // Advance shimmer phase only when at least one card is loading or caching.
        let any_busy = self.searching
            || !self.thumb_loading.is_empty()
            || self
                .results
                .iter()
                .any(|it| it.cache_state == CacheState::Downloading);
        if any_busy && self.route == Route::Media {
            self.shimmer_phase = (self.shimmer_phase + 0.045) % 1.0;
            changed = true;
        }

        if !self.cached_flash.is_empty() {
            self.cached_flash
                .retain(|_, at| at.elapsed() < Duration::from_secs(2));
            if !self.cached_flash.is_empty() || changed {
                changed = true;
            }
        }

        if let Some((_, _, at)) = self.toast {
            let elapsed = at.elapsed();
            if elapsed >= Duration::from_secs(3) {
                self.toast = None;
                changed = true;
            } else if elapsed < Duration::from_millis(850) {
                changed = true;
            }
        }

        if let Some((tab, since)) = self.nav_hold {
            if self.nav_lifted != Some(tab) && since.elapsed() >= Duration::from_millis(1000) {
                self.nav_lifted = Some(tab);
                changed = true;
            }
        }

        changed
    }

    pub fn open_url_in_browser(&mut self, url: &str, tx: &mut Tx) {
        self.browser_url = TextEdit::new(url.to_string());
        self.navigate(Route::Browser, tx);
        self.navigate_browser();
    }

    pub fn toggle_overlay(&mut self, key: &str) {
        if self.open_overlay.as_deref() == Some(key) {
            self.open_overlay = None;
        } else {
            self.open_overlay = Some(key.to_string());
        }
        if self.route == Route::Browser {
            self.sync_webview(true);
        }
    }

    pub fn is_overlay_open(&self, key: &str) -> bool {
        self.open_overlay.as_deref() == Some(key)
    }

    pub fn reveal_item_file(&mut self, path: &str) {
        if let Err(e) = cache::reveal_file_sync(&PathBuf::from(path)) {
            self.show_toast(e, true);
        }
    }
}
