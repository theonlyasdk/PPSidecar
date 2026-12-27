use crate::browser;
use crate::browser::cookies::{DetectedBrowser, ImportedCookie};
use crate::browser::webview2::{BrowserEvent, WebView2Host};
use crate::browser::BrowserErrorInfo;
use crate::tools::audio_player::{AudioPlayer, PlaybackSnapshot, PlaybackStatus};
use crate::tools::fonts::{self, FontCategory, FontFamily, FontFormat};
use crate::tools::removebg::{self, BgEngine, BgFill, RemoveBgOptions};
use crate::tools::sfx::{self, SfxItem};
use crate::tools::video_convert::{
    self, ConvertOptions, MediaProbe, VideoCodec, VideoFormat, VideoFps, VideoQuality,
    VideoResolution,
};
use crate::tools::ytdlp::{
    self, YtAudioFormat, YtFinishedItem, YtMode, YtOptions, YtStreamEvent, YtVideoContainer,
    YtVideoQuality,
};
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
use rune::{
    AnimationControl, AppHandle, Image, ImageCache, ImageLimits, PointerPress, TextEdit, Tx, Waker,
};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Apps,
    Shortcuts,
    Sources,
    Browser,
    YtDlp,
    Tools,
    Storage,
    About,
}

impl SettingsTab {
    pub fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Apps => "Target Apps",
            Self::Shortcuts => "Shortcuts",
            Self::Sources => "Sources",
            Self::Browser => "Browser",
            Self::YtDlp => "yt-dlp",
            Self::Tools => "Tools",
            Self::Storage => "Storage",
            Self::About => "About",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ToolUpdateDialog {
    pub tool_id: crate::tools::updater::ToolId,
    pub busy: bool,
    pub progress: f32,
    pub step: String,
    pub detail: String,
    pub log: Vec<String>,
    pub log_open: bool,
    pub copied_at: Option<Instant>,
    pub error: Option<String>,
    pub done_msg: Option<String>,
    pub up_to_date_version: Option<String>,
    pub cancel: Arc<AtomicBool>,
}

const MAX_LIVE_THUMBS: usize = 180;
const MAX_MEDIA_RESULTS: usize = 600;

#[derive(Debug, Clone)]
pub struct VideoQueueItem {
    pub path: PathBuf,
    pub probe: MediaProbe,
    pub output_path: Option<PathBuf>,
    pub output_size: Option<u64>,
    pub error: Option<String>,
    pub done: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Home,
    Media,
    Notes,
    Browser,
    Fonts,
    RemoveBg,
    VideoConvert,
    Sfx,
    Music,
    Video,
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
        DockMode::Top => 3,
        DockMode::Bottom => 4,
    }
}

pub fn u8_to_dock(v: u8) -> DockMode {
    match v {
        1 => DockMode::Left,
        2 => DockMode::Right,
        3 => DockMode::Top,
        4 => DockMode::Bottom,
        _ => DockMode::Off,
    }
}

pub struct SharedRuntime {
    pub exiting: Arc<AtomicBool>,
    pub auto_hide_premiere: Arc<AtomicBool>,
    pub hide_to_tray: Arc<AtomicBool>,
    pub manual_override: Arc<AtomicBool>,
    pub dock_mode: Arc<AtomicU8>,
    pub dock_pinned: Arc<AtomicBool>,
    pub dock_position: Arc<AtomicU8>,
    pub auto_dock_target_apps: Arc<AtomicBool>,
    pub auto_collapse: Arc<AtomicBool>,
    pub collapsed: Arc<AtomicBool>,
    pub panel_busy: Arc<AtomicBool>,
    pub dragging: Arc<AtomicBool>,
    pub expanded_width: Arc<AtomicI32>,
    pub expanded_height: Arc<AtomicI32>,
    pub browser_auto_import: Arc<AtomicBool>,
    pub browser_adblock: Arc<AtomicBool>,
    pub premiere_open: Arc<AtomicBool>,
    pub dock_attached: Arc<AtomicBool>,
    pub has_edge_overhang: Arc<AtomicBool>,
    pub watcher_active: Arc<AtomicBool>,
    pub host_label: Arc<Mutex<String>>,
    pub target_apps: Arc<Mutex<Vec<crate::config::TargetApp>>>,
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
            dock_pinned: Arc::new(AtomicBool::new(cfg.dock_pinned)),
            dock_position: Arc::new(AtomicU8::new(dock_to_u8(cfg.preferred_dock_mode()))),
            auto_dock_target_apps: Arc::new(AtomicBool::new(cfg.auto_dock_target_apps)),
            auto_collapse: Arc::new(AtomicBool::new(cfg.auto_collapse)),
            collapsed: Arc::new(AtomicBool::new(false)),
            panel_busy: Arc::new(AtomicBool::new(false)),
            dragging: Arc::new(AtomicBool::new(false)),
            expanded_width: Arc::new(AtomicI32::new(
                cfg.expanded_width
                    .clamp(MIN_EXPANDED_WIDTH, crate::platform::docking::MAX_EXPANDED_WIDTH),
            )),
            expanded_height: Arc::new(AtomicI32::new(
                cfg.expanded_height.clamp(
                    crate::platform::docking::MIN_EXPANDED_HEIGHT,
                    crate::platform::docking::MAX_EXPANDED_HEIGHT,
                ),
            )),
            browser_auto_import: Arc::new(AtomicBool::new(cfg.browser_auto_import)),
            browser_adblock: Arc::new(AtomicBool::new(cfg.browser_adblock)),
            premiere_open: Arc::new(AtomicBool::new(false)),
            dock_attached: Arc::new(AtomicBool::new(false)),
            has_edge_overhang: Arc::new(AtomicBool::new(false)),
            watcher_active: Arc::new(AtomicBool::new(false)),
            host_label: Arc::new(Mutex::new("Desktop".to_string())),
            target_apps: Arc::new(Mutex::new(cfg.target_apps.clone())),
            override_root: Arc::new(Mutex::new(override_opt)),
            dock_rt: Arc::new(Mutex::new(DockRuntime::default())),
        }
    }
}

#[derive(Debug, Clone)]
pub enum ItemInfoKind {
    Sfx(SfxItem),
    YtDlp(YtFinishedItem, Option<Image>),
}

