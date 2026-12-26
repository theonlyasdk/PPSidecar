use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

pub const MAX_RECENT: usize = 5;

pub const UI_SCALE_PRESETS: &[(f32, &str)] = &[
    (0.8, "80%"),
    (0.9, "90%"),
    (1.0, "100%"),
    (1.1, "110%"),
    (1.25, "125%"),
    (1.5, "150%"),
];

pub const MAX_CACHE_PRESETS: &[(u64, &str)] = &[
    (100, "100 MB"),
    (250, "250 MB"),
    (500, "500 MB"),
    (1024, "1 GB"),
    (2048, "2 GB"),
];

pub const HOTKEY_PRESETS: &[(&str, &str)] = &[
    ("ctrl+shift+k", "Ctrl+Shift+K"),
    ("ctrl+shift+p", "Ctrl+Shift+P"),
    ("ctrl+shift+space", "Ctrl+Shift+Space"),
    ("ctrl+alt+k", "Ctrl+Alt+K"),
    ("ctrl+alt+p", "Ctrl+Alt+P"),
    ("alt+space", "Alt+Space"),
];

pub fn hotkey_label(chord: &str) -> String {
    let lower = chord.trim().to_lowercase();
    if let Some((_, l)) = HOTKEY_PRESETS.iter().find(|(c, _)| *c == lower) {
        return (*l).to_string();
    }
    if lower.is_empty() {
        return "Ctrl+Shift+K".to_string();
    }
    lower
        .split('+')
        .filter(|s| !s.is_empty())
        .map(|part| match part {
            "ctrl" => "Ctrl".to_string(),
            "shift" => "Shift".to_string(),
            "alt" => "Alt".to_string(),
            "space" => "Space".to_string(),
            "tab" => "Tab".to_string(),
            "enter" => "Enter".to_string(),
            other => {
                let mut ch = other.chars();
                match ch.next() {
                    Some(first) => first.to_uppercase().collect::<String>() + ch.as_str(),
                    None => String::new(),
                }
            }
        })
        .collect::<Vec<_>>()
        .join("+")
}

pub fn hotkey_chord(label: &str) -> String {
    if let Some((c, _)) = HOTKEY_PRESETS.iter().find(|(_, l)| *l == label) {
        return (*c).to_string();
    }
    label.trim().to_lowercase()
}

pub fn hotkey_keys(chord: &str) -> Vec<String> {
    let lower = chord.trim().to_lowercase();
    if lower.is_empty() {
        return vec!["CTRL".into(), "SHIFT".into(), "K".into()];
    }
    lower
        .split('+')
        .filter(|s| !s.is_empty())
        .map(|p| p.to_uppercase())
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BrowserBookmark {
    pub title: String,
    pub url: String,
}

pub fn default_bookmarks() -> Vec<BrowserBookmark> {
    vec![
        BrowserBookmark { title: "Images".into(), url: "https://www.google.com/imghp".into() },
        BrowserBookmark { title: "Pinterest".into(), url: "https://www.pinterest.com".into() },
        BrowserBookmark { title: "Tenor".into(), url: "https://tenor.com".into() },
        BrowserBookmark { title: "Pexels".into(), url: "https://www.pexels.com".into() },
        BrowserBookmark { title: "Unsplash".into(), url: "https://unsplash.com".into() },
        BrowserBookmark { title: "Pixabay".into(), url: "https://pixabay.com".into() },
    ]
}

pub fn max_cache_label(mb: u64) -> &'static str {
    MAX_CACHE_PRESETS
        .iter()
        .min_by_key(|(v, _)| v.abs_diff(mb))
        .map(|(_, l)| *l)
        .unwrap_or("500 MB")
}

pub fn parse_max_cache_mb(label: &str) -> u64 {
    MAX_CACHE_PRESETS
        .iter()
        .find(|(_, l)| *l == label)
        .map(|(v, _)| *v)
        .unwrap_or(500)
}

pub fn ui_scale_label(scale: f32) -> &'static str {
    UI_SCALE_PRESETS
        .iter()
        .min_by(|a, b| (a.0 - scale).abs().total_cmp(&(b.0 - scale).abs()))
        .map(|(_, l)| *l)
        .unwrap_or("100%")
}

pub fn parse_ui_scale(label: &str) -> f32 {
    UI_SCALE_PRESETS
        .iter()
        .find(|(_, l)| *l == label)
        .map(|(v, _)| *v)
        .unwrap_or(1.0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PinnedTab {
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
    Settings,
}

impl PinnedTab {
    pub const ALL: [Self; 11] = [
        Self::Home,
        Self::Media,
        Self::Notes,
        Self::Browser,
        Self::Fonts,
        Self::RemoveBg,
        Self::VideoConvert,
        Self::Sfx,
        Self::Music,
        Self::Video,
        Self::Settings,
    ];

    pub const DEFAULT_PINNED: [Self; 5] = [
        Self::Home,
        Self::Media,
        Self::Notes,
        Self::Browser,
        Self::Settings,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Media => "Media",
            Self::Notes => "Notes",
            Self::Browser => "Browser",
            Self::Fonts => "Fonts",
            Self::RemoveBg => "Remove BG",
            Self::VideoConvert => "Convert",
            Self::Sfx => "SFX",
            Self::Music => "Music",
            Self::Video => "Video",
            Self::Settings => "Settings",
        }
    }

    pub fn key_suffix(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Media => "media",
            Self::Notes => "notes",
            Self::Browser => "browser",
            Self::Fonts => "fonts",
            Self::RemoveBg => "removebg",
            Self::VideoConvert => "convert",
            Self::Sfx => "sfx",
            Self::Music => "music",
            Self::Video => "video",
            Self::Settings => "settings",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum MediaViewMode {
    #[default]
    Bento,
    Cards,
}

impl MediaViewMode {
    pub const ALL: [Self; 2] = [Self::Bento, Self::Cards];

    pub fn label(self) -> &'static str {
        match self {
            Self::Bento => "Bento grid",
            Self::Cards => "Cards",
        }
    }

    pub fn from_label(label: &str) -> Self {
        match label {
            "Cards" => Self::Cards,
            _ => Self::Bento,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum FavouritesDisplay {
    #[default]
    IconAndText,
    IconOnly,
    TextOnly,
}

impl FavouritesDisplay {
    pub const ALL: [Self; 3] = [Self::IconAndText, Self::IconOnly, Self::TextOnly];

    pub fn label(self) -> &'static str {
        match self {
            Self::IconAndText => "Icon and text",
            Self::IconOnly => "Icon only",
            Self::TextOnly => "Text only",
        }
    }

    pub fn from_label(label: &str) -> Self {
        match label {
            "Icon only" => Self::IconOnly,
            "Text only" => Self::TextOnly,
            _ => Self::IconAndText,
        }
    }

    pub fn show_icon(self) -> bool {
        !matches!(self, Self::TextOnly)
    }

    pub fn show_text(self) -> bool {
        !matches!(self, Self::IconOnly)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DockMode {
    #[default]
    Off,
    Left,
    Right,
}

impl DockMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Left => "Left",
            Self::Right => "Right",
        }
    }

    pub fn menu_label(self) -> &'static str {
        match self {
            Self::Off => "Dock: Off",
            Self::Left => "Dock: Left",
            Self::Right => "Dock: Right",
        }
    }

    pub fn next_cycle(self) -> Self {
        match self {
            Self::Off => Self::Right,
            Self::Right => Self::Left,
            Self::Left => Self::Off,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SearchMode {
    #[default]
    Images,
    Gifs,
    Video,
    Sfx,
    Music,
}

impl SearchMode {
    pub fn sub_module(self) -> &'static str {
        match self {
            Self::Gifs => "GifFinder",
            _ => "ImageGetter",
        }
    }

    pub fn is_stub(self) -> bool {
        matches!(self, Self::Video | Self::Sfx | Self::Music)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CustomPageSource {
    pub id: String,
    pub label: String,
    pub url: String,
    pub enabled: bool,
    #[serde(default)]
    pub match_all: bool,
}

pub const SEARCH_DEPTH_PRESETS: &[(u32, &str)] = &[
    (1, "1 page"),
    (2, "2 pages"),
    (3, "3 pages"),
];

pub fn search_depth_label(depth: u32) -> &'static str {
    SEARCH_DEPTH_PRESETS
        .iter()
        .find(|(d, _)| *d == depth)
        .map(|(_, l)| *l)
        .unwrap_or("2 pages")
}

pub fn parse_search_depth(label: &str) -> u32 {
    SEARCH_DEPTH_PRESETS
        .iter()
        .find(|(_, l)| *l == label)
        .map(|(d, _)| *d)
        .unwrap_or(2)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum BrowserSearchEngine {
    #[default]
    GoogleImages,
    Google,
    DuckDuckGo,
    Bing,
    Brave,
}

impl BrowserSearchEngine {
    pub const ALL: [Self; 5] = [
        Self::GoogleImages,
        Self::Google,
        Self::DuckDuckGo,
        Self::Bing,
        Self::Brave,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::GoogleImages => "Google Images",
            Self::Google => "Google",
            Self::DuckDuckGo => "DuckDuckGo",
            Self::Bing => "Bing",
            Self::Brave => "Brave",
        }
    }

    pub fn from_label(label: &str) -> Self {
        Self::ALL
            .iter()
            .copied()
            .find(|e| e.label() == label)
            .unwrap_or(Self::GoogleImages)
    }

    pub fn search_url(self, query: &str) -> String {
        let q = urlencoding::encode(query);
        match self {
            Self::GoogleImages => format!("https://www.google.com/search?tbm=isch&q={q}"),
            Self::Google => format!("https://www.google.com/search?q={q}"),
            Self::DuckDuckGo => format!("https://duckduckgo.com/?q={q}"),
            Self::Bing => format!("https://www.bing.com/search?q={q}"),
            Self::Brave => format!("https://search.brave.com/search?q={q}"),
        }
    }
}

pub const BROWSER_ZOOM_PRESETS: &[(f32, &str)] = &[
    (0.75, "75%"),
    (0.8, "80%"),
    (0.9, "90%"),
    (1.0, "100%"),
    (1.1, "110%"),
    (1.25, "125%"),
    (1.5, "150%"),
];

pub fn browser_zoom_label(zoom: f32) -> &'static str {
    BROWSER_ZOOM_PRESETS
        .iter()
        .min_by(|a, b| (a.0 - zoom).abs().total_cmp(&(b.0 - zoom).abs()))
        .map(|(_, l)| *l)
        .unwrap_or("100%")
}

pub fn parse_browser_zoom(label: &str) -> f32 {
    BROWSER_ZOOM_PRESETS
        .iter()
        .find(|(_, l)| *l == label)
        .map(|(v, _)| *v)
        .unwrap_or(1.0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum YtCookiesBrowser {
    #[default]
    None,
    Chrome,
    Edge,
    Firefox,
    Brave,
    Opera,
    Vivaldi,
    Chromium,
    Waterfox,
    Thorium,
    Helium,
}

impl YtCookiesBrowser {
    pub const ALL: [Self; 11] = [
        Self::None,
        Self::Chrome,
        Self::Edge,
        Self::Firefox,
        Self::Brave,
        Self::Opera,
        Self::Vivaldi,
        Self::Chromium,
        Self::Waterfox,
        Self::Thorium,
        Self::Helium,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "Off",
            Self::Chrome => "Chrome",
            Self::Edge => "Edge",
            Self::Firefox => "Firefox",
            Self::Brave => "Brave",
            Self::Opera => "Opera",
            Self::Vivaldi => "Vivaldi",
            Self::Chromium => "Chromium",
            Self::Waterfox => "Waterfox",
            Self::Thorium => "Thorium",
            Self::Helium => "Helium",
        }
    }

    pub fn from_label(label: &str) -> Self {
        Self::ALL
            .iter()
            .copied()
            .find(|b| b.label() == label)
            .unwrap_or(Self::None)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppConfig {
    pub override_root: String,
    pub auto_hide_premiere: bool,
    pub hide_to_tray: bool,
    pub always_on_top: bool,
    pub dock_mode: DockMode,
    pub auto_collapse: bool,
    pub expanded_width: i32,
    pub ui_scale: f32,
    pub show_menu_button: bool,
    pub settings_rail_width: f32,
    pub max_cache_mb: u64,
    pub browser_auto_import: bool,
    pub browser_adblock: bool,
    pub browser_block_popups: bool,
    pub browser_mute: bool,
    pub browser_zoom: f32,
    pub browser_search_engine: BrowserSearchEngine,
    pub browser_home_url: String,
    pub show_bookmarks_bar: bool,
    pub ytdlp_cookies_browser: YtCookiesBrowser,
    pub ytdlp_default_audio_format: String,
    pub ytdlp_default_video_quality: String,
    pub ytdlp_default_video_container: String,
    pub font_default_format: String,
    pub font_include_italic_default: bool,
    pub vc_default_format: String,
    pub vc_default_codec: String,
    pub vc_default_resolution: String,
    pub rmbg_default_engine: String,
    pub sfx_auto_cache: bool,
    pub auto_check_updates: bool,
    pub global_hotkey: String,
    pub bookmarks: Vec<BrowserBookmark>,
    pub browser_history: Vec<String>,
    pub pinned_tabs: Vec<PinnedTab>,
    pub favourites_display: FavouritesDisplay,
    pub media_view_mode: MediaViewMode,
    pub search_depth: u32,
    pub custom_pages: Vec<CustomPageSource>,
    pub provider_api_keys: HashMap<String, String>,
    pub enabled_providers: HashMap<String, bool>,
    pub recent_images: Vec<String>,
    pub recent_gifs: Vec<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        let mut enabled_providers = HashMap::new();
        for def in crate::providers::PROVIDER_DEFS {
            enabled_providers.insert(def.id.to_string(), def.default_enabled);
        }
        Self {
            override_root: String::new(),
            auto_hide_premiere: false,
            hide_to_tray: true,
            always_on_top: true,
            dock_mode: DockMode::Off,
            auto_collapse: true,
            expanded_width: crate::platform::docking::DEFAULT_EXPANDED_WIDTH,
            ui_scale: 1.25,
            show_menu_button: false,
            settings_rail_width: 132.0,
            max_cache_mb: 500,
            browser_auto_import: true,
            browser_adblock: true,
            browser_block_popups: true,
            browser_mute: false,
            browser_zoom: 1.0,
            browser_search_engine: BrowserSearchEngine::GoogleImages,
            browser_home_url: "https://www.google.com/imghp".into(),
            show_bookmarks_bar: true,
            ytdlp_cookies_browser: YtCookiesBrowser::None,
            ytdlp_default_audio_format: "mp3".into(),
            ytdlp_default_video_quality: "best".into(),
            ytdlp_default_video_container: "mp4".into(),
            font_default_format: "ttf".into(),
            font_include_italic_default: false,
            vc_default_format: "mp4".into(),
            vc_default_codec: "h264".into(),
            vc_default_resolution: "source".into(),
            rmbg_default_engine: "auto".into(),
            sfx_auto_cache: false,
            auto_check_updates: true,
            global_hotkey: "ctrl+shift+k".into(),
            bookmarks: default_bookmarks(),
            browser_history: Vec::new(),
            pinned_tabs: PinnedTab::DEFAULT_PINNED.to_vec(),
            favourites_display: FavouritesDisplay::default(),
            media_view_mode: MediaViewMode::default(),
            search_depth: 2,
            custom_pages: Vec::new(),
            provider_api_keys: HashMap::new(),
            enabled_providers,
            recent_images: Vec::new(),
            recent_gifs: Vec::new(),
        }
    }
}

impl AppConfig {
    pub fn is_tab_pinned(&self, tab: PinnedTab) -> bool {
        self.pinned_tabs.contains(&tab)
    }

    pub fn set_tab_pinned(&mut self, tab: PinnedTab, pinned: bool) {
        if pinned {
            if !self.pinned_tabs.contains(&tab) {
                self.pinned_tabs.push(tab);
            }
        } else {
            self.pinned_tabs.retain(|t| *t != tab);
        }
    }

    pub fn move_pinned_tab(&mut self, tab: PinnedTab, to_index: usize) -> bool {
        let Some(from_index) = self.pinned_tabs.iter().position(|t| *t == tab) else {
            return false;
        };
        if self.pinned_tabs.is_empty() {
            return false;
        }
        let target = to_index.min(self.pinned_tabs.len() - 1);
        if from_index == target {
            return false;
        }
        let item = self.pinned_tabs.remove(from_index);
        self.pinned_tabs.insert(target, item);
        true
    }

    pub fn toggle_tab_pinned(&mut self, tab: PinnedTab) {
        let next = !self.is_tab_pinned(tab);
        self.set_tab_pinned(tab, next);
    }

    pub fn is_provider_enabled(&self, id: &str) -> bool {
        if let Some(v) = self.enabled_providers.get(id) {
            return *v;
        }
        crate::providers::provider_def(id)
            .map(|d| d.default_enabled)
            .unwrap_or(true)
    }

    pub fn enabled_list(&self, mode: SearchMode) -> Vec<String> {
        crate::providers::PROVIDER_DEFS
            .iter()
            .filter(|def| match mode {
                SearchMode::Images => def.supports_images,
                SearchMode::Gifs => def.supports_gifs,
                SearchMode::Video | SearchMode::Sfx | SearchMode::Music => false,
            })
            .filter(|def| self.is_provider_enabled(def.id))
            .filter(|def| {
                !def.requires_key
                    || self
                        .provider_api_keys
                        .get(def.id)
                        .map(|k| !k.trim().is_empty())
                        .unwrap_or(false)
            })
            .map(|def| def.id.to_string())
            .collect()
    }

    pub fn override_root_opt(&self) -> Option<&str> {
        let trimmed = self.override_root.trim();
        if trimmed.is_empty() { None } else { Some(trimmed) }
    }

    pub fn recent_for(&self, mode: SearchMode) -> &[String] {
        match mode {
            SearchMode::Gifs => &self.recent_gifs,
            _ => &self.recent_images,
        }
    }

    pub fn push_recent(&mut self, mode: SearchMode, query: &str) {
        let q = query.trim();
        if q.is_empty() {
            return;
        }
        let lower = q.to_lowercase();
        let list = match mode {
            SearchMode::Gifs => &mut self.recent_gifs,
            _ => &mut self.recent_images,
        };
        list.retain(|item| item.to_lowercase() != lower);
        list.insert(0, q.to_string());
        if list.len() > MAX_RECENT {
            list.truncate(MAX_RECENT);
        }
    }

    pub fn remove_recent(&mut self, mode: SearchMode, query: &str) {
        let lower = query.trim().to_lowercase();
        let list = match mode {
            SearchMode::Gifs => &mut self.recent_gifs,
            _ => &mut self.recent_images,
        };
        list.retain(|item| item.to_lowercase() != lower);
    }

    pub fn push_browser_history(&mut self, url: &str) {
        let trimmed = url.trim();
        if trimmed.is_empty() {
            return;
        }
        let lower = trimmed.to_lowercase();
        self.browser_history.retain(|u| u.to_lowercase() != lower);
        self.browser_history.insert(0, trimmed.to_string());
        if self.browser_history.len() > 20 {
            self.browser_history.truncate(20);
        }
    }
}

pub fn config_path() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(local)
            .join("ASDK")
            .join("PPSidecar")
            .join("config.json");
    }
    std::env::temp_dir()
        .join("ASDK")
        .join("PPSidecar")
        .join("config.json")
}

pub fn load_from(path: &std::path::Path) -> AppConfig {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<AppConfig>(&raw).ok())
        .unwrap_or_default()
}

pub fn save_to(path: &std::path::Path, cfg: &AppConfig) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(cfg) {
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, &json).is_ok() {
            if std::fs::rename(&tmp, path).is_err() {
                let _ = std::fs::write(path, &json);
                let _ = std::fs::remove_file(&tmp);
            }
        } else {
            let _ = std::fs::write(path, &json);
        }
    }
}

pub fn load() -> AppConfig {
    load_from(&config_path())
}

pub fn save(cfg: &AppConfig) {
    save_to(&config_path(), cfg);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_round_trip_and_recent_dedup() {
        let dir = std::env::temp_dir().join(format!("ppsidecar_cfg_test_{}", std::process::id()));
        let path = dir.join("config.json");
        let _ = std::fs::remove_dir_all(&dir);

        let mut cfg = AppConfig {
            dock_mode: DockMode::Right,
            ui_scale: 1.25,
            ..Default::default()
        };
        cfg.push_recent(SearchMode::Images, "film burn");
        cfg.push_recent(SearchMode::Images, "glitch");
        cfg.push_recent(SearchMode::Images, "Film Burn");
        assert_eq!(cfg.recent_images, vec!["Film Burn", "glitch"]);

        save_to(&path, &cfg);
        let loaded = load_from(&path);
        assert_eq!(loaded.dock_mode, DockMode::Right);
        assert!((loaded.ui_scale - 1.25).abs() < f32::EPSILON);
        assert_eq!(loaded.recent_images, vec!["Film Burn", "glitch"]);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