#[derive(Debug, Clone)]
pub struct ItemInfoModal {
    pub kind: ItemInfoKind,
    #[allow(dead_code)]
    pub origin_rect: Option<[f32; 4]>,
    #[allow(dead_code)]
    pub opened_at: Instant,
    pub closing_at: Option<Instant>,
    pub copied_field: Option<(&'static str, Instant)>,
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
    pub thumb_loaded_at: HashMap<String, Instant>,
    pub thumb_last_used: HashMap<String, u64>,
    pub thumb_tick: u64,
    pub thumb_loading: HashSet<String>,
    pub thumb_failed: HashSet<String>,
    pub image_cache: Option<ImageCache>,

    pub hovered_card_id: Option<String>,
    pub cached_flash: HashMap<String, Instant>,
    pub lightbox_id: Option<String>,
    pub lightbox_image: Option<Image>,
    pub lightbox_loading: bool,
    pub lightbox_loaded_at: Option<Instant>,
    pub lightbox_zoom: f32,
    pub lightbox_pan: (f32, f32),
    pub lightbox_pan_start: Option<(f32, f32)>,
    pub lightbox_file_size: Option<u64>,
    pub shimmer_phase: f32,
    pub shimmer_epoch: Instant,
    pub last_anim_tick: Instant,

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
    pub shortcut_recording_action: Option<crate::config::ShortcutAction>,
    pub hotkey_manager: Option<Arc<crate::platform::hotkeys::HotkeyManager>>,
    pub apps_picker_open: bool,
    pub apps_picker_search: TextEdit,
    pub running_apps: Vec<win32::RunningApp>,
    pub apps_add_name: TextEdit,
    pub apps_add_exe: TextEdit,
    pub app_icons: HashMap<String, Option<Image>>,
    pub bm_ctx_menu: Option<(Option<usize>, PointerPress)>,
    pub show_new_pack_input: bool,

    pub cache_stats_images: CacheStats,
    pub cache_stats_gifs: CacheStats,

    pub browser_current_url: String,
    pub browser_downloads: Vec<ImportQueueItem>,
    pub browser_error: Option<BrowserErrorInfo>,
    pub browser_loading: bool,
    pub browser_progress_target: f32,
    pub browser_progress_display: f32,
    pub browser_progress_alpha: f32,
    pub browser_progress_done_at: Option<Instant>,
    pub browser_loading_started_at: Option<Instant>,
    pub bookmark_favicons: HashMap<String, Image>,
    pub bookmark_favicon_loading: HashSet<String>,
    pub bookmark_favicon_failed: HashSet<String>,

    // Google Fonts Downloader tool
    pub font_catalog: Vec<FontFamily>,
    pub font_catalog_loading: bool,
    pub font_catalog_loaded: bool,
    pub font_search: TextEdit,
    pub font_category: FontCategory,
    pub font_format: FontFormat,
    pub font_selected: Option<String>,
    pub font_detail_open: bool,
    pub font_weights_selected: Vec<u16>,
    pub font_include_italic: bool,
    pub font_downloading: bool,
    pub font_progress: f32,
    pub font_progress_label: String,
    pub font_last_dir: Option<PathBuf>,
    pub font_last_count: usize,
    pub font_last_installed: usize,
    pub font_error: Option<String>,
    pub font_previews: HashMap<String, (Image, u32, u32)>,
    pub font_preview_loaded_at: HashMap<String, Instant>,
    pub font_preview_loading: HashSet<String>,
    pub font_preview_failed: HashSet<String>,
    pub font_preview_sem: Arc<tokio::sync::Semaphore>,
    pub font_specimen: Option<(String, Image, u32, u32)>,
    pub font_specimen_loading: Option<String>,
    pub font_specimen_loaded_at: Option<Instant>,
    pub font_specimen_weight: u16,
    pub font_specimen_italic: bool,
    pub font_last_preview_sig: String,

    // Remove BG tool
    pub rmbg_python: Option<String>,
    pub rmbg_input_path: Option<PathBuf>,
    pub rmbg_input_image: Option<Image>,
    pub rmbg_input_dims: Option<(u32, u32)>,
    pub rmbg_output_path: Option<PathBuf>,
    pub rmbg_output_image: Option<Image>,
    pub rmbg_output_dims: Option<(u32, u32)>,
    pub rmbg_output_size: Option<u64>,
    pub rmbg_engine: BgEngine,
    pub rmbg_fill: BgFill,
    pub rmbg_threshold: f32,
    pub rmbg_feather: f32,
    pub rmbg_trim: bool,
    pub rmbg_show_after: bool,
    pub rmbg_busy: bool,
    pub rmbg_error: Option<String>,
    pub rmbg_last_engine: Option<&'static str>,

    // Video Converter tool
    pub vc_ffmpeg: Option<String>,
    pub vc_ffprobe: Option<String>,
    pub vc_files: Vec<VideoQueueItem>,
    pub vc_format: VideoFormat,
    pub vc_codec: VideoCodec,
    pub vc_resolution: VideoResolution,
    pub vc_quality: VideoQuality,
    pub vc_fps: VideoFps,
    pub vc_mute: bool,
    pub vc_busy: bool,
    pub vc_progress: f32,
    pub vc_speed: Option<String>,
    pub vc_active_idx: usize,
    pub vc_cancel: Arc<AtomicBool>,
    pub vc_error: Option<String>,

    // Shared audio preview player (SFX & downloaded audio)
    pub audio_player: AudioPlayer,
    pub audio_snap: PlaybackSnapshot,

    // SFX Grabber (Myinstants)
    pub sfx_query: TextEdit,
    pub sfx_results: Vec<SfxItem>,
    pub sfx_loading: bool,
    pub sfx_loading_more: bool,
    pub sfx_has_more: bool,
    pub sfx_page: u32,
    pub sfx_last_query: String,
    pub sfx_loaded_once: bool,
    pub sfx_error: Option<String>,
    pub sfx_fetching_id: Option<String>,
    pub sfx_saving_id: Option<String>,
    pub sfx_pending_play_id: Option<String>,
    pub sfx_search_seq: u64,
    /// `(id, last_progress_frac, ended_at)` for smooth progress fade-out after playback stops.
    pub sfx_fade: Option<(String, f32, Instant)>,

    // yt-dlp Music & Video Grabber
    pub yt_bin: Option<String>,
    pub yt_installing: bool,
    pub yt_install_progress: f32,
    pub yt_url: TextEdit,
    pub yt_mode: YtMode,
    pub yt_audio_format: YtAudioFormat,
    pub yt_video_quality: YtVideoQuality,
    pub yt_video_container: YtVideoContainer,
    pub yt_busy: bool,
    pub yt_phase: String,
    pub yt_title: String,
    pub yt_progress_target: f32,
    pub yt_progress_display: f32,
    pub yt_speed: Option<String>,
    pub yt_eta: Option<String>,
    pub yt_wave_epoch: Instant,
    pub yt_error: Option<String>,
    pub yt_err_copied_at: Option<Instant>,
    pub yt_log: Vec<String>,
    pub yt_log_open: bool,
    pub yt_log_copied_at: Option<Instant>,
    pub yt_log_viewing_title: Option<String>,
    pub yt_log_viewing_lines: Vec<String>,
    pub yt_last_failed_url: Option<String>,
    pub yt_last_failed_mode: Option<YtMode>,
    pub yt_cancel: Arc<AtomicBool>,
    pub yt_finished: Vec<(YtFinishedItem, Option<Image>)>,
    pub yt_history_loaded: bool,
    pub yt_confirm_redl: Option<YtFinishedItem>,
    pub yt_last_thumb_url: Option<String>,
    pub yt_last_duration: Option<f64>,

    // Settings -> yt-dlp state
    pub yt_installed_browsers: Vec<config::YtCookiesBrowser>,
    pub yt_browser_profiles: Vec<crate::tools::ytdlp_browsers::BrowserProfileEntry>,
    pub yt_cookie_test_busy: bool,
    pub yt_cookie_test_result: Option<(bool, String)>,
    pub yt_cookie_picker_open: bool,
    pub yt_cookie_search_edit: TextEdit,
    pub yt_paste_cookies_open: bool,
    pub yt_paste_cookies_edit: TextEdit,
    pub yt_cookies_file_edit: TextEdit,
    pub yt_cookies_profile_edit: TextEdit,
    pub yt_cookies_container_edit: TextEdit,
    pub yt_output_dir_edit: TextEdit,
    pub yt_custom_tpl_edit: TextEdit,
    pub yt_sub_langs_edit: TextEdit,
    pub yt_proxy_edit: TextEdit,
    pub yt_extra_args_edit: TextEdit,
    pub yt_cmd_preview_edit: TextEdit,

    // Shared double-click hero-lerp item info modal (SFX & yt-dlp)
    pub item_info_dialog: Option<ItemInfoModal>,

    // Unified top search bar morph transition across routes
    pub route_changed_at: Instant,
    pub search_morph_from_w: f32,
    pub search_morph_cur_w: f32,

    // Tool probe & updater state (Settings -> Tools)
    pub tools_probe_done: bool,
    pub tools_info: Vec<crate::tools::updater::ToolInfo>,
    pub tools_info_loading: bool,
    pub tool_update_dialog: Option<ToolUpdateDialog>,
    pub browser_home_edit: TextEdit,

    pub detected_browsers: Vec<DetectedBrowser>,
    pub selected_browser_id: Option<String>,
    pub cookie_import_busy: bool,
    pub cookie_status: Option<String>,
    pub pending_cookies: Vec<ImportedCookie>,

    pub premiere_installed: bool,
    pub premiere_open: bool,
    pub host_label: String,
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
        let host_found = win32::find_target_window(&config.target_apps);
        let premiere_open = host_found.is_some();
        let host_label = host_found
            .map(|m| m.name)
            .unwrap_or_else(|| "Desktop".to_string());
        if let Ok(mut g) = shared.host_label.lock() {
            *g = host_label.clone();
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
        let init_font_format = if config.font_default_format == "woff2" {
            FontFormat::Woff2
        } else {
            FontFormat::Ttf
        };
        let init_font_italic = config.font_include_italic_default;
        let init_rmbg_engine = match config.rmbg_default_engine.as_str() {
            "ai" => BgEngine::Ai,
            "fast" => BgEngine::Fast,
            _ => BgEngine::Auto,
        };
        let init_vc_format = match config.vc_default_format.as_str() {
            "mov" => VideoFormat::Mov,
            "webm" => VideoFormat::Webm,
            "mkv" => VideoFormat::Mkv,
            "gif" => VideoFormat::Gif,
            "mp3" => VideoFormat::Mp3,
            "wav" => VideoFormat::Wav,
            _ => VideoFormat::Mp4,
        };
        let init_vc_codec = match config.vc_default_codec.as_str() {
            "h265" => VideoCodec::H265,
            "prores" => VideoCodec::ProRes,
            "copy" => VideoCodec::Copy,
            _ => VideoCodec::H264,
        };
        let init_vc_res = match config.vc_default_resolution.as_str() {
            "4k" => VideoResolution::Uhd4k,
            "1080p" => VideoResolution::Fhd1080,
            "720p" => VideoResolution::Hd720,
            "480p" => VideoResolution::Sd480,
            _ => VideoResolution::Source,
        };
        let init_yt_afmt = match config.ytdlp_default_audio_format.as_str() {
            "m4a" => YtAudioFormat::M4a,
            "wav" => YtAudioFormat::Wav,
            "flac" => YtAudioFormat::Flac,
            "opus" => YtAudioFormat::Opus,
            _ => YtAudioFormat::Mp3,
        };
        let init_yt_vq = match config.ytdlp_default_video_quality.as_str() {
            "4k" => YtVideoQuality::Q2160,
            "1440p" => YtVideoQuality::Q1440,
            "1080p" => YtVideoQuality::Q1080,
            "720p" => YtVideoQuality::Q720,
            "480p" => YtVideoQuality::Q480,
            _ => YtVideoQuality::Best,
        };
        let init_yt_vc = match config.ytdlp_default_video_container.as_str() {
            "mkv" => YtVideoContainer::Mkv,
            "webm" => YtVideoContainer::Webm,
            _ => YtVideoContainer::Mp4,
        };
        let init_browser_home = config.browser_home_url.clone();
        let init_yt_cookies_file = TextEdit::new(config.ytdlp_cookies_file.clone());
        let init_yt_cmd_preview =
            TextEdit::new(&ytdlp::build_preview_command(&config, YtMode::Audio));
        let init_yt_cookies_profile = TextEdit::new(config.ytdlp_cookies_profile.clone());
        let init_yt_cookies_container = TextEdit::new(config.ytdlp_cookies_container.clone());
        let init_yt_output_dir = TextEdit::new(config.ytdlp_output_dir.clone());
        let init_yt_custom_tpl = TextEdit::new(config.ytdlp_custom_template.clone());
        let init_yt_sub_langs = TextEdit::new(config.ytdlp_sub_langs.clone());
        let init_yt_proxy = TextEdit::new(config.ytdlp_proxy.clone());
        let init_yt_extra_args = TextEdit::new(config.ytdlp_extra_args.clone());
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
            thumb_loaded_at: HashMap::new(),
            thumb_last_used: HashMap::new(),
            thumb_tick: 0,
            thumb_loading: HashSet::new(),
            thumb_failed: HashSet::new(),
            image_cache: None,
            hovered_card_id: None,
            cached_flash: HashMap::new(),
            lightbox_id: None,
            lightbox_image: None,
            lightbox_loading: false,
            lightbox_loaded_at: None,
            lightbox_zoom: 1.0,
            lightbox_pan: (0.0, 0.0),
            lightbox_pan_start: None,
            lightbox_file_size: None,
            shimmer_phase: 0.0,
            shimmer_epoch: Instant::now(),
            last_anim_tick: Instant::now(),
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
            shortcut_recording_action: None,
            hotkey_manager: None,
            apps_picker_open: false,
            apps_picker_search: TextEdit::new(""),
            running_apps: Vec::new(),
            apps_add_name: TextEdit::new(""),
            apps_add_exe: TextEdit::new(""),
            app_icons: HashMap::new(),
            bm_ctx_menu: None,
            show_new_pack_input: false,
            cache_stats_images: CacheStats::default(),
            cache_stats_gifs: CacheStats::default(),
            browser_current_url: browser_initial.into(),
            browser_downloads: Vec::new(),
            browser_error: None,
            browser_loading: false,
            browser_progress_target: 0.0,
            browser_progress_display: 0.0,
            browser_progress_alpha: 0.0,
            browser_progress_done_at: None,
            browser_loading_started_at: None,
            bookmark_favicons: HashMap::new(),
            bookmark_favicon_loading: HashSet::new(),
            bookmark_favicon_failed: HashSet::new(),
            font_catalog: fonts::fallback_catalog(),
            font_catalog_loading: false,
            font_catalog_loaded: false,
            font_search: TextEdit::new(""),
            font_category: FontCategory::All,
            font_format: init_font_format,
            font_selected: Some("Inter".into()),
            font_detail_open: false,
            font_weights_selected: vec![400, 500, 600, 700],
            font_include_italic: init_font_italic,
            font_downloading: false,
            font_progress: 0.0,
            font_progress_label: String::new(),
            font_last_dir: None,
            font_last_count: 0,
            font_last_installed: 0,
            font_error: None,
            font_previews: HashMap::new(),
            font_preview_loaded_at: HashMap::new(),
            font_preview_loading: HashSet::new(),
            font_preview_failed: HashSet::new(),
            font_preview_sem: Arc::new(tokio::sync::Semaphore::new(6)),
            font_specimen: None,
            font_specimen_loading: None,
            font_specimen_loaded_at: None,
            font_specimen_weight: 400,
            font_specimen_italic: false,
            font_last_preview_sig: String::new(),
            rmbg_python: None,
            rmbg_input_path: None,
            rmbg_input_image: None,
            rmbg_input_dims: None,
            rmbg_output_path: None,
            rmbg_output_image: None,
            rmbg_output_dims: None,
            rmbg_output_size: None,
            rmbg_engine: init_rmbg_engine,
            rmbg_fill: BgFill::Transparent,
            rmbg_threshold: 0.22,
            rmbg_feather: 0.35,
            rmbg_trim: false,
            rmbg_show_after: false,
            rmbg_busy: false,
            rmbg_error: None,
            rmbg_last_engine: None,
            vc_ffmpeg: {
                let p = cache::shared_bin_dir().join(if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" });
                p.is_file().then(|| p.to_string_lossy().to_string())
            },
            vc_ffprobe: {
                let p = cache::shared_bin_dir().join(if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" });
                p.is_file().then(|| p.to_string_lossy().to_string())
            },
            vc_files: Vec::new(),
            vc_format: init_vc_format,
            vc_codec: init_vc_codec,
            vc_resolution: init_vc_res,
            vc_quality: VideoQuality::Balanced,
            vc_fps: VideoFps::Source,
            vc_mute: false,
            vc_busy: false,
            vc_progress: 0.0,
            vc_speed: None,
            vc_active_idx: 0,
            vc_cancel: Arc::new(AtomicBool::new(false)),
            vc_error: None,
            audio_player: AudioPlayer::new(),
            audio_snap: PlaybackSnapshot::default(),
            sfx_query: TextEdit::new(""),
            sfx_results: Vec::new(),
            sfx_loading: false,
            sfx_loading_more: false,
            sfx_has_more: false,
            sfx_page: 1,
            sfx_last_query: String::new(),
            sfx_loaded_once: false,
            sfx_error: None,
            sfx_fetching_id: None,
            sfx_saving_id: None,
            sfx_pending_play_id: None,
            sfx_search_seq: 0,
            sfx_fade: None,
            yt_bin: {
                let p = cache::shared_bin_dir().join(if cfg!(windows) { "yt-dlp.exe" } else { "yt-dlp" });
                p.is_file().then(|| p.to_string_lossy().to_string())
            },
            yt_installing: false,
            yt_install_progress: 0.0,
            yt_url: TextEdit::new(""),
            yt_mode: YtMode::Audio,
            yt_audio_format: init_yt_afmt,
            yt_video_quality: init_yt_vq,
            yt_video_container: init_yt_vc,
            yt_busy: false,
            yt_phase: String::new(),
            yt_title: String::new(),
            yt_progress_target: 0.0,
            yt_progress_display: 0.0,
            yt_speed: None,
            yt_eta: None,
            yt_wave_epoch: Instant::now(),
            yt_error: None,
            yt_err_copied_at: None,
            yt_log: Vec::new(),
            yt_log_open: false,
            yt_log_copied_at: None,
            yt_log_viewing_title: None,
            yt_log_viewing_lines: Vec::new(),
            yt_last_failed_url: None,
            yt_last_failed_mode: None,
            yt_cancel: Arc::new(AtomicBool::new(false)),
            yt_finished: Vec::new(),
            yt_history_loaded: false,
            yt_confirm_redl: None,
            yt_last_thumb_url: None,
            yt_last_duration: None,
            yt_installed_browsers: Vec::new(),
            yt_browser_profiles: Vec::new(),
            yt_cookie_test_busy: false,
            yt_cookie_test_result: None,
            yt_cookie_picker_open: false,
            yt_cookie_search_edit: TextEdit::new(""),
            yt_paste_cookies_open: false,
            yt_paste_cookies_edit: TextEdit::new(""),
            yt_cookies_file_edit: init_yt_cookies_file,
            yt_cookies_profile_edit: init_yt_cookies_profile,
            yt_cookies_container_edit: init_yt_cookies_container,
            yt_output_dir_edit: init_yt_output_dir,
            yt_custom_tpl_edit: init_yt_custom_tpl,
            yt_sub_langs_edit: init_yt_sub_langs,
            yt_proxy_edit: init_yt_proxy,
            yt_extra_args_edit: init_yt_extra_args,
            yt_cmd_preview_edit: init_yt_cmd_preview,
            item_info_dialog: None,
            route_changed_at: Instant::now() - Duration::from_secs(1),
            search_morph_from_w: 0.0,
            search_morph_cur_w: 0.0,
            tools_probe_done: false,
            tools_info: Vec::new(),
            tools_info_loading: false,
            tool_update_dialog: None,
            browser_home_edit: TextEdit::new(init_browser_home),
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

    pub fn dismiss_toast(&mut self) {
        self.toast = None;
    }

    pub fn copy_toast(&mut self) {
        if let Some((msg, _, _)) = self.toast.clone() {
            let _ = win32::copy_text_to_clipboard(&msg);
            self.show_toast("Copied", false);
        }
    }

    pub fn save_config(&self) {
        if self.persist_config {
            config::save(&self.config);
        }
    }

    pub fn search_trailing_target_w(route: Route) -> f32 {
        match route {
            Route::Sfx => 42.0,                // 6px gap + 36px Folder button
            Route::Music | Route::Video => 148.0, // 6px gap + 36px Paste + 6px gap + ~100px Download
            _ => 0.0,
        }
    }

    pub fn search_morph_t(&self) -> f32 {
        let t = (self.route_changed_at.elapsed().as_secs_f32() / 0.24).clamp(0.0, 1.0);
        1.0 - (1.0 - t).powi(3)
    }

    pub fn navigate(&mut self, route: Route, tx: &mut Tx) {
        self.open_overlay = None;
        self.pin_ctx_menu = None;
        if self.route != route {
            self.search_morph_from_w = self.search_morph_cur_w;
            self.route_changed_at = Instant::now();
        }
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
            Route::Settings(SettingsTab::YtDlp) => {
                self.refresh_yt_browser_state();
                self.ensure_tool_probes();
                self.sync_yt_cmd_preview();
            }
            Route::Settings(SettingsTab::Tools) => {
                self.refresh_tools_info();
            }
            Route::Settings(SettingsTab::Apps) => {
                self.refresh_running_apps();
                self.refresh_target_app_icons();
            }
            Route::Browser => {
                self.sync_webview(true);
                self.fetch_bookmark_favicons();
            }
            Route::Fonts => {
                self.ensure_font_catalog();
                self.ensure_font_specimen();
                self.ensure_visible_font_previews();
            }
            Route::RemoveBg => {
                self.ensure_tool_probes();
            }
            Route::VideoConvert => {
                self.ensure_tool_probes();
            }
            Route::Sfx => {
                if !self.sfx_loaded_once && !self.sfx_loading {
                    self.start_sfx_search(false);
                }
            }
            Route::Music => {
                self.yt_mode = YtMode::Audio;
                self.ensure_tool_probes();
                self.ensure_yt_history_loaded();
            }
            Route::Video => {
                self.yt_mode = YtMode::Video;
                self.ensure_tool_probes();
                self.ensure_yt_history_loaded();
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
            self.clear_thumb_cache();
            self.results.clear();
            self.statuses.clear();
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
        let url_ac_open = self.browser_url_focused
            && !self.browser_url_suggestions(&self.browser_url.text).is_empty();
        // Hide the native WebView2 HWND whenever a friendly error card or active popup/overlay is visible.
        self.route == Route::Browser
            && self.browser_error.is_none()
            && !self.collapsed_ui
            && self.open_overlay.is_none()
            && self.pin_ctx_menu.is_none()
            && self.bm_ctx_menu.is_none()
            && !url_ac_open
            && self.lightbox_id.is_none()
            && !self.palette_open
            && !self.yt_log_open
            && !self.yt_cookie_picker_open
            && !self.yt_paste_cookies_open
            && !self.apps_picker_open
            && self.yt_confirm_redl.is_none()
            && self.item_info_dialog.is_none()
            && self.tool_update_dialog.is_none()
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

    pub fn begin_browser_loading(&mut self) {
        self.browser_error = None;
        let was_idle = !self.browser_loading || self.browser_progress_done_at.is_some();
        if was_idle {
            self.browser_progress_display = 0.0;
            self.browser_progress_target = 0.10;
            self.browser_progress_alpha = self.browser_progress_alpha.max(0.25);
        }
        self.browser_loading = true;
        self.browser_progress_done_at = None;
        self.browser_loading_started_at = Some(Instant::now());
    }

    pub fn set_browser_progress(&mut self, value: f32) {
        let v = value.clamp(0.0, 1.0);
        if v >= 1.0 {
            self.browser_progress_target = 1.0;
        } else if self.browser_loading {
            self.browser_progress_target = self.browser_progress_target.max(v);
        }
    }

    pub fn finish_browser_loading(&mut self) {
        self.browser_loading = false;
        self.browser_loading_started_at = None;
        self.browser_progress_target = 1.0;
        self.browser_progress_done_at = Some(Instant::now());
    }

    pub fn navigate_browser(&mut self) {
        let normalized = browser::normalize_url_with_engine(
            &self.browser_url.text,
            self.config.browser_search_engine,
            &self.config.browser_home_url,
        );
        self.browser_url = TextEdit::new(normalized.clone());
        self.browser_current_url = normalized.clone();
        self.browser_url_focused = false;
        self.ac_list_hovered = false;
        self.browser_progress_target = 0.08;
        self.browser_progress_display = 0.0;
        self.begin_browser_loading();
        self.config.push_browser_history(&normalized);
        self.save_config();
        if let Some(hwnd) = win32::find_self_window() {
            self.webview.ensure_init(hwnd, &normalized);
        }
        self.webview.navigate(&normalized);
        self.sync_webview(self.route == Route::Browser);
    }

    pub fn reload_browser(&mut self) {
        self.browser_progress_target = 0.08;
        self.browser_progress_display = 0.0;
        self.begin_browser_loading();
        if self.webview.is_ready() {
            self.webview.reload();
            self.sync_webview(self.route == Route::Browser);
        } else {
            self.restart_browser();
        }
    }

    pub fn restart_browser(&mut self) {
        let url = browser::normalize_url(&self.browser_url.text);
        self.browser_progress_target = 0.08;
        self.browser_progress_display = 0.0;
        self.begin_browser_loading();
        if let Some(hwnd) = win32::find_self_window() {
            self.webview.restart(hwnd, &url);
        }
        self.sync_webview(self.route == Route::Browser);
    }

    pub fn fetch_bookmark_favicons(&mut self) {
        let Some(handle) = self.app_handle.clone() else {
            return;
        };
        let mut hosts: Vec<String> = self
            .config
            .bookmarks
            .iter()
            .filter_map(|b| browser::favicon_domain(&b.url))
            .collect();
        hosts.sort();
        hosts.dedup();
        let root_opt = self.config.override_root_opt().map(String::from);
        let cache_dir = cache::app_data_root(root_opt.as_deref()).join("favicons");

        for host in hosts {
            if self.bookmark_favicons.contains_key(&host)
                || self.bookmark_favicon_loading.contains(&host)
                || self.bookmark_favicon_failed.contains(&host)
            {
                continue;
            }
            self.bookmark_favicon_loading.insert(host.clone());
            let http = self.http.clone();
            let h = handle.clone();
            let dir = cache_dir.clone();
            self.tokio_rt.spawn(async move {
                let file_path = dir.join(format!("{}.img", browser::favicon_cache_key(&host)));
                let bytes_opt = if let Ok(disk) = tokio::fs::read(&file_path).await {
                    if cache::sniff_real_image(&disk).is_some() {
                        Some(disk)
                    } else {
                        None
                    }
                } else {
                    None
                };

                let fetched = match bytes_opt {
                    Some(b) => Some(b),
                    None => {
                        let mut found = None;
                        for cand in browser::favicon_urls(&host) {
                            if let Ok((b, _, _)) =
                                cache::fetch_image_bytes(&http, &cand, 512 * 1024).await
                            {
                                if cache::sniff_real_image(&b).is_some() {
                                    let _ = tokio::fs::create_dir_all(&dir).await;
                                    let _ = tokio::fs::write(&file_path, &b).await;
                                    found = Some(b);
                                    break;
                                }
                            }
                        }
                        found
                    }
                };

                h.update_if(move |s, _| {
                    s.bookmark_favicon_loading.remove(&host);
                    if let Some(bytes) = fetched {
                        s.ensure_image_cache();
                        if let Some(ic) = &s.image_cache {
                            let arc: Arc<[u8]> = bytes.into();
                            let img = ic.load_scaled(arc, 16.0, 2.0);
                            s.bookmark_favicons.insert(host, img);
                            return true;
                        }
                    } else {
                        s.bookmark_favicon_failed.insert(host);
                    }
                    false
                });
            });
        }
    }

    pub fn ensure_image_cache(&mut self) {
        if self.image_cache.is_none() {
            if let Some(w) = &self.waker {
                let limits = ImageLimits::new()
                    .with_max_side(2048)
                    .with_max_pixels(2048 * 2048)
                    .with_max_alloc(16 * 1024 * 1024)
                    .with_max_encoded_bytes(16 * 1024 * 1024)
                    .with_stream_animations_over(4 * 1024 * 1024)
                    .with_mips(true);
                self.image_cache = Some(ImageCache::new(w.clone()).with_default_limits(limits));
            }
        }
    }

    pub fn clear_thumb_cache(&mut self) {
        if let Some(ic) = &self.image_cache {
            for (_, img) in self.thumbs.drain() {
                ic.evict(img.id());
            }
        } else {
            self.thumbs.clear();
        }
        self.thumb_anims.clear();
        self.thumb_loaded_at.clear();
        self.thumb_last_used.clear();
        self.thumb_loading.clear();
        self.thumb_failed.clear();
    }

    fn touch_and_evict_thumbs(&mut self, id: &str) {
        self.thumb_tick = self.thumb_tick.wrapping_add(1);
        self.thumb_last_used.insert(id.to_string(), self.thumb_tick);
        if self.thumbs.len() <= MAX_LIVE_THUMBS {
            return;
        }
        let excess = self.thumbs.len() - MAX_LIVE_THUMBS;
        let active_lb = self.lightbox_id.clone();
        let active_hv = self.hovered_card_id.clone();
        let mut candidates: Vec<(String, u64)> = self
            .thumbs
            .keys()
            .filter(|k| {
                active_lb.as_deref() != Some(k.as_str())
                    && active_hv.as_deref() != Some(k.as_str())
            })
            .map(|k| (k.clone(), self.thumb_last_used.get(k).copied().unwrap_or(0)))
            .collect();
        candidates.sort_by_key(|(_, tick)| *tick);
        for (old_id, _) in candidates.into_iter().take(excess) {
            if let Some(img) = self.thumbs.remove(&old_id) {
                if let Some(ic) = &self.image_cache {
                    ic.evict(img.id());
                }
            }
            self.thumb_anims.remove(&old_id);
            self.thumb_loaded_at.remove(&old_id);
            self.thumb_last_used.remove(&old_id);
        }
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
        if let Some(kind) = ytdlp::detect_media_link_kind(&q) {
            let normalized = if q.starts_with("http://") || q.starts_with("https://") {
                q.clone()
            } else {
                format!("https://{q}")
            };
            self.home_search_focused = false;
            self.yt_url = TextEdit::new(normalized);
            let target_route = match kind {
                ytdlp::MediaLinkKind::YouTubeMusic => {
                    self.yt_mode = YtMode::Audio;
                    Route::Music
                }
                ytdlp::MediaLinkKind::YouTube => {
                    if self.yt_mode == YtMode::Video {
                        Route::Video
                    } else {
                        Route::Music
                    }
                }
            };
            let chosen_mode = self.yt_mode;
            self.navigate(target_route, tx);
            self.yt_mode = chosen_mode;
            self.start_yt_download();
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
        self.clear_thumb_cache();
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
            if self.results.len() >= MAX_MEDIA_RESULTS {
                break;
            }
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
        self.ensure_image_cache();
        // Prune finished abort handles so the vec stays tiny under heavy scrolling.
        self.active_thumb_tasks.retain(|h| !h.is_finished());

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
            .take(MAX_LIVE_THUMBS)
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
                let Ok(_permit) = sem.acquire_owned().await else {
                    return;
                };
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
                            s.ensure_image_cache();
                            if let Some(ic) = &s.image_cache {
                                let arc_bytes: Arc<[u8]> = bytes.into();
                                let img = if is_gif {
                                    ic.load(arc_bytes)
                                } else {
                                    ic.load_scaled(arc_bytes, 240.0, 2.0)
                                };
                                let ctrl = AnimationControl::new();
                                if s.hovered_card_id.as_deref() != Some(id.as_str()) {
                                    ctrl.pause();
                                }
                                s.thumb_anims.insert(id.clone(), ctrl);
                                s.thumb_loaded_at.insert(id.clone(), Instant::now());
                                s.thumbs.insert(id.clone(), img);
                                s.touch_and_evict_thumbs(&id);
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
        let prev_thumb_id = self
            .lightbox_id
            .as_deref()
            .and_then(|id| self.thumbs.get(id).map(|i| i.id()));
        if let (Some(ic), Some(lb_img)) = (&self.image_cache, self.lightbox_image.take()) {
            // Only evict if it isn't the shared thumbnail still displayed in the grid.
            if prev_thumb_id != Some(lb_img.id()) {
                ic.evict(lb_img.id());
            }
        } else {
            self.lightbox_image = None;
        }
        self.lightbox_id = None;
        self.lightbox_loading = false;
        self.lightbox_loaded_at = None;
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

    pub fn set_tab_bar_position(&mut self, pos: crate::config::TabBarPosition) {
        self.config.tab_bar_position = pos;
        self.save_config();
        self.sync_webview(self.route == Route::Browser);
    }

    pub fn set_sidebar_position(&mut self, pos: crate::config::SidebarPosition) {
        self.config.sidebar_position = pos;
        self.save_config();
        self.sync_webview(self.route == Route::Browser);
    }

    pub fn set_dock_position(&mut self, edge: DockMode) {
        let valid_edge = if edge == DockMode::Off { DockMode::Right } else { edge };
        self.config.dock_position = valid_edge;
        self.shared
            .dock_position
            .store(dock_to_u8(valid_edge), Ordering::Relaxed);
        if self.config.dock_mode != DockMode::Off || self.config.dock_pinned {
            self.set_dock_mode(valid_edge);
        } else {
            self.save_config();
        }
    }

    #[allow(dead_code)]
    pub fn set_dock_pinned(&mut self, pinned: bool) {
        self.config.dock_pinned = pinned;
        self.shared.dock_pinned.store(pinned, Ordering::Relaxed);
        if pinned {
            let edge = self.config.preferred_dock_mode();
            self.set_dock_mode(edge);
        } else {
            if !self.premiere_open || !self.config.auto_dock_target_apps {
                self.set_dock_mode(DockMode::Off);
            } else {
                self.save_config();
            }
        }
    }

    pub fn toggle_dock(&mut self) {
        let currently_docked = self.config.dock_mode != DockMode::Off || self.config.dock_pinned;
        if currently_docked {
            self.config.dock_pinned = false;
            self.shared.dock_pinned.store(false, Ordering::Relaxed);
            self.set_dock_mode(DockMode::Off);
            self.show_toast("Undocked", false);
        } else {
            let edge = self.config.preferred_dock_mode();
            self.config.dock_pinned = true;
            self.shared.dock_pinned.store(true, Ordering::Relaxed);
            self.set_dock_mode(edge);
            let target = if self.premiere_open {
                self.host_label.as_str()
            } else {
                "screen edge"
            };
            self.show_toast(format!("Docked to {target} ({})", edge.label()), false);
        }
    }

    pub fn set_auto_dock_target_apps(&mut self, enabled: bool) {
        self.config.auto_dock_target_apps = enabled;
        self.shared
            .auto_dock_target_apps
            .store(enabled, Ordering::Relaxed);
        if !enabled && !self.config.dock_pinned && self.config.dock_mode != DockMode::Off {
            self.set_dock_mode(DockMode::Off);
        }
        self.save_config();
    }

    pub fn sync_target_apps_to_shared(&self) {
        if let Ok(mut g) = self.shared.target_apps.lock() {
            *g = self.config.target_apps.clone();
        }
    }

    pub fn ensure_app_icon(&mut self, exe_or_path: &str) {
        let key = exe_or_path
            .trim()
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or(exe_or_path)
            .to_lowercase();
        if key.is_empty() || self.app_icons.contains_key(&key) {
            return;
        }
        self.ensure_image_cache();
        let img = win32::extract_exe_icon_png(exe_or_path, &self.running_apps).and_then(|bytes| {
            self.image_cache.as_ref().map(|ic| {
                let arc: Arc<[u8]> = bytes.into();
                ic.load_scaled(arc, 32.0, 2.0)
            })
        });
        self.app_icons.insert(key, img);
    }

    pub fn refresh_target_app_icons(&mut self) {
        let exes: Vec<String> = self
            .config
            .target_apps
            .iter()
            .map(|a| a.exe.clone())
            .chain(self.running_apps.iter().map(|r| r.exe_path.clone()))
            .collect();
        for exe in exes {
            self.ensure_app_icon(&exe);
        }
    }

    pub fn refresh_running_apps(&mut self) {
        self.running_apps = win32::list_running_apps();
        // Re-try any previously uncached icons now that running_apps has live exe paths.
        let missing: Vec<String> = self
            .config
            .target_apps
            .iter()
            .filter(|a| {
                let k = a.exe.to_lowercase();
                self.app_icons.get(&k).is_none_or(|v| v.is_none())
            })
            .map(|a| a.exe.clone())
            .collect();
        for exe in missing {
            self.app_icons.remove(&exe.to_lowercase());
            self.ensure_app_icon(&exe);
        }
        let run_paths: Vec<String> = self.running_apps.iter().map(|r| r.exe_path.clone()).collect();
        for p in run_paths {
            self.ensure_app_icon(&p);
        }
    }

    pub fn open_apps_picker(&mut self) {
        self.refresh_running_apps();
        self.apps_picker_search = TextEdit::new("");
        self.apps_picker_open = true;
        self.sync_webview(false);
    }

    pub fn close_apps_picker(&mut self) {
        self.apps_picker_open = false;
        self.sync_webview(self.route == Route::Browser);
    }

    pub fn add_target_app(&mut self, name: &str, exe: &str) -> bool {
        let exe_trim = exe.trim();
        if exe_trim.is_empty() {
            self.show_toast("Enter an executable name (for example, blender.exe).", true);
            return false;
        }
        let exe_norm = if exe_trim.to_lowercase().ends_with(".exe") {
            exe_trim.to_string()
        } else {
            format!("{exe_trim}.exe")
        };
        let display = if name.trim().is_empty() {
            exe_norm
                .strip_suffix(".exe")
                .or_else(|| exe_norm.strip_suffix(".EXE"))
                .unwrap_or(&exe_norm)
                .to_string()
        } else {
            name.trim().to_string()
        };
        let exe_low = exe_norm.to_lowercase();
        if self
            .config
            .target_apps
            .iter()
            .any(|a| a.exe.to_lowercase() == exe_low)
        {
            self.show_toast(format!("{display} is already in Target Apps."), false);
            return false;
        }
        let id = exe_low
            .strip_suffix(".exe")
            .unwrap_or(&exe_low)
            .replace(|c: char| !c.is_ascii_alphanumeric(), "-");
        self.config.target_apps.push(crate::config::TargetApp {
            id,
            name: display.clone(),
            exe: exe_norm,
            enabled: true,
            min_width: 600,
            min_height: 400,
            ignore_titles: Vec::new(),
        });
        self.sync_target_apps_to_shared();
        self.ensure_app_icon(&self.config.target_apps.last().map(|a| a.exe.clone()).unwrap_or_default());
        self.save_config();
        self.show_toast(format!("Added {display} to Target Apps"), false);
        true
    }

    pub fn add_target_app_from_inputs(&mut self) {
        let name = self.apps_add_name.text.clone();
        let exe = self.apps_add_exe.text.clone();
        if self.add_target_app(&name, &exe) {
            self.apps_add_name = TextEdit::new("");
            self.apps_add_exe = TextEdit::new("");
        }
    }

    pub fn pick_target_app_exe(&mut self) {
        let owner = win32::find_self_window();
        if let Some(path) = win32::pick_exe_file(owner) {
            if let Some(fname) = path.file_name().and_then(|n| n.to_str()) {
                let name = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(fname)
                    .to_string();
                let full_s = path.to_string_lossy().to_string();
                self.ensure_app_icon(&full_s);
                let _ = self.add_target_app(&name, fname);
            }
        }
    }

    pub fn toggle_target_app(&mut self, id: &str) {
        if let Some(app) = self.config.target_apps.iter_mut().find(|a| a.id == id) {
            app.enabled = !app.enabled;
            self.sync_target_apps_to_shared();
            self.save_config();
        }
    }

    pub fn remove_target_app(&mut self, id: &str) {
        self.config.target_apps.retain(|a| a.id != id);
        self.sync_target_apps_to_shared();
        self.ensure_app_icon(&self.config.target_apps.last().map(|a| a.exe.clone()).unwrap_or_default());
        self.save_config();
    }

    pub fn restore_default_target_apps(&mut self) {
        self.config.target_apps = crate::config::default_target_apps();
        self.sync_target_apps_to_shared();
        self.ensure_app_icon(&self.config.target_apps.last().map(|a| a.exe.clone()).unwrap_or_default());
        self.save_config();
        self.show_toast("Restored default Target Apps", false);
    }

    pub fn set_dock_mode(&mut self, mode: DockMode) {
        self.config.dock_mode = mode;
        if mode != DockMode::Off {
            self.config.dock_position = mode;
            self.shared
                .dock_position
                .store(dock_to_u8(mode), Ordering::Relaxed);
        }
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
            let (min_w, min_h) = if mode == DockMode::Off || mode.is_horizontal() {
                (MIN_EXPANDED_WIDTH as f32, 220.0)
            } else {
                ((MIN_EXPANDED_WIDTH + EDGE_OVERHANG) as f32, 320.0)
            };
            handle.update(move |_, tx| {
                tx.set_window_size_limits(Some((min_w, min_h)), None);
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
                self.show_toast("Bridge installed. Restart Premiere / After Effects.", false);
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
            self.fetch_bookmark_favicons();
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
    #[allow(dead_code)]
    pub fn set_global_hotkey(&mut self, chord: &str) {
        self.set_shortcut(crate::config::ShortcutAction::ToggleWindow, chord);
    }

    pub fn set_shortcut(&mut self, action: crate::config::ShortcutAction, chord: &str) {
        self.config.set_shortcut(action, chord);
        self.save_config();
        if action.is_global() {
            self.sync_global_hotkeys();
        }
        let label = crate::config::hotkey_label(chord);
        if chord.trim().is_empty() {
            self.show_toast(format!("Cleared shortcut for {}", action.label()), false);
        } else {
            self.show_toast(format!("Bound {label} to {}", action.label()), false);
        }
    }

    pub fn clear_shortcut(&mut self, action: crate::config::ShortcutAction) {
        self.set_shortcut(action, "");
    }

    pub fn reset_all_shortcuts(&mut self) {
        self.config.reset_shortcuts();
        self.save_config();
        self.sync_global_hotkeys();
        self.show_toast("Shortcuts reset to defaults", false);
    }

    pub fn sync_global_hotkeys(&self) {
        if let Some(mgr) = &self.hotkey_manager {
            mgr.update(self.config.global_shortcuts_map());
        }
    }

    pub fn trigger_shortcut_action(
        &mut self,
        action: crate::config::ShortcutAction,
        tx: Option<&mut Tx>,
    ) {
        use crate::config::ShortcutAction as A;
        match action {
            A::ToggleWindow => self.toggle_window_visibility(),
            A::ToggleDock => self.toggle_dock(),
            A::ToggleCollapse => {
                if self.config.dock_mode != DockMode::Off {
                    self.set_collapsed(!self.collapsed_ui);
                } else {
                    self.toggle_dock();
                }
            }
            A::CycleDockEdge => {
                let next = self.config.dock_mode.next_cycle();
                self.config.dock_pinned = next != DockMode::Off;
                self.shared
                    .dock_pinned
                    .store(self.config.dock_pinned, Ordering::Relaxed);
                self.set_dock_mode(next);
                self.show_toast(next.menu_label(), false);
            }
            A::CommandPalette => {
                if self.palette_open {
                    self.close_palette();
                } else {
                    self.open_palette();
                }
            }
            A::ToggleSidebar => {
                self.sidebar_open = !self.sidebar_open;
                self.sync_webview(self.route == Route::Browser);
            }
            A::TogglePin => {
                let next = !self.config.always_on_top;
                self.set_pinned(next);
                self.show_toast(
                    if next { "Always on top enabled" } else { "Always on top disabled" },
                    false,
                );
            }
            A::OpenDownloads => {
                let dir = cache::resolve_downloads_dir(self.config.override_root_opt());
                if let Err(e) = cache::open_folder_sync(&dir) {
                    self.show_toast(e, true);
                }
            }
            A::NewNote => {
                self.create_new_note();
                if let Some(t) = tx {
                    self.navigate(Route::Notes, t);
                } else {
                    self.route = Route::Notes;
                }
            }
            A::OpenSettings
            | A::GoHome
            | A::GoMedia
            | A::GoNotes
            | A::GoBrowser
            | A::GoFonts
            | A::GoRemoveBg
            | A::GoConvert
            | A::GoSfx
            | A::GoMusic
            | A::GoVideo => {
                let target = match action {
                    A::OpenSettings => Route::Settings(SettingsTab::General),
                    A::GoHome => Route::Home,
                    A::GoMedia => Route::Media,
                    A::GoNotes => Route::Notes,
                    A::GoBrowser => Route::Browser,
                    A::GoFonts => Route::Fonts,
                    A::GoRemoveBg => Route::RemoveBg,
                    A::GoConvert => Route::VideoConvert,
                    A::GoSfx => Route::Sfx,
                    A::GoMusic => Route::Music,
                    _ => Route::Video,
                };
                if let Some(t) = tx {
                    self.navigate(target, t);
                } else {
                    self.route = target;
                }
            }
        }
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
            PaletteAction::ToggleDock => {
                self.toggle_dock();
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
                                    "Skipped {skipped_v20} v20 app-bound cookies. Try Firefox/Waterfox/Cromite or Import file."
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

    #[cfg(test)]
    pub fn drain_runtime_events(&mut self) -> bool {
        self.drain_runtime_events_with_tx(None)
    }

    pub fn drain_runtime_events_with_tx(&mut self, mut tx: Option<&mut Tx>) -> bool {
        let mut changed = false;
        let now = Instant::now();
        let dt = now
            .saturating_duration_since(self.last_anim_tick)
            .as_secs_f32()
            .clamp(0.001, 0.05);
        self.last_anim_tick = now;
        let mut need_frame = false;
        let mut min_wake: Option<Duration> = None;
        let mut schedule_wake = |d: Duration| {
            min_wake = Some(match min_wake {
                Some(cur) => cur.min(d),
                None => d,
            });
        };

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
                    self.host_label = g.clone();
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
            || self.lightbox_id.is_some()
            || self.yt_log_open
            || self.yt_cookie_picker_open
            || self.yt_paste_cookies_open
            || self.tool_update_dialog.is_some();
        self.shared.panel_busy.store(busy_ui, Ordering::Relaxed);

        // Keep WebView2 bounds and overlay-aware visibility strictly synchronized
        // (including restoring visibility as soon as any popup/menu/dialog closes!).
        if self.route == Route::Browser {
            let want_vis = self.webview_should_be_visible();
            if self.webview.is_visible() != want_vis
                || self.webview.current_bounds() != self.browser_rect_px.get()
            {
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
                BrowserEvent::OpenInTab(url) => {
                    self.browser_url = TextEdit::new(url);
                    self.navigate_browser();
                }
                BrowserEvent::LoadingChanged(loading) => {
                    if loading {
                        if !self.browser_loading {
                            self.browser_progress_target = 0.10;
                            self.browser_progress_display = 0.0;
                            self.browser_progress_done_at = None;
                            self.browser_loading_started_at = Some(Instant::now());
                        }
                        self.browser_loading = true;
                        self.browser_error = None;
                        self.sync_webview(self.route == Route::Browser);
                    } else if self.browser_loading {
                        self.finish_browser_loading();
                    }
                }
                BrowserEvent::LoadProgress(p) => {
                    self.set_browser_progress(p);
                }
                BrowserEvent::NavigationSucceeded => {
                    self.finish_browser_loading();
                    self.browser_error = None;
                    self.sync_webview(self.route == Route::Browser);
                }
                BrowserEvent::NavigationError(info) => {
                    self.finish_browser_loading();
                    self.browser_error = Some(info);
                    self.sync_webview(false);
                }
                BrowserEvent::ProcessCrashed(info) => {
                    self.finish_browser_loading();
                    if info.fatal {
                        self.webview.destroy();
                        self.browser_error = Some(info);
                        self.sync_webview(false);
                    } else if self.webview.allow_auto_recover() {
                        self.show_toast("Tab recovered", false);
                        self.webview.reload();
                    } else {
                        self.browser_error = Some(info);
                        self.sync_webview(false);
                    }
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
                BrowserEvent::DragReady(path) => {
                    self.shared.dragging.store(true, Ordering::Relaxed);
                    self.webview.start_file_drag(path);
                }
                BrowserEvent::DragEnded => {
                    self.shared.dragging.store(false, Ordering::Relaxed);
                    if let Ok(mut g) = self.shared.dock_rt.lock() {
                        g.leave_since = Some(Instant::now());
                    }
                }
                BrowserEvent::Error(err) => {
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
                if let Some(img) = self.thumbs.remove(&id) {
                    if let Some(ic) = &self.image_cache {
                        ic.evict(img.id());
                    }
                }
                self.thumb_anims.remove(&id);
                self.thumb_loaded_at.remove(&id);
                self.thumb_last_used.remove(&id);
                self.thumb_failed.insert(id);
            }
            changed = true;
        }

        // Wall-clock shimmer phase (smooth at 30/60/144Hz and under CPU pressure).
        let any_busy = self.searching
            || !self.thumb_loading.is_empty()
            || self
                .results
                .iter()
                .any(|it| it.cache_state == CacheState::Downloading);
        if any_busy && self.route == Route::Media {
            self.shimmer_phase = (self.shimmer_epoch.elapsed().as_secs_f32() * 0.85) % 1.0;
            changed = true;
            need_frame = true;
        }

        // Smooth determinate browser loading bar (conservative trickle + exponential lerp + fade).
        if self.browser_loading {
            if let Some(started) = self.browser_loading_started_at {
                let elapsed = started.elapsed().as_secs_f32();
                // Gentle trickle only while stuck waiting for server headers/subresources.
                if self.browser_progress_target < 0.28 {
                    self.browser_progress_target =
                        (self.browser_progress_target + dt * 0.14 * (0.28 - self.browser_progress_target))
                            .min(0.28);
                } else if self.browser_progress_target < 0.68 && elapsed > 0.4 {
                    self.browser_progress_target =
                        (self.browser_progress_target + dt * 0.08 * (0.68 - self.browser_progress_target))
                            .min(0.68);
                } else if self.browser_progress_target < 0.90 && elapsed > 1.0 {
                    self.browser_progress_target =
                        (self.browser_progress_target + dt * 0.03 * (0.90 - self.browser_progress_target))
                            .min(0.90);
                }
            }
            let prev_a = self.browser_progress_alpha;
            let prev_p = self.browser_progress_display;
            self.browser_progress_alpha =
                (self.browser_progress_alpha + (1.0 - self.browser_progress_alpha) * (1.0 - (-dt * 14.0).exp()))
                    .clamp(0.0, 1.0);
            self.browser_progress_display +=
                (self.browser_progress_target - self.browser_progress_display)
                    * (1.0 - (-dt * 9.5).exp());
            if (self.browser_progress_alpha - prev_a).abs() > 0.0005
                || (self.browser_progress_display - prev_p).abs() > 0.0005
            {
                changed = true;
            }
            need_frame = true;
        } else if self.browser_progress_alpha > 0.004 {
            // Smoothly finish to 100%, pause ~140ms so users see completion, then fade out.
            let prev_a = self.browser_progress_alpha;
            let prev_p = self.browser_progress_display;
            self.browser_progress_display +=
                (1.0 - self.browser_progress_display) * (1.0 - (-dt * 18.0).exp());
            let hold_done = self
                .browser_progress_done_at
                .map(|at| at.elapsed() >= Duration::from_millis(140))
                .unwrap_or(true);
            if hold_done && self.browser_progress_display >= 0.96 {
                self.browser_progress_alpha =
                    (self.browser_progress_alpha - dt * 3.8).max(0.0);
                if self.browser_progress_alpha <= 0.004 {
                    self.browser_progress_alpha = 0.0;
                    self.browser_progress_display = 0.0;
                    self.browser_progress_target = 0.0;
                    self.browser_progress_done_at = None;
                }
            }
            if (self.browser_progress_alpha - prev_a).abs() > 0.0005
                || (self.browser_progress_display - prev_p).abs() > 0.0005
                || self.browser_progress_alpha == 0.0
            {
                changed = true;
            }
            if self.browser_progress_alpha > 0.004 {
                need_frame = true;
            }
        }

        // Prune completed thumbnail fade-ins (220ms ease-out).
        if !self.thumb_loaded_at.is_empty() {
            self.thumb_loaded_at
                .retain(|_, at| at.elapsed() < Duration::from_millis(260));
            if !self.thumb_loaded_at.is_empty() && self.route == Route::Media {
                changed = true;
                need_frame = true;
            }
        }
        // Automatically fetch previews for newly filtered fonts while browsing Fonts.
        if self.route == Route::Fonts {
            let sig = format!("{:?}|{}", self.font_category, self.font_search.text.trim());
            if sig != self.font_last_preview_sig {
                self.font_last_preview_sig = sig;
                self.ensure_visible_font_previews();
            }
        }

        // Prune completed font preview fade-ins (240ms ease-out).
        if !self.font_preview_loaded_at.is_empty() {
            self.font_preview_loaded_at
                .retain(|_, at| at.elapsed() < Duration::from_millis(280));
            if !self.font_preview_loaded_at.is_empty() && self.route == Route::Fonts {
                changed = true;
                need_frame = true;
            }
        }
        if let Some(sp_at) = self.font_specimen_loaded_at {
            if sp_at.elapsed() < Duration::from_millis(280) {
                changed = true;
                need_frame = true;
            } else {
                self.font_specimen_loaded_at = None;
            }
        }
        if let Some(lb_at) = self.lightbox_loaded_at {
            if lb_at.elapsed() < Duration::from_millis(260) {
                changed = true;
                need_frame = true;
            } else {
                self.lightbox_loaded_at = None;
            }
        }

        if !self.cached_flash.is_empty() {
            self.cached_flash
                .retain(|_, at| at.elapsed() < Duration::from_secs(2));
            if !self.cached_flash.is_empty() || changed {
                changed = true;
                if !self.cached_flash.is_empty() {
                    need_frame = true;
                }
            }
        }

        // Toast animation lifecycle:
        // 0..420ms: smooth slide-up + fade-in
        // error toasts linger 6000ms so users can read or copy them; others 3000ms.
        if let Some((_, is_err, at)) = self.toast {
            let total_ms: u128 = if is_err { 6000 } else { 3000 };
            let fade_start = total_ms - 320;
            let elapsed = at.elapsed();
            let ms = elapsed.as_millis();
            if ms >= total_ms {
                self.toast = None;
                changed = true;
            } else if ms < 450 || ms >= fade_start.saturating_sub(30) {
                changed = true;
                need_frame = true;
            } else {
                schedule_wake(Duration::from_millis((fade_start - ms).max(16) as u64));
            }
        }

        if let Some((tab, since)) = self.nav_hold {
            let el = since.elapsed();
            if self.nav_lifted != Some(tab) {
                if el >= Duration::from_millis(1000) {
                    self.nav_lifted = Some(tab);
                    changed = true;
                } else {
                    schedule_wake(Duration::from_millis(1000) - el);
                }
            }
        }

        // Sync live audio playback snapshot for smooth 60fps row-background & bottom-bar sweep.
        let prev_status = self.audio_snap.status.clone();
        let prev_id = self.audio_snap.active_id.clone();
        let prev_err = self.audio_snap.error.clone();
        let prev_frac = self.audio_snap.progress_frac();
        let next_snap = self.audio_player.snapshot();
        if next_snap.status != prev_status
            || next_snap.active_id != prev_id
            || next_snap.error != prev_err
        {
            if let Some(err) = &next_snap.error {
                self.show_toast(err.clone(), true);
            }
            if prev_status != PlaybackStatus::Idle && next_snap.status == PlaybackStatus::Idle {
                if let Some(pid) = prev_id.clone() {
                    let final_frac = if next_snap.ended_naturally { 1.0 } else { prev_frac };
                    self.sfx_fade = Some((pid, final_frac, Instant::now()));
                    need_frame = true;
                }
            } else if next_snap.status == PlaybackStatus::Playing {
                self.sfx_fade = None;
            }
            self.audio_snap = next_snap;
            changed = true;
        } else if next_snap.status == PlaybackStatus::Playing {
            self.audio_snap = next_snap;
            if matches!(self.route, Route::Sfx | Route::Music | Route::Video) {
                changed = true;
                need_frame = true;
            } else {
                schedule_wake(Duration::from_millis(120));
            }
        }

        // Smooth fade-out timer for the SFX progress bar after a sound finishes or stops.
        if let Some((_, frac, ended_at)) = self.sfx_fade.as_ref() {
            let hold = if *frac >= 0.995 { 0.12 } else { 0.0 };
            let total = hold + 0.48;
            if ended_at.elapsed().as_secs_f32() >= total {
                self.sfx_fade = None;
                changed = true;
            } else if matches!(self.route, Route::Sfx | Route::Music | Route::Video) {
                changed = true;
                need_frame = true;
            } else {
                schedule_wake(Duration::from_millis(40));
            }
        }

        // Smooth yt-dlp waveform progress lerp & continuous wave ripple while active.
        if self.yt_busy || self.yt_installing {
            let target = if self.yt_installing {
                self.yt_install_progress
            } else {
                self.yt_progress_target
            };
            self.yt_progress_display += (target - self.yt_progress_display)
                * (1.0 - (-dt * 8.5).exp());
            if matches!(self.route, Route::Music | Route::Video) {
                changed = true;
                need_frame = true;
            }
        } else if (self.yt_progress_display - self.yt_progress_target).abs() > 0.002 {
            self.yt_progress_display += (self.yt_progress_target - self.yt_progress_display)
                * (1.0 - (-dt * 12.0).exp());
            if (self.yt_progress_display - self.yt_progress_target).abs() <= 0.002 {
                self.yt_progress_display = self.yt_progress_target;
            }
            changed = true;
            need_frame = true;
        }

        if let Some(copied_at) = self.yt_log_copied_at {
            let ms = copied_at.elapsed().as_millis();
            if ms >= 1600 {
                self.yt_log_copied_at = None;
                changed = true;
            } else {
                schedule_wake(Duration::from_millis((1600 - ms as u64).max(16)));
            }
        }
        if let Some(copied_at) = self.yt_err_copied_at {
            let ms = copied_at.elapsed().as_millis();
            if ms >= 1600 {
                self.yt_err_copied_at = None;
                changed = true;
            } else {
                schedule_wake(Duration::from_millis((1600 - ms as u64).max(16)));
            }
        }
        if let Some(copied_at) = self.tool_update_dialog.as_ref().and_then(|d| d.copied_at) {
            let ms = copied_at.elapsed().as_millis();
            if ms >= 1600 {
                if let Some(d) = self.tool_update_dialog.as_mut() {
                    d.copied_at = None;
                }
                changed = true;
            } else {
                schedule_wake(Duration::from_millis((1600 - ms as u64).max(16)));
            }
        }

        // Drive smooth top search bar trailing-button morph on route switches.
        let target_w = Self::search_trailing_target_w(self.route);
        let morph_elapsed = self.route_changed_at.elapsed().as_secs_f32();
        if morph_elapsed < 0.24 {
            let t = (morph_elapsed / 0.24).clamp(0.0, 1.0);
            let ease = 1.0 - (1.0 - t).powi(3);
            self.search_morph_cur_w =
                self.search_morph_from_w + (target_w - self.search_morph_from_w) * ease;
            changed = true;
            need_frame = true;
        } else if (self.search_morph_cur_w - target_w).abs() > 0.25 {
            self.search_morph_cur_w = target_w;
            changed = true;
        }

        // Drive hero-lerp item info modal open/close animation and copied badge timer.
        if let Some(modal) = self.item_info_dialog.as_mut() {
            if let Some(closing_at) = modal.closing_at {
                if closing_at.elapsed().as_secs_f32() >= 0.20 {
                    self.item_info_dialog = None;
                    changed = true;
                } else {
                    changed = true;
                    need_frame = true;
                }
            } else {
                if modal.opened_at.elapsed().as_secs_f32() < 0.30 {
                    changed = true;
                    need_frame = true;
                }
                if let Some((_, cat)) = modal.copied_field {
                    let ms = cat.elapsed().as_millis();
                    if ms >= 1500 {
                        modal.copied_field = None;
                        changed = true;
                    } else {
                        schedule_wake(Duration::from_millis((1500 - ms as u64).max(16)));
                    }
                }
            }
        }

        if let Some(tx) = tx.as_deref_mut() {
            if need_frame {
                tx.wake_after(Duration::ZERO);
            } else if let Some(d) = min_wake {
                tx.wake_after(d);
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
            self.ac_list_hovered = false;
            self.browser_url_focused = false;
        }
        if self.route == Route::Browser {
            self.sync_webview(true);
        }
    }

    pub fn close_overlay(&mut self) {
        if self.open_overlay.take().is_some() && self.route == Route::Browser {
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

    // ---- Shared tool environment detection (FFmpeg / Python rembg / yt-dlp) ----
    pub fn ensure_tool_probes(&mut self) {
        if self.vc_ffmpeg.is_some() && self.rmbg_python.is_some() && self.yt_bin.is_some() {
            self.tools_probe_done = true;
            return;
        }
        let Some(handle) = self.app_handle.clone() else {
            return;
        };
        let need_ff = self.vc_ffmpeg.is_none();
        let need_py = self.rmbg_python.is_none();
        let need_yt = self.yt_bin.is_none();
        let root_opt = self.config.override_root_opt().map(String::from);
        self.tokio_rt.spawn_blocking(move || {
            let ff = if need_ff { video_convert::detect_ffmpeg() } else { None };
            let py = if need_py { removebg::detect_rembg_python() } else { None };
            let yt = if need_yt { ytdlp::detect_ytdlp(root_opt.as_deref()) } else { None };
            handle.update_if(move |s, _| {
                s.tools_probe_done = true;
                let mut ch = true;
                if let Some((f, fp)) = ff {
                    s.vc_ffmpeg = Some(f);
                    s.vc_ffprobe = fp;
                    ch = true;
                }
                if let Some(p) = py {
                    s.rmbg_python = Some(p);
                    ch = true;
                }
                if let Some(y) = yt {
                    s.yt_bin = Some(y);
                    ch = true;
                }
                ch
            });
        });
    }

    // ---- Google Fonts Downloader ----
    pub fn ensure_font_catalog(&mut self) {
        if self.font_catalog_loaded || self.font_catalog_loading {
            return;
        }
        let Some(handle) = self.app_handle.clone() else {
            return;
        };
        self.font_catalog_loading = true;
        let http = self.http.clone();
        let root = self.config.override_root_opt().map(String::from);
        self.tokio_rt.spawn(async move {
            let res = fonts::load_catalog(&http, root.as_deref()).await;
            handle.update_if(move |s, _| {
                s.font_catalog_loading = false;
                match res {
                    Ok(list) if !list.is_empty() => {
                        s.font_catalog = list;
                        s.font_catalog_loaded = true;
                        s.font_error = None;
                        s.ensure_visible_font_previews();
                        s.ensure_font_specimen();
                    }
                    Ok(_) => {
                        s.font_catalog_loaded = true;
                    }
                    Err(e) => {
                        s.font_catalog_loaded = true;
                        s.font_error = Some(e);
                    }
                }
                true
            });
        });
    }

    pub fn filtered_fonts(&self) -> Vec<&FontFamily> {
        let q = self.font_search.text.trim().to_ascii_lowercase();
        let mut out: Vec<&FontFamily> = self
            .font_catalog
            .iter()
            .filter(|f| self.font_category.matches(&f.category))
            .filter(|f| q.is_empty() || f.family.to_ascii_lowercase().contains(&q))
            .collect();
        if !q.is_empty() {
            out.sort_by_key(|f| {
                let low = f.family.to_ascii_lowercase();
                if low == q {
                    0u8
                } else if low.starts_with(&q) {
                    1u8
                } else {
                    2u8
                }
            });
        }
        out.truncate(80);
        out
    }

    pub fn close_font_detail(&mut self) {
        self.font_detail_open = false;
    }

    pub fn select_font(&mut self, family: &str) {
        self.font_selected = Some(family.to_string());
        self.font_detail_open = true;
        self.font_error = None;
        self.font_last_dir = None;
        self.font_last_count = 0;
        self.font_last_installed = 0;
        if let Some(f) = self.font_catalog.iter().find(|x| x.family == family) {
            let defaults: Vec<u16> = f
                .weights
                .iter()
                .copied()
                .filter(|w| matches!(w, 400 | 500 | 600 | 700))
                .collect();
            self.font_weights_selected = if defaults.is_empty() {
                f.weights.clone()
            } else {
                defaults
            };
            self.font_specimen_weight = if f.weights.contains(&400) {
                400
            } else {
                f.weights.first().copied().unwrap_or(400)
            };
            if !f.has_italic {
                self.font_include_italic = false;
                self.font_specimen_italic = false;
            }
        }
        self.ensure_font_specimen();
    }

    pub fn toggle_font_weight(&mut self, weight: u16) {
        if let Some(pos) = self.font_weights_selected.iter().position(|&w| w == weight) {
            if self.font_weights_selected.len() > 1 {
                self.font_weights_selected.remove(pos);
            }
        } else {
            self.font_weights_selected.push(weight);
            self.font_weights_selected.sort_unstable();
        }
        self.font_specimen_weight = weight;
        self.ensure_font_specimen();
    }

    pub fn ensure_visible_font_previews(&mut self) {
        let names: Vec<String> = self
            .filtered_fonts()
            .into_iter()
            .take(36)
            .map(|f| f.family.clone())
            .collect();
        self.ensure_font_previews(&names);
    }

    pub fn ensure_font_previews(&mut self, families: &[String]) {
        let Some(handle) = self.app_handle.clone() else {
            return;
        };
        let root_opt = self.config.override_root_opt().map(String::from);
        let sem = self.font_preview_sem.clone();

        for family in families {
            if self.font_previews.contains_key(family)
                || self.font_preview_loading.contains(family)
                || self.font_preview_failed.contains(family)
            {
                continue;
            }
            let pref_weight = self
                .font_catalog
                .iter()
                .find(|f| f.family == *family)
                .map(|f| {
                    if f.weights.contains(&400) {
                        400
                    } else {
                        f.weights.first().copied().unwrap_or(400)
                    }
                })
                .unwrap_or(400);

            self.font_preview_loading.insert(family.clone());
            let fam = family.clone();
            let http = self.http.clone();
            let h = handle.clone();
            let sem_c = sem.clone();
            let root_c = root_opt.clone();

            self.tokio_rt.spawn(async move {
                let Ok(_permit) = sem_c.acquire_owned().await else {
                    return;
                };
                let res = fonts::fetch_and_render_preview(
                    &http,
                    &fam,
                    pref_weight,
                    false,
                    44, // 2× crisp raster for ~22pt visual specimen name
                    &fam,
                    root_c.as_deref(),
                )
                .await;
                h.update_if(move |s, _| {
                    s.font_preview_loading.remove(&fam);
                    match res {
                        Ok((png, pw, ph)) => {
                            s.ensure_image_cache();
                            if let Some(ic) = &s.image_cache {
                                let arc: Arc<[u8]> = png.into();
                                let img = ic.load(arc);
                                s.font_previews.insert(fam.clone(), (img, pw, ph));
                                s.font_preview_loaded_at.insert(fam, Instant::now());
                                return true;
                            }
                            false
                        }
                        Err(_) => {
                            s.font_preview_failed.insert(fam);
                            false
                        }
                    }
                });
            });
        }
    }

    pub fn ensure_font_specimen(&mut self) {
        let Some(family) = self.font_selected.clone() else {
            return;
        };
        let weight = self.font_specimen_weight;
        let italic = self.font_specimen_italic;
        const SAMPLE: &str = "The quick brown fox jumps over the lazy dog";
        let key = fonts::preview_cache_key(&family, weight, italic, 32, SAMPLE);
        if self.font_specimen.as_ref().is_some_and(|(k, _, _, _)| *k == key)
            || self.font_specimen_loading.as_deref() == Some(key.as_str())
        {
            return;
        }
        let Some(handle) = self.app_handle.clone() else {
            return;
        };
        self.font_specimen_loading = Some(key.clone());
        let http = self.http.clone();
        let root_opt = self.config.override_root_opt().map(String::from);
        self.tokio_rt.spawn(async move {
            let res = fonts::fetch_and_render_preview(
                &http,
                &family,
                weight,
                italic,
                32,
                SAMPLE,
                root_opt.as_deref(),
            )
            .await;
            handle.update_if(move |s, _| {
                if s.font_specimen_loading.as_deref() != Some(key.as_str()) {
                    return false;
                }
                s.font_specimen_loading = None;
                if let Ok((png, pw, ph)) = res {
                    s.ensure_image_cache();
                    if let Some(ic) = &s.image_cache {
                        let arc: Arc<[u8]> = png.into();
                        let img = ic.load(arc);
                        s.font_specimen = Some((key, img, pw, ph));
                        s.font_specimen_loaded_at = Some(Instant::now());
                        return true;
                    }
                }
                false
            });
        });
    }

    pub fn download_selected_font(&mut self, install_after: bool) {
        if self.font_downloading {
            return;
        }
        let Some(family) = self.font_selected.clone() else {
            return;
        };
        let Some(handle) = self.app_handle.clone() else {
            return;
        };
        let weights = if self.font_weights_selected.is_empty() {
            vec![400]
        } else {
            self.font_weights_selected.clone()
        };
        let italic = self.font_include_italic;
        let fmt = if install_after { FontFormat::Ttf } else { self.font_format };
        let http = self.http.clone();
        let root = self.config.override_root_opt().map(String::from);

        self.font_downloading = true;
        self.font_progress = 0.05;
        self.font_progress_label = family.clone();
        self.font_error = None;

        self.tokio_rt.spawn(async move {
            let h_prog = handle.clone();
            let res = fonts::download_font_family(
                &http,
                &family,
                &weights,
                italic,
                fmt,
                root.as_deref(),
                install_after,
                move |frac, label| {
                    h_prog.update_if(move |s, _| {
                        s.font_progress = frac;
                        s.font_progress_label = label;
                        true
                    });
                },
            )
            .await;

            handle.update_if(move |s, _| {
                s.font_downloading = false;
                match res {
                    Ok((dir, files, installed)) => {
                        s.font_progress = 1.0;
                        s.font_last_dir = Some(dir);
                        s.font_last_count = files.len();
                        s.font_last_installed = installed;
                        if install_after && installed > 0 {
                            s.show_toast(format!("Installed {installed} font files"), false);
                        } else {
                            s.show_toast(format!("Downloaded {} files", files.len()), false);
                        }
                    }
                    Err(e) => {
                        s.font_error = Some(e.clone());
                        s.show_toast(e, true);
                    }
                }
                true
            });
        });
    }

    // ---- Remove BG ----
    pub fn pick_rmbg_image(&mut self) {
        let owner = win32::find_self_window();
        let Some(path) = win32::pick_image_file(owner) else {
            return;
        };
        self.load_rmbg_input(path);
    }

    pub fn load_rmbg_input(&mut self, path: PathBuf) {
        self.rmbg_input_path = Some(path.clone());
        self.rmbg_output_path = None;
        self.rmbg_output_image = None;
        self.rmbg_output_dims = None;
        self.rmbg_output_size = None;
        self.rmbg_show_after = false;
        self.rmbg_error = None;
        self.rmbg_last_engine = None;

        if let Ok(bytes) = std::fs::read(&path) {
            self.rmbg_input_dims = cache::sniff_image_dimensions(&bytes);
            self.ensure_image_cache();
            if let Some(ic) = &self.image_cache {
                let arc: Arc<[u8]> = bytes.into();
                self.rmbg_input_image = Some(ic.load_scaled(arc, 640.0, 2.0));
            }
        }
        self.ensure_tool_probes();
    }

    pub fn run_rmbg(&mut self) {
        if self.rmbg_busy {
            return;
        }
        let Some(input) = self.rmbg_input_path.clone() else {
            return;
        };
        let Some(handle) = self.app_handle.clone() else {
            return;
        };
        let opts = RemoveBgOptions {
            engine: self.rmbg_engine,
            threshold: self.rmbg_threshold,
            feather: self.rmbg_feather,
            trim: self.rmbg_trim,
            fill: self.rmbg_fill,
        };
        let py = self.rmbg_python.clone();
        let ff = self.vc_ffmpeg.clone();
        let root = self.config.override_root_opt().map(String::from);

        self.rmbg_busy = true;
        self.rmbg_error = None;

        self.tokio_rt.spawn(async move {
            let res = removebg::remove_background(
                &input,
                opts,
                py.as_deref(),
                ff.as_deref(),
                root.as_deref(),
            )
            .await;

            let img_bytes = match &res {
                Ok(ok) => tokio::fs::read(&ok.output_path).await.ok(),
                Err(_) => None,
            };

            handle.update_if(move |s, _| {
                s.rmbg_busy = false;
                match res {
                    Ok(ok) => {
                        s.rmbg_output_path = Some(ok.output_path);
                        s.rmbg_output_dims = Some((ok.width, ok.height));
                        s.rmbg_output_size = Some(ok.byte_size);
                        s.rmbg_last_engine = Some(ok.engine_used);
                        s.rmbg_show_after = true;
                        s.ensure_image_cache();
                        if let (Some(bytes), Some(ic)) = (img_bytes, s.image_cache.as_ref()) {
                            let arc: Arc<[u8]> = bytes.into();
                            s.rmbg_output_image = Some(ic.load_scaled(arc, 640.0, 2.0));
                        }
                        s.show_toast(format!("Background removed ({})", ok.engine_used), false);
                    }
                    Err(e) => {
                        s.rmbg_error = Some(e.clone());
                        s.show_toast(e, true);
                    }
                }
                true
            });
        });
    }

    // ---- Video Converter ----
    pub fn pick_vc_files(&mut self) {
        let owner = win32::find_self_window();
        let paths = win32::pick_video_files(owner);
        if paths.is_empty() {
            return;
        }
        self.ensure_tool_probes();
        let Some(handle) = self.app_handle.clone() else {
            return;
        };
        for path in paths {
            if self.vc_files.iter().any(|f| f.path == path) {
                continue;
            }
            let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            self.vc_files.push(VideoQueueItem {
                path: path.clone(),
                probe: MediaProbe {
                    byte_size: size,
                    ..Default::default()
                },
                output_path: None,
                output_size: None,
                error: None,
                done: false,
            });
            let fp = self.vc_ffprobe.clone();
            let h = handle.clone();
            self.tokio_rt.spawn(async move {
                let probe = video_convert::probe_media(fp.as_deref(), &path).await;
                h.update_if(move |s, _| {
                    if let Some(it) = s.vc_files.iter_mut().find(|f| f.path == path) {
                        it.probe = probe;
                        return true;
                    }
                    false
                });
            });
        }
        self.vc_error = None;
    }

    pub fn remove_vc_file(&mut self, idx: usize) {
        if !self.vc_busy && idx < self.vc_files.len() {
            self.vc_files.remove(idx);
        }
    }

    pub fn clear_vc_files(&mut self) {
        if !self.vc_busy {
            self.vc_files.clear();
            self.vc_progress = 0.0;
            self.vc_speed = None;
            self.vc_error = None;
        }
    }

    pub fn cancel_vc_convert(&mut self) {
        self.vc_cancel.store(true, Ordering::Relaxed);
    }

    pub fn start_vc_convert(&mut self) {
        if self.vc_busy || self.vc_files.is_empty() {
            return;
        }
        let Some(ffmpeg) = self.vc_ffmpeg.clone() else {
            self.vc_error = Some("FFmpeg not found".into());
            self.show_toast("FFmpeg not found", true);
            return;
        };
        let Some(handle) = self.app_handle.clone() else {
            return;
        };
        let opts = ConvertOptions {
            format: self.vc_format,
            codec: self.vc_codec,
            resolution: self.vc_resolution,
            quality: self.vc_quality,
            fps: self.vc_fps,
            mute: self.vc_mute,
        };
        let root = self.config.override_root_opt().map(String::from);
        let jobs: Vec<(usize, PathBuf, f64)> = self
            .vc_files
            .iter()
            .enumerate()
            .map(|(i, f)| (i, f.path.clone(), f.probe.duration_secs))
            .collect();

        let cancel = Arc::new(AtomicBool::new(false));
        self.vc_cancel = cancel.clone();
        self.vc_busy = true;
        self.vc_progress = 0.0;
        self.vc_speed = None;
        self.vc_active_idx = 0;
        self.vc_error = None;
        for f in &mut self.vc_files {
            f.done = false;
            f.error = None;
            f.output_path = None;
            f.output_size = None;
        }

        self.tokio_rt.spawn(async move {
            let total = jobs.len().max(1) as f32;
            let mut ok_count = 0usize;
            for (idx, path, dur) in jobs {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let out_path = video_convert::output_path_for(&path, opts.format, root.as_deref());
                let h_prog = handle.clone();
                let res = video_convert::run_conversion(
                    &ffmpeg,
                    &path,
                    &out_path,
                    &opts,
                    dur,
                    cancel.clone(),
                    move |frac, speed| {
                        let overall = (idx as f32 + frac) / total;
                        h_prog.update_if(move |s, _| {
                            s.vc_active_idx = idx;
                            s.vc_progress = overall;
                            s.vc_speed = speed;
                            true
                        });
                    },
                )
                .await;

                match res {
                    Ok(size) => {
                        ok_count += 1;
                        let op = out_path.clone();
                        handle.update_if(move |s, _| {
                            if let Some(it) = s.vc_files.get_mut(idx) {
                                it.done = true;
                                it.output_path = Some(op);
                                it.output_size = Some(size);
                                it.error = None;
                                return true;
                            }
                            false
                        });
                    }
                    Err(e) => {
                        let cancelled = e == "Cancelled";
                        handle.update_if(move |s, _| {
                            if let Some(it) = s.vc_files.get_mut(idx) {
                                it.error = if cancelled { None } else { Some(e.clone()) };
                            }
                            if !cancelled {
                                s.vc_error = Some(e);
                            }
                            true
                        });
                        if cancelled {
                            break;
                        }
                    }
                }
            }

            let was_cancelled = cancel.load(Ordering::Relaxed);
            handle.update_if(move |s, _| {
                s.vc_busy = false;
                s.vc_speed = None;
                if was_cancelled {
                    s.show_toast("Conversion cancelled", false);
                } else if ok_count > 0 {
                    s.vc_progress = 1.0;
                    s.show_toast(format!("Converted {ok_count} file(s)"), false);
                }
                true
            });
        });
    }

    // ---- SFX Grabber (Myinstants) ----
    pub fn start_sfx_search(&mut self, load_more: bool) {
        if load_more {
            if self.sfx_loading || self.sfx_loading_more || !self.sfx_has_more {
                return;
            }
            self.sfx_loading_more = true;
            self.sfx_page = self.sfx_page.saturating_add(1);
        } else {
            self.sfx_search_seq = self.sfx_search_seq.wrapping_add(1);
            self.sfx_last_query = self.sfx_query.text.trim().to_string();
            self.sfx_page = 1;
            self.sfx_loading = true;
            self.sfx_loading_more = false;
            self.sfx_has_more = false;
            self.sfx_error = None;
            self.sfx_loaded_once = true;
        }
        let seq = self.sfx_search_seq;
        let query = self.sfx_last_query.clone();
        let page = self.sfx_page;
        let http = self.http.clone();
        let root_opt = self.config.override_root_opt().map(String::from);
        let Some(handle) = self.app_handle.clone() else {
            self.sfx_loading = false;
            self.sfx_loading_more = false;
            return;
        };

        self.tokio_rt.spawn(async move {
            let mut res = sfx::search_myinstants(&http, &query, page).await;
            if let Ok((ref mut items, _)) = res {
                sfx::hydrate_cached_metadata(items, root_opt.as_deref());
            }
            handle.update_if(move |s, _| {
                if s.sfx_search_seq != seq {
                    return false;
                }
                s.sfx_loading = false;
                s.sfx_loading_more = false;
                match res {
                    Ok((items, has_more)) => {
                        s.sfx_error = None;
                        s.sfx_has_more = has_more;
                        if load_more {
                            let existing: HashSet<String> =
                                s.sfx_results.iter().map(|i| i.mp3_url.clone()).collect();
                            for it in items {
                                if !existing.contains(&it.mp3_url) {
                                    s.sfx_results.push(it);
                                }
                            }
                        } else {
                            s.sfx_results = items;
                        }
                    }
                    Err(e) => {
                        s.sfx_error = Some(e);
                        s.sfx_has_more = false;
                    }
                }
                true
            });
        });
    }

    /// Returns `(progress_frac, opacity)` for an SFX item's progress bar (live or fading out).
    pub fn sfx_display_progress(&self, id: &str) -> (f32, f32) {
        if self.audio_snap.is_active(id) {
            return (self.audio_snap.progress_frac(), 1.0);
        }
        if let Some((fid, frac, ended_at)) = &self.sfx_fade {
            if fid == id {
                let elapsed = ended_at.elapsed().as_secs_f32();
                let hold = if *frac >= 0.995 { 0.12 } else { 0.0 };
                let fade_dur = 0.48;
                if elapsed <= hold {
                    return (*frac, 1.0);
                }
                let t = ((elapsed - hold) / fade_dur).clamp(0.0, 1.0);
                // Smooth cubic ease-out dissolve.
                let alpha = (1.0 - t).powi(3);
                return (*frac, alpha);
            }
        }
        (0.0, 0.0)
    }

    #[allow(dead_code)]
    pub fn stop_audio(&mut self) {
        if self.audio_snap.status != PlaybackStatus::Idle {
            if let Some(pid) = self.audio_snap.active_id.clone() {
                self.sfx_fade = Some((pid, self.audio_snap.progress_frac(), Instant::now()));
            }
            self.audio_snap.status = PlaybackStatus::Idle;
            self.audio_snap.active_id = None;
            self.audio_snap.ended_naturally = false;
            self.audio_player.stop();
        }
    }

    /// Synchronously resolves an SFX file for OS drag-out, caching & SHA-256 hashing on demand
    /// so even the very first drag of an uncached sound succeeds with a real local MP3 file.
    pub fn cache_sfx_for_drag_sync(&self, item: &SfxItem) -> Option<std::path::PathBuf> {
        if let Some(p) = item.saved_path.as_ref().filter(|p| p.is_file()) {
            return Some(p.clone());
        }
        if let Some(p) = item.cached_path.as_ref().filter(|p| p.is_file()) {
            return Some(p.clone());
        }
        let root_opt = self.config.override_root_opt().map(String::from);
        if let Some((p, size, dur, sha)) =
            sfx::lookup_sfx_cached_sync(&item.mp3_url, &item.title, root_opt.as_deref())
        {
            if let Some(handle) = self.app_handle.clone() {
                let id = item.id.clone();
                let pc = p.clone();
                self.tokio_rt.spawn(async move {
                    handle.update_if(move |s, _| {
                        if let Some(it) = s.sfx_results.iter_mut().find(|x| x.id == id) {
                            it.cached_path = Some(pc);
                            it.byte_size = Some(size);
                            if dur.is_some() {
                                it.duration_ms = dur;
                            }
                            it.sha256 = Some(sha);
                            return true;
                        }
                        false
                    });
                });
            }
            return Some(p);
        }

        let http = self.http.clone();
        let url = item.mp3_url.clone();
        let title = item.title.clone();
        let res = self.tokio_rt.block_on(async move {
            tokio::time::timeout(
                Duration::from_secs(6),
                sfx::ensure_sfx_cached(&http, &url, &title, root_opt.as_deref()),
            )
            .await
        });

        match res {
            Ok(Ok((p, size, dur, sha))) => {
                if let Some(handle) = self.app_handle.clone() {
                    let id = item.id.clone();
                    let pc = p.clone();
                    self.tokio_rt.spawn(async move {
                        handle.update_if(move |s, _| {
                            if let Some(it) = s.sfx_results.iter_mut().find(|x| x.id == id) {
                                it.cached_path = Some(pc);
                                it.byte_size = Some(size);
                                if dur.is_some() {
                                    it.duration_ms = dur;
                                }
                                it.sha256 = Some(sha);
                                return true;
                            }
                            false
                        });
                    });
                }
                Some(p)
            }
            _ => {
                if let Some(handle) = self.app_handle.clone() {
                    self.tokio_rt.spawn(async move {
                        handle.update_if(move |s, _| {
                            s.show_toast("Failed to cache sound for drag", true);
                            true
                        });
                    });
                }
                None
            }
        }
    }

    pub fn toggle_sfx_play(&mut self, id: &str) {
        if self.audio_snap.active_id.as_deref() == Some(id) {
            match self.audio_snap.status {
                PlaybackStatus::Playing => {
                    self.audio_player.pause();
                    return;
                }
                PlaybackStatus::Paused => {
                    self.sfx_fade = None;
                    self.audio_player.resume();
                    return;
                }
                PlaybackStatus::Idle => {}
            }
        }

        let Some(item) = self.sfx_results.iter().find(|it| it.id == id).cloned() else {
            return;
        };
        let root_opt = self.config.override_root_opt().map(String::from);
        if let Some((path, size, dur, sha)) =
            sfx::lookup_sfx_cached_sync(&item.mp3_url, &item.title, root_opt.as_deref())
        {
            if let Some(it) = self.sfx_results.iter_mut().find(|x| x.id == id) {
                it.cached_path = Some(path.clone());
                it.byte_size = Some(size);
                if dur.is_some() {
                    it.duration_ms = dur;
                }
                it.sha256 = Some(sha);
            }
            self.sfx_fade = None;
            self.audio_player.play(item.id, path, dur.or(item.duration_ms));
            return;
        }
        if self.sfx_fetching_id.as_deref() == Some(id) {
            return;
        }
        let Some(handle) = self.app_handle.clone() else {
            return;
        };
        let auto_cache = self.config.sfx_auto_cache;
        self.sfx_fetching_id = Some(id.to_string());
        self.sfx_pending_play_id = Some(id.to_string());
        let http = self.http.clone();
        self.tokio_rt.spawn(async move {
            let res = if auto_cache {
                sfx::ensure_sfx_cached(&http, &item.mp3_url, &item.title, root_opt.as_deref())
                    .await
                    .map(|(p, sz, d, sha)| (p, sz, d, Some(sha), true))
            } else {
                // Stream to temp dir without writing permanently to SfxCache.
                let temp_dir = std::env::temp_dir().join("ppsidecar_sfx_stream");
                let _ = tokio::fs::create_dir_all(&temp_dir).await;
                let tmp_path = temp_dir.join(format!("{}.mp3", sfx::sfx_url_key(&item.mp3_url)));
                let fetched = http
                    .get(&item.mp3_url)
                    .header("User-Agent", crate::providers::BROWSER_UA)
                    .timeout(std::time::Duration::from_secs(20))
                    .send()
                    .await;
                match fetched {
                    Ok(resp) if resp.status().is_success() => match resp.bytes().await {
                        Ok(bytes) => {
                            let sz = bytes.len() as u64;
                            let dur = sfx::estimate_mp3_duration_ms(&bytes);
                            match tokio::fs::write(&tmp_path, &bytes).await {
                                Ok(()) => Ok((tmp_path, sz, dur, None, false)),
                                Err(e) => Err(format!("Temp write failed: {e}")),
                            }
                        }
                        Err(e) => Err(format!("SFX stream error: {e}")),
                    },
                    Ok(resp) => Err(format!("SFX returned HTTP {}", resp.status().as_u16())),
                    Err(e) => Err(format!("SFX request failed: {e}")),
                }
            };
            handle.update_if(move |s, _| {
                if s.sfx_fetching_id.as_deref() == Some(item.id.as_str()) {
                    s.sfx_fetching_id = None;
                }
                let want_play = s.sfx_pending_play_id.as_deref() == Some(item.id.as_str());
                if want_play {
                    s.sfx_pending_play_id = None;
                }
                match res {
                    Ok((path, size, dur, sha, cached)) => {
                        if let Some(it) = s.sfx_results.iter_mut().find(|x| x.id == item.id) {
                            if cached {
                                it.cached_path = Some(path.clone());
                            }
                            it.byte_size = Some(size);
                            if dur.is_some() {
                                it.duration_ms = dur;
                            }
                            if sha.is_some() {
                                it.sha256 = sha;
                            }
                        }
                        if want_play {
                            s.sfx_fade = None;
                            s.audio_player.play(item.id, path, dur);
                        }
                    }
                    Err(e) => {
                        s.show_toast(e, true);
                    }
                }
                true
            });
        });
    }

    pub fn save_sfx_item(&mut self, id: &str) {
        let Some(item) = self.sfx_results.iter().find(|it| it.id == id).cloned() else {
            return;
        };
        let root_opt = self.config.override_root_opt().map(String::from);
        if let Some((cached, size, dur, sha)) =
            sfx::lookup_sfx_cached_sync(&item.mp3_url, &item.title, root_opt.as_deref())
        {
            if let Some(it) = self.sfx_results.iter_mut().find(|x| x.id == id) {
                it.cached_path = Some(cached.clone());
                it.byte_size = Some(size);
                if dur.is_some() {
                    it.duration_ms = dur;
                }
                it.sha256 = Some(sha);
            }
            match sfx::save_sfx_to_downloads(&cached, &item.title, root_opt.as_deref()) {
                Ok(dest) => {
                    if let Some(it) = self.sfx_results.iter_mut().find(|x| x.id == id) {
                        it.saved_path = Some(dest.clone());
                    }
                    self.show_toast(
                        format!(
                            "Saved {}",
                            dest.file_name().and_then(|n| n.to_str()).unwrap_or("SFX")
                        ),
                        false,
                    );
                }
                Err(e) => self.show_toast(e, true),
            }
            return;
        }
        if self.sfx_saving_id.as_deref() == Some(id) {
            return;
        }
        let Some(handle) = self.app_handle.clone() else {
            return;
        };
        self.sfx_saving_id = Some(id.to_string());
        let http = self.http.clone();
        self.tokio_rt.spawn(async move {
            let res = sfx::ensure_sfx_cached(&http, &item.mp3_url, &item.title, root_opt.as_deref()).await;
            handle.update_if(move |s, _| {
                if s.sfx_saving_id.as_deref() == Some(item.id.as_str()) {
                    s.sfx_saving_id = None;
                }
                match res {
                    Ok((cached, size, dur, sha)) => {
                        let saved = sfx::save_sfx_to_downloads(&cached, &item.title, root_opt.as_deref());
                        if let Some(it) = s.sfx_results.iter_mut().find(|x| x.id == item.id) {
                            it.cached_path = Some(cached);
                            it.byte_size = Some(size);
                            if dur.is_some() {
                                it.duration_ms = dur;
                            }
                            it.sha256 = Some(sha);
                            if let Ok(ref dest) = saved {
                                it.saved_path = Some(dest.clone());
                            }
                        }
                        match saved {
                            Ok(dest) => s.show_toast(
                                format!(
                                    "Saved {}",
                                    dest.file_name().and_then(|n| n.to_str()).unwrap_or("SFX")
                                ),
                                false,
                            ),
                            Err(e) => s.show_toast(e, true),
                        }
                    }
                    Err(e) => s.show_toast(e, true),
                }
                true
            });
        });
    }

    pub fn toggle_yt_preview_play(&mut self, id: &str) {
        if self.audio_snap.active_id.as_deref() == Some(id) {
            match self.audio_snap.status {
                PlaybackStatus::Playing => {
                    self.audio_player.pause();
                    return;
                }
                PlaybackStatus::Paused => {
                    self.audio_player.resume();
                    return;
                }
                PlaybackStatus::Idle => {}
            }
        }
        let Some((it, _)) = self.yt_finished.iter().find(|(x, _)| x.id == id) else {
            return;
        };
        if it.is_audio && it.path.exists() {
            let hint_ms = it.duration_secs.map(|d| (d * 1000.0).round() as u64);
            self.audio_player.play(it.id.clone(), it.path.clone(), hint_ms);
        }
    }

    // ---- yt-dlp Music & Video Grabber ----
    pub fn paste_yt_url(&mut self) {
        if let Some(clip) = win32::paste_text_from_clipboard() {
            let trimmed = clip.trim();
            if !trimmed.is_empty() {
                self.yt_url = TextEdit::new(trimmed.to_string());
                self.yt_error = None;
                return;
            }
        }
        self.show_toast("Clipboard is empty", false);
    }

    pub fn install_ytdlp(&mut self) {
        if self.yt_installing {
            return;
        }
        let Some(handle) = self.app_handle.clone() else {
            return;
        };
        self.yt_installing = true;
        self.yt_install_progress = 0.02;
        self.yt_progress_display = 0.0;
        self.yt_phase = "Downloading yt-dlp".into();
        self.yt_error = None;
        self.push_yt_log("Installing official yt-dlp.exe from GitHub Releases…".into());

        let http = self.http.clone();
        let root_opt = self.config.override_root_opt().map(String::from);
        self.tokio_rt.spawn(async move {
            let hp = handle.clone();
            let res = ytdlp::install_ytdlp_binary(&http, root_opt.as_deref(), move |frac, msg| {
                hp.update_if(move |s, _| {
                    s.yt_install_progress = frac;
                    s.yt_phase = msg;
                    true
                });
            })
            .await;
            handle.update_if(move |s, _| {
                s.yt_installing = false;
                match res {
                    Ok(path) => {
                        s.yt_bin = Some(path.clone());
                        s.yt_install_progress = 1.0;
                        s.yt_progress_target = 1.0;
                        s.yt_phase = "yt-dlp ready".into();
                        s.push_yt_log(format!("Installed yt-dlp at {path}"));
                        s.show_toast("yt-dlp installed", false);
                    }
                    Err(e) => {
                        s.yt_error = Some(e.clone());
                        s.yt_phase = "Install failed".into();
                        s.push_yt_log(format!("ERROR: {e}"));
                        s.show_toast(e, true);
                    }
                }
                true
            });
        });
    }

    pub fn push_yt_log(&mut self, line: String) {
        self.yt_log.push(line);
        if self.yt_log.len() > 3000 {
            let drop_n = self.yt_log.len() - 3000;
            self.yt_log.drain(0..drop_n);
        }
    }

    pub fn active_yt_log_lines(&self) -> &[String] {
        if self.yt_log_viewing_title.is_some() {
            &self.yt_log_viewing_lines
        } else {
            &self.yt_log
        }
    }

    pub fn clear_yt_log(&mut self) {
        if self.yt_log_viewing_title.is_some() {
            self.yt_log_viewing_title = None;
            self.yt_log_viewing_lines.clear();
        } else {
            self.yt_log.clear();
        }
    }

    pub fn open_yt_session_log(&mut self) {
        self.yt_log_viewing_title = None;
        self.yt_log_viewing_lines.clear();
        self.yt_log_open = true;
        self.sync_webview(false);
    }

    pub fn open_yt_item_log(&mut self, idx: usize) {
        let Some((item, _)) = self.yt_finished.get(idx) else {
            return;
        };
        if !item.log_tail.is_empty() {
            self.yt_log_viewing_title = Some(item.title.clone());
            self.yt_log_viewing_lines = item.log_tail.clone();
        } else if let Some(err) = &item.error {
            self.yt_log_viewing_title = Some(item.title.clone());
            self.yt_log_viewing_lines = vec![
                format!("URL: {}", item.source_url),
                format!("ERROR: {err}"),
            ];
        } else {
            self.yt_log_viewing_title = None;
            self.yt_log_viewing_lines.clear();
        }
        self.yt_log_open = true;
        self.sync_webview(false);
    }

    pub fn copy_yt_log(&mut self) {
        let lines = self.active_yt_log_lines();
        if lines.is_empty() {
            return;
        }
        let text = lines.join("\r\n");
        let ok = win32::copy_text_to_clipboard(&text).is_ok();
        if ok {
            self.yt_log_copied_at = Some(Instant::now());
            self.show_toast("Log copied", false);
        } else {
            self.copy_to_clipboard(&text, "Log copied");
            self.yt_log_copied_at = Some(Instant::now());
        }
    }

    pub fn copy_yt_error(&mut self) {
        let Some(err) = self.yt_error.clone() else {
            return;
        };
        let ok = win32::copy_text_to_clipboard(&err).is_ok();
        if ok {
            self.yt_err_copied_at = Some(Instant::now());
            self.show_toast("Error copied", false);
        } else {
            self.copy_to_clipboard(&err, "Error copied");
            self.yt_err_copied_at = Some(Instant::now());
        }
    }

    pub fn set_ytdlp_cookies_browser(&mut self, browser: crate::config::YtCookiesBrowser) {
        if self.config.ytdlp_cookies_browser != browser {
            self.config.ytdlp_cookies_profile.clear();
            self.yt_cookies_profile_edit = TextEdit::new("");
        }
        self.config.ytdlp_cookies_browser = browser;
        self.yt_cookie_test_result = None;
        self.save_config();
        self.sync_yt_cmd_preview();
        self.refresh_yt_browser_state();
    }

    pub fn refresh_yt_browser_state(&mut self) {
        let browser = self.config.ytdlp_cookies_browser;
        let custom_dir = if browser == config::YtCookiesBrowser::CustomProfile {
            Some(self.config.ytdlp_cookies_profile.clone())
        } else {
            None
        };
        let Some(handle) = self.app_handle.clone() else {
            self.yt_installed_browsers = crate::tools::ytdlp_browsers::detect_installed_browsers();
            self.yt_browser_profiles = crate::tools::ytdlp_browsers::discover_browser_profiles(
                browser,
                custom_dir.as_deref(),
            );
            return;
        };
        self.tokio_rt.spawn_blocking(move || {
            let installed = crate::tools::ytdlp_browsers::detect_installed_browsers();
            let profiles = crate::tools::ytdlp_browsers::discover_browser_profiles(
                browser,
                custom_dir.as_deref(),
            );
            handle.update_if(move |s, _| {
                s.yt_installed_browsers = installed;
                if s.config.ytdlp_cookies_browser == browser {
                    s.yt_browser_profiles = profiles;
                }
                true
            });
        });
    }

    pub fn set_ytdlp_cookies_profile(&mut self, profile: &str) {
        self.config.ytdlp_cookies_profile = profile.trim().to_string();
        self.yt_cookies_profile_edit = TextEdit::new(self.config.ytdlp_cookies_profile.clone());
        self.yt_cookie_test_result = None;
        self.save_config();
        if self.config.ytdlp_cookies_browser == config::YtCookiesBrowser::CustomProfile {
            self.refresh_yt_browser_state();
        }
    }

    pub fn set_ytdlp_cookies_container(&mut self, val: &str) {
        self.config.ytdlp_cookies_container = val.trim().to_string();
        self.yt_cookie_test_result = None;
        self.save_config();
    }

    pub fn pick_ytdlp_cookies_file(&mut self) {
        let hwnd = win32::find_self_window();
        if let Some(p) = win32::pick_cookies_txt_file(hwnd) {
            let ps = p.to_string_lossy().to_string();
            self.config.ytdlp_cookies_browser = config::YtCookiesBrowser::CookiesFile;
            self.config.ytdlp_cookies_file = ps.clone();
            self.yt_cookies_file_edit = TextEdit::new(ps);
            self.yt_cookie_test_result = None;
            self.save_config();
            self.test_ytdlp_cookies();
        }
    }

    pub fn apply_ytdlp_cookies_file(&mut self) {
        self.config.ytdlp_cookies_file = self.yt_cookies_file_edit.text.trim().to_string();
        self.yt_cookie_test_result = None;
        self.save_config();
    }

    pub fn save_pasted_ytdlp_cookies(&mut self) {
        let raw = self.yt_paste_cookies_edit.text.trim().to_string();
        if raw.is_empty() {
            self.show_toast("Paste Netscape cookies.txt content first", true);
            return;
        }
        let parsed = browser::cookies::parse_netscape_cookies(&raw);
        if parsed.is_empty() {
            self.show_toast("No valid Netscape cookies detected in pasted text", true);
            return;
        }
        let dest = cache::app_data_root(self.config.override_root_opt()).join("ytdlp-cookies.txt");
        if let Some(parent) = dest.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Err(e) = std::fs::write(&dest, browser::cookies::format_netscape_cookies(&parsed)) {
            self.show_toast(format!("Failed to save cookies.txt: {e}"), true);
            return;
        }
        let ps = dest.to_string_lossy().to_string();
        self.config.ytdlp_cookies_browser = config::YtCookiesBrowser::CookiesFile;
        self.config.ytdlp_cookies_file = ps.clone();
        self.yt_cookies_file_edit = TextEdit::new(ps);
        self.yt_paste_cookies_open = false;
        self.yt_paste_cookies_edit = TextEdit::new("");
        self.save_config();
        let yt_cnt = browser::cookies::count_youtube_cookies(&parsed);
        self.yt_cookie_test_result = Some((
            true,
            format!("Saved {} cookies ({yt_cnt} YouTube/Google)", parsed.len()),
        ));
        self.show_toast(format!("Saved {} cookies", parsed.len()), false);
    }

    pub fn pick_ytdlp_custom_profile_folder(&mut self) {
        let hwnd = win32::find_self_window();
        if let Some(dir) = win32::pick_folder(hwnd, "Select browser profile or User Data folder") {
            let ds = dir.to_string_lossy().to_string();
            self.config.ytdlp_cookies_browser = config::YtCookiesBrowser::CustomProfile;
            self.config.ytdlp_cookies_profile = ds.clone();
            self.yt_cookies_profile_edit = TextEdit::new(ds);
            self.yt_cookie_test_result = None;
            self.save_config();
            self.refresh_yt_browser_state();
            self.test_ytdlp_cookies();
        }
    }

    pub fn pick_ytdlp_output_folder(&mut self) {
        let hwnd = win32::find_self_window();
        if let Some(dir) = win32::pick_folder(hwnd, "Select yt-dlp download folder") {
            let ds = dir.to_string_lossy().to_string();
            self.config.ytdlp_output_dir = ds.clone();
            self.yt_output_dir_edit = TextEdit::new(ds);
            self.save_config();
        }
    }

    pub fn test_ytdlp_cookies(&mut self) {
        if self.yt_cookie_test_busy {
            return;
        }
        let browser = self.config.ytdlp_cookies_browser;
        let profile = self.config.ytdlp_cookies_profile.clone();
        let file = self.config.ytdlp_cookies_file.clone();
        let container = self.config.ytdlp_cookies_container.clone();
        let Some(handle) = self.app_handle.clone() else {
            let rep = crate::tools::ytdlp_browsers::test_cookie_config(
                browser, &profile, &file, &container,
            );
            self.yt_cookie_test_result = Some((rep.ok, rep.summary));
            return;
        };
        self.yt_cookie_test_busy = true;
        self.yt_cookie_test_result = None;
        self.tokio_rt.spawn_blocking(move || {
            let rep = crate::tools::ytdlp_browsers::test_cookie_config(
                browser, &profile, &file, &container,
            );
            handle.update_if(move |s, _| {
                s.yt_cookie_test_busy = false;
                s.yt_cookie_test_result = Some((rep.ok, rep.summary));
                true
            });
        });
    }

    pub fn reset_ytdlp_settings(&mut self) {
        let def = AppConfig::default();
        self.config.ytdlp_cookies_browser = def.ytdlp_cookies_browser;
        self.config.ytdlp_cookies_profile = def.ytdlp_cookies_profile.clone();
        self.config.ytdlp_cookies_file = def.ytdlp_cookies_file.clone();
        self.config.ytdlp_cookies_container = def.ytdlp_cookies_container.clone();
        self.config.ytdlp_default_audio_format = def.ytdlp_default_audio_format.clone();
        self.config.ytdlp_audio_quality = def.ytdlp_audio_quality.clone();
        self.config.ytdlp_default_video_quality = def.ytdlp_default_video_quality.clone();
        self.config.ytdlp_default_video_container = def.ytdlp_default_video_container.clone();
        self.config.ytdlp_prefer_mp4_compat = def.ytdlp_prefer_mp4_compat;
        self.config.ytdlp_output_dir = def.ytdlp_output_dir.clone();
        self.config.ytdlp_filename_template = def.ytdlp_filename_template.clone();
        self.config.ytdlp_custom_template = def.ytdlp_custom_template.clone();
        self.config.ytdlp_embed_metadata = def.ytdlp_embed_metadata;
        self.config.ytdlp_embed_thumbnail = def.ytdlp_embed_thumbnail;
        self.config.ytdlp_write_subtitles = def.ytdlp_write_subtitles;
        self.config.ytdlp_sub_langs = def.ytdlp_sub_langs.clone();
        self.config.ytdlp_split_chapters = def.ytdlp_split_chapters;
        self.config.ytdlp_sponsorblock = def.ytdlp_sponsorblock.clone();
        self.config.ytdlp_no_playlist = def.ytdlp_no_playlist;
        self.config.ytdlp_use_deno_js = def.ytdlp_use_deno_js;
        self.config.ytdlp_remote_ejs = def.ytdlp_remote_ejs;
        self.config.ytdlp_force_ipv4 = def.ytdlp_force_ipv4;
        self.config.ytdlp_rate_limit = def.ytdlp_rate_limit.clone();
        self.config.ytdlp_retries = def.ytdlp_retries;
        self.config.ytdlp_proxy = def.ytdlp_proxy.clone();
        self.config.ytdlp_extra_args = def.ytdlp_extra_args.clone();

        self.yt_audio_format = YtAudioFormat::Mp3;
        self.yt_video_quality = YtVideoQuality::Best;
        self.yt_video_container = YtVideoContainer::Mp4;
        self.yt_cookies_file_edit = TextEdit::new("");
        self.yt_cookies_profile_edit = TextEdit::new("");
        self.yt_cookies_container_edit = TextEdit::new("");
        self.yt_output_dir_edit = TextEdit::new("");
        self.yt_custom_tpl_edit = TextEdit::new(def.ytdlp_custom_template);
        self.yt_sub_langs_edit = TextEdit::new(def.ytdlp_sub_langs);
        self.yt_proxy_edit = TextEdit::new("");
        self.yt_extra_args_edit = TextEdit::new("");
        self.yt_cookie_test_result = None;
        self.save_config();
        self.sync_yt_cmd_preview();
        self.refresh_yt_browser_state();
        self.show_toast("yt-dlp settings reset to defaults", false);
    }

    pub fn cancel_yt_download(&mut self) {
        self.yt_cancel.store(true, Ordering::Relaxed);
    }

    pub fn open_sfx_info(&mut self, item: SfxItem, row_key: &str) {
        let origin_rect = rune::memo::layout_with(row_key, |r| {
            [r[0].to_bits(), r[1].to_bits(), r[2].to_bits(), r[3].to_bits()]
        })
        .map(|b| [
            f32::from_bits(b[0]),
            f32::from_bits(b[1]),
            f32::from_bits(b[2]),
            f32::from_bits(b[3]),
        ])
        .filter(|r| r[2] > 0.0 && r[3] > 0.0);
        self.item_info_dialog = Some(ItemInfoModal {
            kind: ItemInfoKind::Sfx(item),
            origin_rect,
            opened_at: Instant::now(),
            closing_at: None,
            copied_field: None,
        });
    }

    pub fn open_yt_info(&mut self, item: YtFinishedItem, cover: Option<Image>, row_key: &str) {
        let origin_rect = rune::memo::layout_with(row_key, |r| {
            [r[0].to_bits(), r[1].to_bits(), r[2].to_bits(), r[3].to_bits()]
        })
        .map(|b| [
            f32::from_bits(b[0]),
            f32::from_bits(b[1]),
            f32::from_bits(b[2]),
            f32::from_bits(b[3]),
        ])
        .filter(|r| r[2] > 0.0 && r[3] > 0.0);
        let need_probe = !item.failed && item.probe.is_none() && item.path.is_file();
        let probe_id = item.id.clone();
        let probe_path = item.path.clone();
        let hi_cover = item.cover_bytes.as_ref().and_then(|bytes| {
            self.ensure_image_cache();
            self.image_cache.as_ref().map(|ic| {
                let arc: Arc<[u8]> = bytes.clone().into();
                ic.load_scaled(arc, 420.0, 2.0)
            })
        }).or(cover);
        self.item_info_dialog = Some(ItemInfoModal {
            kind: ItemInfoKind::YtDlp(item, hi_cover),
            origin_rect,
            opened_at: Instant::now(),
            closing_at: None,
            copied_field: None,
        });
        if need_probe {
            if let Some(handle) = self.app_handle.clone() {
                self.tokio_rt.spawn(async move {
                    let probed = tokio::task::spawn_blocking(move || ytdlp::probe_media_info(&probe_path))
                        .await
                        .ok()
                        .flatten();
                    if let Some(probe) = probed {
                        handle.update_if(move |s, _| {
                            for (it, _) in &mut s.yt_finished {
                                if it.id == probe_id {
                                    it.probe = Some(probe.clone());
                                }
                            }
                            if let Some(modal) = &mut s.item_info_dialog {
                                if let ItemInfoKind::YtDlp(ref mut it, _) = modal.kind {
                                    if it.id == probe_id {
                                        it.probe = Some(probe);
                                    }
                                }
                            }
                            ytdlp::save_history(&s.yt_finished, s.config.override_root_opt());
                            true
                        });
                    }
                });
            }
        }
    }

    pub fn close_item_info(&mut self) {
        self.item_info_dialog = None;
    }

    pub fn copy_info_field(&mut self, field: &'static str, value: &str) {
        let _ = win32::copy_text_to_clipboard(value);
        if let Some(m) = self.item_info_dialog.as_mut() {
            m.copied_field = Some((field, Instant::now()));
        }
        self.show_toast("Copied", false);
    }

    pub fn ensure_yt_history_loaded(&mut self) {
        if self.yt_history_loaded {
            return;
        }
        self.yt_history_loaded = true;
        let root_opt = self.config.override_root_opt().map(String::from);
        let items = ytdlp::load_history(root_opt.as_deref());
        if items.is_empty() {
            return;
        }
        self.ensure_image_cache();
        for it in items {
            let cover_img = it.cover_bytes.as_ref().and_then(|bytes| {
                self.image_cache.as_ref().map(|ic| {
                    let arc: Arc<[u8]> = bytes.clone().into();
                    ic.load_scaled(arc, 120.0, 2.0)
                })
            });
            self.yt_finished.push((it, cover_img));
        }
    }

    pub fn find_existing_yt_download(&self, url: &str, opts: &YtOptions) -> Option<YtFinishedItem> {
        let media_id = ytdlp::extract_media_id(url);
        let want_audio = opts.mode == YtMode::Audio;
        let want_ext = if want_audio {
            opts.audio_format.cli()
        } else {
            opts.video_container.cli()
        };
        self.yt_finished
            .iter()
            .find(|(it, _)| {
                !it.failed
                    && it.media_id == media_id
                    && it.is_audio == want_audio
                    && it.ext.eq_ignore_ascii_case(want_ext)
                    && it.path.is_file()
            })
            .map(|(it, _)| it.clone())
    }

    pub fn retry_yt_item(&mut self, idx: usize) {
        let Some((item, _)) = self.yt_finished.get(idx).cloned() else {
            return;
        };
        if item.source_url.trim().is_empty() {
            self.show_toast("No source URL saved for this item", true);
            return;
        }
        self.yt_url = TextEdit::new(item.source_url.clone());
        self.yt_mode = if item.is_audio { YtMode::Audio } else { YtMode::Video };
        if let Some(af) = item.audio_format {
            self.yt_audio_format = af;
        }
        if let Some(vq) = item.video_quality {
            self.yt_video_quality = vq;
        }
        if let Some(vc) = item.video_container {
            self.yt_video_container = vc;
        }
        self.yt_log_open = false;
        self.item_info_dialog = None;
        self.start_yt_download_inner(true);
    }

    pub fn retry_last_yt_download(&mut self) {
        if let Some(url) = self.yt_last_failed_url.clone() {
            self.yt_url = TextEdit::new(url);
        }
        if let Some(mode) = self.yt_last_failed_mode {
            self.yt_mode = mode;
        }
        self.yt_log_open = false;
        self.start_yt_download_inner(true);
    }

    pub fn confirm_yt_redownload(&mut self) {
        self.yt_confirm_redl = None;
        self.start_yt_download_inner(true);
    }

    pub fn remove_yt_finished(&mut self, idx: usize) {
        if idx < self.yt_finished.len() {
            self.yt_finished.remove(idx);
            ytdlp::save_history(&self.yt_finished, self.config.override_root_opt());
        }
    }

    pub fn start_yt_download(&mut self) {
        self.start_yt_download_inner(false);
    }

    fn start_yt_download_inner(&mut self, force: bool) {
        if self.yt_busy || self.yt_installing {
            return;
        }
        let raw_url = self.yt_url.text.trim().to_string();
        let url = if raw_url.starts_with("http://") || raw_url.starts_with("https://") {
            raw_url
        } else if ytdlp::detect_media_link_kind(&raw_url).is_some() {
            format!("https://{raw_url}")
        } else {
            raw_url
        };
        if url.is_empty() || !(url.starts_with("http://") || url.starts_with("https://")) {
            self.yt_error = Some("Paste a valid http(s) link".into());
            return;
        }
        if ytdlp::detect_media_link_kind(&url) == Some(ytdlp::MediaLinkKind::YouTubeMusic) {
            self.yt_mode = YtMode::Audio;
        }
        let opts = YtOptions::from_config(
            &self.config,
            self.yt_mode,
            self.yt_audio_format,
            self.yt_video_quality,
            self.yt_video_container,
        );
        self.ensure_yt_history_loaded();
        if !force {
            if let Some(existing) = self.find_existing_yt_download(&url, &opts) {
                self.yt_confirm_redl = Some(existing);
                return;
            }
        }
        let Some(yt_bin) = self.yt_bin.clone() else {
            self.yt_error = Some("yt-dlp not installed".into());
            return;
        };
        let Some(handle) = self.app_handle.clone() else {
            return;
        };

        let root_opt = self.config.override_root_opt().map(String::from);
        let out_dir = ytdlp::ytdlp_output_dir_with_override(
            opts.mode,
            root_opt.as_deref(),
            Some(self.config.ytdlp_output_dir.as_str()),
        );
        let ff_path = self.vc_ffmpeg.clone();
        let http = self.http.clone();
        let media_id = ytdlp::extract_media_id(&url);
        let source_url = url.clone();

        let cancel = Arc::new(AtomicBool::new(false));
        self.yt_cancel = cancel.clone();
        self.yt_busy = true;
        self.yt_phase = "Starting".into();
        self.yt_title.clear();
        self.yt_progress_target = 0.02;
        self.yt_progress_display = 0.0;
        self.yt_speed = None;
        self.yt_eta = None;
        self.yt_error = None;
        self.yt_last_thumb_url = None;
        self.yt_last_duration = None;
        self.yt_log_viewing_title = None;
        self.yt_log_viewing_lines.clear();
        // Preserve previous run logs so failed attempts remain visible & copyable!
        if !self.yt_log.is_empty() {
            self.push_yt_log(String::new());
        }
        let mode_lbl = if opts.mode == YtMode::Audio { "Audio" } else { "Video" };
        self.push_yt_log(format!("─── {mode_lbl} · {source_url} ───"));
        self.yt_wave_epoch = Instant::now();

        let meta_slot: Arc<Mutex<(Option<String>, String, Option<f64>)>> =
            Arc::new(Mutex::new((None, String::new(), None)));
        let run_log_slot: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(vec![format!("─── {mode_lbl} · {source_url} ───")]));

        self.tokio_rt.spawn(async move {
            let h_ev = handle.clone();
            let meta_cb = meta_slot.clone();
            let log_cb = run_log_slot.clone();
            let res = ytdlp::run_ytdlp(
                &yt_bin,
                &url,
                &opts,
                &out_dir,
                ff_path.as_deref(),
                cancel.clone(),
                move |ev| {
                    if let YtStreamEvent::Meta {
                        title,
                        thumbnail_url,
                        duration_secs,
                    } = &ev
                    {
                        if let Ok(mut m) = meta_cb.lock() {
                            *m = (thumbnail_url.clone(), title.clone(), *duration_secs);
                        }
                    }
                    if let YtStreamEvent::Log(ref line) = ev {
                        if let Ok(mut lg) = log_cb.lock() {
                            lg.push(line.clone());
                            if lg.len() > 80 {
                                lg.remove(0);
                            }
                        }
                    }
                    h_ev.update_if(move |s, _| {
                        match ev {
                            YtStreamEvent::Log(line) => {
                                s.push_yt_log(line);
                            }
                            YtStreamEvent::Meta {
                                title,
                                thumbnail_url,
                                duration_secs,
                            } => {
                                s.yt_title = title;
                                s.yt_last_thumb_url = thumbnail_url;
                                s.yt_last_duration = duration_secs;
                                s.yt_phase = "Downloading".into();
                            }
                            YtStreamEvent::Progress { frac, speed, eta } => {
                                s.yt_phase = "Downloading".into();
                                if frac > s.yt_progress_target || s.yt_progress_target < 0.05 {
                                    s.yt_progress_target = frac.clamp(0.0, 0.99);
                                }
                                if speed.is_some() {
                                    s.yt_speed = speed;
                                }
                                if eta.is_some() {
                                    s.yt_eta = eta;
                                }
                            }
                            YtStreamEvent::Phase(ph) => {
                                s.yt_phase = ph;
                            }
                            YtStreamEvent::FileReady(_) => {}
                        }
                        true
                    });
                },
            )
            .await;

            // Fetch cover art thumbnail or fall back to embedded ID3 APIC cover art.
            let (thumb_url_snap, title_snap, dur_snap) = meta_slot
                .lock()
                .map(|g| g.clone())
                .unwrap_or((None, String::new(), None));
            let title_fail_snap = title_snap.clone();
            let run_log_tail = run_log_slot.lock().map(|g| g.clone()).unwrap_or_default();

            let finished_item = match res {
                Ok(Some(path)) => {
                    let size = tokio::fs::metadata(&path).await.map(|m| m.len()).unwrap_or(0);
                    let mut cover_bytes = if let Some(turl) = thumb_url_snap.as_deref() {
                        cache::fetch_image_bytes(&http, turl, 6 * 1024 * 1024)
                            .await
                            .ok()
                            .map(|(b, _, _)| b)
                    } else {
                        None
                    };
                    if cover_bytes.is_none() {
                        let p_clone = path.clone();
                        cover_bytes = tokio::task::spawn_blocking(move || {
                            ytdlp::load_cover_art_from_file(&p_clone)
                        })
                        .await
                        .ok()
                        .flatten();
                    }
                    let ext = path
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("")
                        .to_ascii_uppercase();
                    let title = if title_snap.is_empty() {
                        path.file_stem()
                            .and_then(|n| n.to_str())
                            .unwrap_or("Download")
                            .to_string()
                    } else {
                        title_snap
                    };
                    let p_probe = path.clone();
                    let probe = tokio::task::spawn_blocking(move || ytdlp::probe_media_info(&p_probe))
                        .await
                        .ok()
                        .flatten();
                    Ok(YtFinishedItem {
                        id: format!("yt-{}", cache::fnv1a_hex(&path.to_string_lossy())),
                        media_id: media_id.clone(),
                        source_url: source_url.clone(),
                        title,
                        path,
                        ext,
                        is_audio: opts.mode == YtMode::Audio,
                        byte_size: size,
                        duration_secs: dur_snap,
                        cover_bytes,
                        failed: false,
                        error: None,
                        audio_format: Some(opts.audio_format),
                        video_quality: Some(opts.video_quality),
                        video_container: Some(opts.video_container),
                        log_tail: Vec::new(),
                        probe,
                    })
                }
                Ok(None) => Err("Download finished but output path was not reported".into()),
                Err(e) => Err(e),
            };

            let failed_ext = if opts.mode == YtMode::Audio {
                opts.audio_format.cli().to_ascii_uppercase()
            } else {
                opts.video_container.cli().to_ascii_uppercase()
            };
            let fail_opts = (opts.mode, opts.audio_format, opts.video_quality, opts.video_container);

            handle.update_if(move |s, _| {
                s.yt_busy = false;
                s.yt_speed = None;
                s.yt_eta = None;
                match finished_item {
                    Ok(item) => {
                        s.yt_progress_target = 1.0;
                        s.yt_phase = "Done".into();
                        if s.yt_last_failed_url.as_deref() == Some(item.source_url.as_str()) {
                            s.yt_last_failed_url = None;
                            s.yt_last_failed_mode = None;
                        }
                        s.ensure_image_cache();
                        let cover_img = item.cover_bytes.as_ref().and_then(|bytes| {
                            s.image_cache.as_ref().map(|ic| {
                                let arc: Arc<[u8]> = bytes.clone().into();
                                ic.load_scaled(arc, 120.0, 2.0)
                            })
                        });
                        let label = item.title.clone();
                        // Deduplicate existing entry with same media_id + ext so retries replace failed items.
                        s.yt_finished.retain(|(x, _)| {
                            !(x.media_id == item.media_id
                                && x.is_audio == item.is_audio
                                && x.ext.eq_ignore_ascii_case(&item.ext))
                        });
                        s.yt_finished.insert(0, (item, cover_img));
                        if s.yt_finished.len() > 50 {
                            s.yt_finished.truncate(50);
                        }
                        ytdlp::save_history(&s.yt_finished, s.config.override_root_opt());
                        s.show_toast(format!("Saved {label}"), false);
                    }
                    Err(e) => {
                        if e == "Cancelled" {
                            s.yt_phase = "Cancelled".into();
                            s.show_toast("Download cancelled", false);
                        } else {
                            s.yt_phase = "Failed".into();
                            s.yt_error = Some(e.clone());
                            s.yt_last_failed_url = Some(source_url.clone());
                            s.yt_last_failed_mode = Some(fail_opts.0);
                            s.push_yt_log(format!("ERROR: {e}"));
                            let mut log_tail = run_log_tail;
                            log_tail.push(format!("ERROR: {e}"));
                            let fallback_title = if !title_fail_snap.is_empty() {
                                title_fail_snap
                            } else {
                                source_url.clone()
                            };
                            let fail_item = YtFinishedItem {
                                id: format!(
                                    "yt-fail-{}",
                                    cache::fnv1a_hex(&format!("{media_id}:{failed_ext}"))
                                ),
                                media_id: media_id.clone(),
                                source_url: source_url.clone(),
                                title: fallback_title,
                                path: PathBuf::new(),
                                ext: failed_ext.clone(),
                                is_audio: fail_opts.0 == YtMode::Audio,
                                byte_size: 0,
                                duration_secs: dur_snap,
                                cover_bytes: None,
                                failed: true,
                                error: Some(e.clone()),
                                audio_format: Some(fail_opts.1),
                                video_quality: Some(fail_opts.2),
                                video_container: Some(fail_opts.3),
                                log_tail,
                                probe: None,
                            };
                            s.yt_finished.retain(|(x, _)| {
                                !(x.media_id == fail_item.media_id
                                    && x.is_audio == fail_item.is_audio
                                    && x.ext.eq_ignore_ascii_case(&fail_item.ext))
                            });
                            s.yt_finished.insert(0, (fail_item, None));
                            if s.yt_finished.len() > 50 {
                                s.yt_finished.truncate(50);
                            }
                            ytdlp::save_history(&s.yt_finished, s.config.override_root_opt());
                            s.show_toast(e, true);
                        }
                    }
                }
                true
            });
        });
    }

    // ---- Browser preferences ----
    pub fn set_browser_zoom(&mut self, zoom: f32) {
        let z = zoom.clamp(0.5, 2.5);
        self.config.browser_zoom = z;
        self.webview.set_zoom(z);
        self.save_config();
    }

    pub fn set_browser_search_engine(&mut self, engine: config::BrowserSearchEngine) {
        self.config.browser_search_engine = engine;
        self.save_config();
    }

    pub fn apply_browser_home_url(&mut self) {
        let raw = self.browser_home_edit.text.trim().to_string();
        let norm = if raw.is_empty() {
            "https://www.google.com/imghp".to_string()
        } else if raw.starts_with("http://") || raw.starts_with("https://") {
            raw
        } else {
            format!("https://{raw}")
        };
        self.config.browser_home_url = norm;
        self.save_config();
    }

    pub fn set_browser_mute(&mut self, muted: bool) {
        self.config.browser_mute = muted;
        self.webview.set_muted(muted);
        self.save_config();
    }

    pub fn set_browser_block_popups(&mut self, block: bool) {
        self.config.browser_block_popups = block;
        self.save_config();
    }

    pub fn set_show_bookmarks_bar(&mut self, show: bool) {
        self.config.show_bookmarks_bar = show;
        self.save_config();
        self.sync_webview(self.route == Route::Browser);
    }

    pub fn clear_browser_data(&mut self) {
        self.config.browser_history.clear();
        self.save_config();
        self.webview.clear_browsing_data();
        self.show_toast("Cleared browser data", false);
    }

    // ---- Tool preference defaults ----
    pub fn set_font_default_format(&mut self, fmt: FontFormat) {
        self.config.font_default_format = match fmt {
            FontFormat::Woff2 => "woff2".into(),
            FontFormat::Ttf => "ttf".into(),
        };
        self.font_format = fmt;
        self.save_config();
    }

    pub fn set_font_include_italic_default(&mut self, inc: bool) {
        self.config.font_include_italic_default = inc;
        self.font_include_italic = inc;
        self.save_config();
    }

    pub fn set_ytdlp_default_audio_format(&mut self, fmt: YtAudioFormat) {
        self.config.ytdlp_default_audio_format = fmt.cli().into();
        self.yt_audio_format = fmt;
        self.save_config();
    }

    pub fn set_ytdlp_default_video_quality(&mut self, q: YtVideoQuality) {
        self.config.ytdlp_default_video_quality = q.label().to_lowercase();
        self.yt_video_quality = q;
        self.save_config();
    }

    pub fn set_ytdlp_default_video_container(&mut self, c: YtVideoContainer) {
        self.config.ytdlp_default_video_container = c.cli().into();
        self.yt_video_container = c;
        self.save_config();
    }

    pub fn set_vc_default_format(&mut self, fmt: VideoFormat) {
        self.config.vc_default_format = fmt.ext().into();
        self.vc_format = fmt;
        self.save_config();
    }

    pub fn set_vc_default_codec(&mut self, codec: VideoCodec) {
        self.config.vc_default_codec = match codec {
            VideoCodec::H265 => "h265",
            VideoCodec::ProRes => "prores",
            VideoCodec::Copy => "copy",
            VideoCodec::H264 => "h264",
        }
        .into();
        self.vc_codec = codec;
        self.save_config();
    }

    pub fn set_vc_default_resolution(&mut self, res: VideoResolution) {
        self.config.vc_default_resolution = res.label().to_lowercase();
        self.vc_resolution = res;
        self.save_config();
    }

    pub fn set_rmbg_default_engine(&mut self, eng: BgEngine) {
        self.config.rmbg_default_engine = match eng {
            BgEngine::Ai => "ai",
            BgEngine::Fast => "fast",
            BgEngine::Auto => "auto",
        }
        .into();
        self.rmbg_engine = eng;
        self.save_config();
    }

    pub fn set_sfx_auto_cache(&mut self, auto: bool) {
        self.config.sfx_auto_cache = auto;
        self.save_config();
    }

    // ---- Inbuilt tools probe & update dialog ----
    pub fn refresh_tools_info(&mut self) {
        if self.tools_info_loading {
            return;
        }
        let Some(handle) = self.app_handle.clone() else {
            return;
        };
        self.tools_info_loading = true;
        let root_opt = self.config.override_root_opt().map(String::from);
        self.tokio_rt.spawn_blocking(move || {
            let info = crate::tools::updater::probe_all_tools(root_opt.as_deref());
            handle.update_if(move |s, _| {
                s.tools_info = info;
                s.tools_info_loading = false;
                s.tools_probe_done = true;
                true
            });
        });
    }

    pub fn sync_yt_cmd_preview(&mut self) {
        let cmd = ytdlp::build_preview_command(&self.config, self.yt_mode);
        if self.yt_cmd_preview_edit.text != cmd {
            self.yt_cmd_preview_edit = TextEdit::new(&cmd);
        }
    }

    pub fn start_tool_update(&mut self, tool_id: crate::tools::updater::ToolId) {
        self.start_tool_update_inner(tool_id, false);
    }

    pub fn force_tool_update(&mut self) {
        let Some(id) = self.tool_update_dialog.as_ref().map(|d| d.tool_id) else {
            return;
        };
        if self.tool_update_dialog.as_ref().is_some_and(|d| d.busy) {
            return;
        }
        self.tool_update_dialog = None;
        self.start_tool_update_inner(id, true);
    }

    fn start_tool_update_inner(&mut self, tool_id: crate::tools::updater::ToolId, force: bool) {
        if self
            .tool_update_dialog
            .as_ref()
            .is_some_and(|d| d.busy)
        {
            return;
        }
        let Some(handle) = self.app_handle.clone() else {
            return;
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let init_step = if force {
            format!("Preparing {}…", tool_id.name())
        } else {
            format!("Checking {} version…", tool_id.name())
        };
        let init_detail = if force {
            "Starting download…".into()
        } else {
            "Comparing installed version with latest release…".into()
        };
        self.tool_update_dialog = Some(ToolUpdateDialog {
            tool_id,
            busy: true,
            progress: 0.02,
            step: init_step,
            detail: init_detail,
            log: vec![format!(
                "{} {}…",
                if force { "Updating" } else { "Checking" },
                tool_id.name()
            )],
            log_open: tool_id == crate::tools::updater::ToolId::Rembg,
            copied_at: None,
            error: None,
            done_msg: None,
            up_to_date_version: None,
            cancel: cancel.clone(),
        });
        self.sync_webview(false);
        let http = self.http.clone();
        let root_opt = self.config.override_root_opt().map(String::from);
        self.tokio_rt.spawn(async move {
            if !force && tool_id != crate::tools::updater::ToolId::Rembg {
                let ver_check =
                    crate::tools::updater::check_latest_version(tool_id, &http, root_opt.as_deref())
                        .await;
                if cancel.load(Ordering::Relaxed) {
                    handle.update_if(move |s, _| {
                        if let Some(d) = s.tool_update_dialog.as_mut() {
                            d.busy = false;
                            d.step = "Cancelled".into();
                            d.detail = "Operation cancelled".into();
                        }
                        true
                    });
                    return;
                }
                if ver_check.up_to_date {
                    let ver = ver_check
                        .installed
                        .or(ver_check.latest)
                        .unwrap_or_else(|| "latest".into());
                    let msg = format!(
                        "{} is already on the latest version ({ver}).",
                        tool_id.name()
                    );
                    handle.update_if(move |s, _| {
                        if let Some(d) = s.tool_update_dialog.as_mut() {
                            d.busy = false;
                            d.progress = 1.0;
                            d.step = "Up to date".into();
                            d.detail = msg.clone();
                            d.up_to_date_version = Some(ver.clone());
                            d.log.push(msg);
                        }
                        true
                    });
                    return;
                }
                if let (Some(inst), Some(lat)) = (ver_check.installed, ver_check.latest) {
                    let h_log = handle.clone();
                    h_log.update_if(move |s, _| {
                        if let Some(d) = s.tool_update_dialog.as_mut() {
                            d.log.push(format!("Installed: {inst} -> Latest: {lat}"));
                            return true;
                        }
                        false
                    });
                }
            }
            let h_prog = handle.clone();
            let res = crate::tools::updater::update_tool(
                tool_id,
                &http,
                root_opt.as_deref(),
                cancel.clone(),
                move |ev| {
                    h_prog.update_if(move |s, _| {
                        if let Some(d) = s.tool_update_dialog.as_mut() {
                            d.progress = ev.frac.clamp(0.0, 1.0);
                            if !ev.step.is_empty() {
                                d.step = ev.step;
                            }
                            if !ev.detail.is_empty() {
                                d.detail = ev.detail;
                            }
                            if let Some(line) = ev.log_line {
                                d.log.push(line);
                                if d.log.len() > 400 {
                                    let drop_n = d.log.len() - 400;
                                    d.log.drain(0..drop_n);
                                }
                            }
                            return true;
                        }
                        false
                    });
                },
            )
            .await;
            let py_detected = if tool_id == crate::tools::updater::ToolId::Rembg {
                crate::tools::python_env::detect_rembg_python().map(|p| p.exe)
            } else {
                None
            };
            let yt_detected = if tool_id == crate::tools::updater::ToolId::YtDlp {
                ytdlp::detect_ytdlp(root_opt.as_deref())
            } else {
                None
            };
            let ff_detected = if matches!(
                tool_id,
                crate::tools::updater::ToolId::Ffmpeg | crate::tools::updater::ToolId::Ffprobe
            ) {
                video_convert::detect_ffmpeg()
            } else {
                None
            };
            handle.update_if(move |s, _| {
                if let Some(exe) = py_detected {
                    s.rmbg_python = Some(exe);
                }
                if let Some(yt) = yt_detected {
                    s.yt_bin = Some(yt);
                }
                if let Some((ff, fp)) = ff_detected {
                    s.vc_ffmpeg = Some(ff);
                    s.vc_ffprobe = fp;
                }
                if let Some(d) = s.tool_update_dialog.as_mut() {
                    d.busy = false;
                    match res {
                        Ok(msg) => {
                            d.progress = 1.0;
                            d.step = "Done".into();
                            d.detail = msg.clone();
                            d.done_msg = Some(msg.clone());
                            s.show_toast(msg, false);
                        }
                        Err(e) if e == "Cancelled" => {
                            d.step = "Cancelled".into();
                            d.detail = "Operation cancelled".into();
                            d.log.push("Cancelled by user.".into());
                        }
                        Err(e) => {
                            d.step = "Failed".into();
                            d.detail = "Check details below or copy the log".into();
                            d.log.push(format!("ERROR: {e}"));
                            d.log_open = true;
                            d.error = Some(e);
                        }
                    }
                }
                s.refresh_tools_info();
                true
            });
        });
    }

    pub fn cancel_tool_update(&mut self) {
        if let Some(d) = self.tool_update_dialog.as_mut() {
            d.cancel.store(true, Ordering::Relaxed);
            d.detail = "Cancelling…".into();
        }
    }

    pub fn retry_tool_update(&mut self) {
        let Some(id) = self.tool_update_dialog.as_ref().map(|d| d.tool_id) else {
            return;
        };
        if self.tool_update_dialog.as_ref().is_some_and(|d| d.busy) {
            return;
        }
        self.tool_update_dialog = None;
        self.start_tool_update(id);
    }

    pub fn copy_tool_update_log(&mut self) {
        let Some(lines) = self.tool_update_dialog.as_ref().map(|d| {
            let mut v = d.log.clone();
            if let Some(e) = &d.error {
                v.push(format!("ERROR: {e}"));
            }
            v.join("\r\n")
        }) else {
            return;
        };
        if lines.is_empty() {
            return;
        }
        let _ = win32::copy_text_to_clipboard(&lines);
        if let Some(d) = self.tool_update_dialog.as_mut() {
            d.copied_at = Some(Instant::now());
        }
        self.show_toast("Log copied", false);
    }

    pub fn close_tool_update_dialog(&mut self) {
        if self
            .tool_update_dialog
            .as_ref()
            .is_some_and(|d| d.busy)
        {
            return;
        }
        self.tool_update_dialog = None;
        self.sync_webview(self.route == Route::Browser);
    }
}
