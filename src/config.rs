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
    if lower.is_empty() {
        return "Unbound".to_string();
    }
    if let Some((_, l)) = HOTKEY_PRESETS.iter().find(|(c, _)| *c == lower) {
        return (*l).to_string();
    }
    lower
        .split('+')
        .filter(|s| !s.is_empty())
        .map(|part| match part {
            "ctrl" => "Ctrl".to_string(),
            "shift" => "Shift".to_string(),
            "alt" => "Alt".to_string(),
            "win" | "super" => "Win".to_string(),
            "space" => "Space".to_string(),
            "tab" => "Tab".to_string(),
            "enter" => "Enter".to_string(),
            "backspace" => "Backspace".to_string(),
            "delete" => "Del".to_string(),
            "pageup" => "PgUp".to_string(),
            "pagedown" => "PgDn".to_string(),
            "left" => "Left".to_string(),
            "right" => "Right".to_string(),
            "up" => "Up".to_string(),
            "down" => "Down".to_string(),
            "," => ",".to_string(),
            "." => ".".to_string(),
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

#[allow(dead_code)]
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
pub enum TabBarPosition {
    #[default]
    Top,
    Bottom,
}

impl TabBarPosition {
    pub const ALL: [Self; 2] = [Self::Top, Self::Bottom];

    pub fn label(self) -> &'static str {
        match self {
            Self::Top => "Top",
            Self::Bottom => "Bottom",
        }
    }

    pub fn from_label(label: &str) -> Self {
        match label {
            "Bottom" => Self::Bottom,
            _ => Self::Top,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SidebarPosition {
    #[default]
    Left,
    Right,
}

impl SidebarPosition {
    pub const ALL: [Self; 2] = [Self::Left, Self::Right];

    pub fn label(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Right => "Right",
        }
    }

    pub fn from_label(label: &str) -> Self {
        match label {
            "Right" => Self::Right,
            _ => Self::Left,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DockMode {
    #[default]
    Off,
    Top,
    Left,
    Bottom,
    Right,
}

impl DockMode {
    #[allow(dead_code)]
    pub const EDGES: [Self; 4] = [Self::Top, Self::Left, Self::Bottom, Self::Right];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Top => "Top",
            Self::Left => "Left",
            Self::Bottom => "Bottom",
            Self::Right => "Right",
        }
    }

    pub fn from_label(label: &str) -> Self {
        match label {
            "Top" => Self::Top,
            "Left" => Self::Left,
            "Bottom" => Self::Bottom,
            "Right" => Self::Right,
            _ => Self::Off,
        }
    }

    pub fn menu_label(self) -> &'static str {
        match self {
            Self::Off => "Dock: Off",
            Self::Top => "Dock: Top",
            Self::Left => "Dock: Left",
            Self::Bottom => "Dock: Bottom",
            Self::Right => "Dock: Right",
        }
    }

    pub fn is_horizontal(self) -> bool {
        matches!(self, Self::Top | Self::Bottom)
    }

    pub fn next_cycle(self) -> Self {
        match self {
            Self::Off => Self::Right,
            Self::Right => Self::Left,
            Self::Left => Self::Top,
            Self::Top => Self::Bottom,
            Self::Bottom => Self::Off,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TargetApp {
    pub id: String,
    pub name: String,
    pub exe: String,
    pub enabled: bool,
    #[serde(default = "default_target_min_w")]
    pub min_width: u32,
    #[serde(default = "default_target_min_h")]
    pub min_height: u32,
    #[serde(default)]
    pub ignore_titles: Vec<String>,
}

fn default_target_min_w() -> u32 {
    600
}

fn default_target_min_h() -> u32 {
    400
}

impl TargetApp {
    pub fn matches_exe(&self, exe_lower: &str) -> bool {
        let pat = self.exe.trim().to_lowercase();
        if pat.is_empty() {
            return false;
        }
        let stem = pat.strip_suffix(".exe").unwrap_or(&pat);
        exe_lower == pat || exe_lower == stem || (!stem.is_empty() && exe_lower.contains(stem))
    }
}

pub fn default_target_apps() -> Vec<TargetApp> {
    vec![
        TargetApp {
            id: "premiere-pro".into(),
            name: "Premiere Pro".into(),
            exe: "Adobe Premiere Pro.exe".into(),
            enabled: true,
            min_width: 800,
            min_height: 500,
            ignore_titles: Vec::new(),
        },
        TargetApp {
            id: "after-effects".into(),
            name: "After Effects".into(),
            exe: "AfterFX.exe".into(),
            enabled: true,
            min_width: 800,
            min_height: 500,
            ignore_titles: Vec::new(),
        },
        TargetApp {
            id: "davinci-resolve".into(),
            name: "DaVinci Resolve".into(),
            exe: "Resolve.exe".into(),
            enabled: true,
            min_width: 800,
            min_height: 500,
            ignore_titles: vec!["project manager".into()],
        },
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShortcutGroup {
    Global,
    Window,
    Views,
}

impl ShortcutGroup {
    pub fn label(self) -> &'static str {
        match self {
            Self::Global => "Global shortcuts",
            Self::Window => "Window & Navigation",
            Self::Views => "Views & Tools",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShortcutAction {
    ToggleWindow,
    ToggleDock,
    ToggleCollapse,
    CycleDockEdge,
    CommandPalette,
    ToggleSidebar,
    TogglePin,
    OpenSettings,
    NewNote,
    OpenDownloads,
    GoHome,
    GoMedia,
    GoNotes,
    GoBrowser,
    GoFonts,
    GoRemoveBg,
    GoConvert,
    GoSfx,
    GoMusic,
    GoVideo,
}

impl ShortcutAction {
    pub const ALL: [Self; 20] = [
        Self::ToggleWindow,
        Self::ToggleDock,
        Self::ToggleCollapse,
        Self::CycleDockEdge,
        Self::CommandPalette,
        Self::ToggleSidebar,
        Self::TogglePin,
        Self::OpenSettings,
        Self::NewNote,
        Self::OpenDownloads,
        Self::GoHome,
        Self::GoMedia,
        Self::GoNotes,
        Self::GoBrowser,
        Self::GoFonts,
        Self::GoRemoveBg,
        Self::GoConvert,
        Self::GoSfx,
        Self::GoMusic,
        Self::GoVideo,
    ];

    pub const GLOBAL: [Self; 4] = [
        Self::ToggleWindow,
        Self::ToggleDock,
        Self::ToggleCollapse,
        Self::CycleDockEdge,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::ToggleWindow => "toggle_window",
            Self::ToggleDock => "toggle_dock",
            Self::ToggleCollapse => "toggle_collapse",
            Self::CycleDockEdge => "cycle_dock_edge",
            Self::CommandPalette => "command_palette",
            Self::ToggleSidebar => "toggle_sidebar",
            Self::TogglePin => "toggle_pin",
            Self::OpenSettings => "open_settings",
            Self::NewNote => "new_note",
            Self::OpenDownloads => "open_downloads",
            Self::GoHome => "go_home",
            Self::GoMedia => "go_media",
            Self::GoNotes => "go_notes",
            Self::GoBrowser => "go_browser",
            Self::GoFonts => "go_fonts",
            Self::GoRemoveBg => "go_removebg",
            Self::GoConvert => "go_convert",
            Self::GoSfx => "go_sfx",
            Self::GoMusic => "go_music",
            Self::GoVideo => "go_video",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ToggleWindow => "Show or hide window",
            Self::ToggleDock => "Toggle docking",
            Self::ToggleCollapse => "Expand or collapse dock",
            Self::CycleDockEdge => "Cycle dock position",
            Self::CommandPalette => "Open command palette",
            Self::ToggleSidebar => "Toggle sidebar",
            Self::TogglePin => "Toggle always on top",
            Self::OpenSettings => "Open Settings",
            Self::NewNote => "Create new note",
            Self::OpenDownloads => "Open Downloads folder",
            Self::GoHome => "Go to Home",
            Self::GoMedia => "Go to Media",
            Self::GoNotes => "Go to Notes",
            Self::GoBrowser => "Go to Browser",
            Self::GoFonts => "Go to Fonts",
            Self::GoRemoveBg => "Go to Remove BG",
            Self::GoConvert => "Go to Video Converter",
            Self::GoSfx => "Go to SFX",
            Self::GoMusic => "Go to Music",
            Self::GoVideo => "Go to Video",
        }
    }

    pub fn group(self) -> ShortcutGroup {
        match self {
            Self::ToggleWindow
            | Self::ToggleDock
            | Self::ToggleCollapse
            | Self::CycleDockEdge => ShortcutGroup::Global,
            Self::CommandPalette
            | Self::ToggleSidebar
            | Self::TogglePin
            | Self::OpenSettings
            | Self::NewNote
            | Self::OpenDownloads => ShortcutGroup::Window,
            Self::GoHome
            | Self::GoMedia
            | Self::GoNotes
            | Self::GoBrowser
            | Self::GoFonts
            | Self::GoRemoveBg
            | Self::GoConvert
            | Self::GoSfx
            | Self::GoMusic
            | Self::GoVideo => ShortcutGroup::Views,
        }
    }

    pub fn is_global(self) -> bool {
        self.group() == ShortcutGroup::Global
    }

    pub fn default_chord(self) -> &'static str {
        match self {
            Self::ToggleWindow => "ctrl+shift+k",
            Self::ToggleDock => "ctrl+shift+d",
            Self::ToggleCollapse => "ctrl+alt+d",
            Self::CycleDockEdge => "",
            Self::CommandPalette => "ctrl+k",
            Self::ToggleSidebar => "ctrl+b",
            Self::TogglePin => "ctrl+shift+p",
            Self::OpenSettings => "ctrl+,",
            Self::NewNote => "ctrl+n",
            Self::OpenDownloads => "",
            Self::GoHome => "ctrl+1",
            Self::GoMedia => "ctrl+2",
            Self::GoNotes => "ctrl+3",
            Self::GoBrowser => "ctrl+4",
            Self::GoFonts => "",
            Self::GoRemoveBg => "",
            Self::GoConvert => "",
            Self::GoSfx => "",
            Self::GoMusic => "",
            Self::GoVideo => "",
        }
    }
}

pub fn default_shortcuts() -> HashMap<String, String> {
    let mut map = HashMap::new();
    for action in ShortcutAction::ALL {
        let def = action.default_chord();
        if !def.is_empty() {
            map.insert(action.id().to_string(), def.to_string());
        }
    }
    map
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum YtBrowserCategory {
    Off,
    FirstParty,
    FirefoxFork,
    ChromiumFork,
    CookiesFile,
    CustomFolder,
}

impl YtBrowserCategory {
    pub const ALL: [Self; 6] = [
        Self::Off,
        Self::FirstParty,
        Self::FirefoxFork,
        Self::ChromiumFork,
        Self::CookiesFile,
        Self::CustomFolder,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::FirstParty => "First-party",
            Self::FirefoxFork => "Firefox forks",
            Self::ChromiumFork => "Chromium forks",
            Self::CookiesFile => "cookies.txt",
            Self::CustomFolder => "Custom folder",
        }
    }

    #[allow(dead_code)]
    pub fn from_label(label: &str) -> Self {
        Self::ALL
            .iter()
            .copied()
            .find(|c| c.label() == label)
            .unwrap_or(Self::Off)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum YtCookiesBrowser {
    #[default]
    None,
    // First-party browsers (5)
    Chrome,
    Firefox,
    Brave,
    Edge,
    Opera,
    // Firefox forks (9)
    Waterfox,
    LibreWolf,
    Floorp,
    Zen,
    Mullvad,
    Tor,
    PaleMoon,
    Basilisk,
    Mercury,
    // Chromium forks (12)
    Vivaldi,
    OperaGx,
    Arc,
    Dia,
    Comet,
    Cromite,
    Thorium,
    UngoogledChromium,
    Supermium,
    Helium,
    Chromium,
    Yandex,
    // Custom options
    CookiesFile,
    CustomProfile,
}

impl YtCookiesBrowser {
    pub const ALL: [Self; 29] = [
        Self::None,
        Self::Chrome,
        Self::Firefox,
        Self::Brave,
        Self::Edge,
        Self::Opera,
        Self::Waterfox,
        Self::LibreWolf,
        Self::Floorp,
        Self::Zen,
        Self::Mullvad,
        Self::Tor,
        Self::PaleMoon,
        Self::Basilisk,
        Self::Mercury,
        Self::Vivaldi,
        Self::OperaGx,
        Self::Arc,
        Self::Dia,
        Self::Comet,
        Self::Cromite,
        Self::Thorium,
        Self::UngoogledChromium,
        Self::Supermium,
        Self::Helium,
        Self::Chromium,
        Self::Yandex,
        Self::CookiesFile,
        Self::CustomProfile,
    ];

    pub const FIRST_PARTY: [Self; 5] = [
        Self::Chrome,
        Self::Firefox,
        Self::Brave,
        Self::Edge,
        Self::Opera,
    ];

    pub const FIREFOX_FORKS: [Self; 9] = [
        Self::Waterfox,
        Self::LibreWolf,
        Self::Floorp,
        Self::Zen,
        Self::Mullvad,
        Self::Tor,
        Self::PaleMoon,
        Self::Basilisk,
        Self::Mercury,
    ];

    pub const CHROMIUM_FORKS: [Self; 12] = [
        Self::Vivaldi,
        Self::OperaGx,
        Self::Arc,
        Self::Dia,
        Self::Comet,
        Self::Cromite,
        Self::Thorium,
        Self::UngoogledChromium,
        Self::Supermium,
        Self::Helium,
        Self::Chromium,
        Self::Yandex,
    ];

    pub fn category(self) -> YtBrowserCategory {
        match self {
            Self::None => YtBrowserCategory::Off,
            Self::Chrome | Self::Firefox | Self::Brave | Self::Edge | Self::Opera => {
                YtBrowserCategory::FirstParty
            }
            Self::Waterfox
            | Self::LibreWolf
            | Self::Floorp
            | Self::Zen
            | Self::Mullvad
            | Self::Tor
            | Self::PaleMoon
            | Self::Basilisk
            | Self::Mercury => YtBrowserCategory::FirefoxFork,
            Self::Vivaldi
            | Self::OperaGx
            | Self::Arc
            | Self::Dia
            | Self::Comet
            | Self::Cromite
            | Self::Thorium
            | Self::UngoogledChromium
            | Self::Supermium
            | Self::Helium
            | Self::Chromium
            | Self::Yandex => YtBrowserCategory::ChromiumFork,
            Self::CookiesFile => YtBrowserCategory::CookiesFile,
            Self::CustomProfile => YtBrowserCategory::CustomFolder,
        }
    }

    #[allow(dead_code)]
    pub fn in_category(cat: YtBrowserCategory) -> &'static [Self] {
        match cat {
            YtBrowserCategory::Off => &[Self::None],
            YtBrowserCategory::FirstParty => &Self::FIRST_PARTY,
            YtBrowserCategory::FirefoxFork => &Self::FIREFOX_FORKS,
            YtBrowserCategory::ChromiumFork => &Self::CHROMIUM_FORKS,
            YtBrowserCategory::CookiesFile => &[Self::CookiesFile],
            YtBrowserCategory::CustomFolder => &[Self::CustomProfile],
        }
    }

    pub fn is_gecko(self) -> bool {
        matches!(self, Self::Firefox) || self.category() == YtBrowserCategory::FirefoxFork
    }

    pub fn is_chromium(self) -> bool {
        matches!(self, Self::Chrome | Self::Brave | Self::Edge | Self::Opera)
            || self.category() == YtBrowserCategory::ChromiumFork
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "Off",
            Self::Chrome => "Chrome",
            Self::Firefox => "Firefox",
            Self::Brave => "Brave",
            Self::Edge => "Edge",
            Self::Opera => "Opera",
            Self::Waterfox => "Waterfox",
            Self::LibreWolf => "LibreWolf",
            Self::Floorp => "Floorp",
            Self::Zen => "Zen Browser",
            Self::Mullvad => "Mullvad Browser",
            Self::Tor => "Tor Browser",
            Self::PaleMoon => "Pale Moon",
            Self::Basilisk => "Basilisk",
            Self::Mercury => "Mercury",
            Self::Vivaldi => "Vivaldi",
            Self::OperaGx => "Opera GX",
            Self::Arc => "Arc",
            Self::Dia => "Dia",
            Self::Comet => "Comet",
            Self::Cromite => "Cromite",
            Self::Thorium => "Thorium",
            Self::UngoogledChromium => "Ungoogled Chromium",
            Self::Supermium => "Supermium",
            Self::Helium => "Helium",
            Self::Chromium => "Chromium",
            Self::Yandex => "Yandex",
            Self::CookiesFile => "Custom cookies.txt",
            Self::CustomProfile => "Custom profile folder",
        }
    }

    #[allow(dead_code)]
    pub fn from_label(label: &str) -> Self {
        let clean = label.trim().trim_end_matches(" (installed)").trim();
        Self::ALL
            .iter()
            .copied()
            .find(|b| b.label() == clean)
            .unwrap_or(Self::None)
    }
}

pub const YT_AUDIO_QUALITY_PRESETS: &[(&str, &str)] = &[
    ("best", "Best"),
    ("320k", "320 kbps"),
    ("256k", "256 kbps"),
    ("192k", "192 kbps"),
    ("128k", "128 kbps"),
];

pub fn yt_audio_quality_label(val: &str) -> &'static str {
    YT_AUDIO_QUALITY_PRESETS
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(val))
        .map(|(_, l)| *l)
        .unwrap_or("Best")
}

pub fn parse_yt_audio_quality(label: &str) -> &'static str {
    YT_AUDIO_QUALITY_PRESETS
        .iter()
        .find(|(_, l)| *l == label)
        .map(|(k, _)| *k)
        .unwrap_or("best")
}

pub const YT_FILENAME_PRESETS: &[(&str, &str, &str)] = &[
    ("title", "Title", "%(title).120s.%(ext)s"),
    ("artist_title", "Artist - Title", "%(uploader,artist)s - %(title).100s.%(ext)s"),
    ("channel_title", "Channel - Title", "%(channel,uploader)s - %(title).100s.%(ext)s"),
    ("title_id", "Title [ID]", "%(title).100s [%(id)s].%(ext)s"),
    ("artist_title_id", "Artist - Title [ID]", "%(uploader,artist)s - %(title).90s [%(id)s].%(ext)s"),
    ("date_title", "Date - Title", "%(upload_date>%Y-%m-%d)s - %(title).100s.%(ext)s"),
    ("date_artist_title", "Date - Artist - Title", "%(upload_date>%Y-%m-%d)s - %(uploader,artist)s - %(title).90s.%(ext)s"),
    ("title_res", "Title [Quality]", "%(title).100s [%(height)sp].%(ext)s"),
    ("track_title", "Track # - Title", "%(playlist_index&{:02d} - |)s%(title).100s.%(ext)s"),
    ("id_only", "Video ID", "%(id)s.%(ext)s"),
    ("custom", "Custom", "%(title).120s.%(ext)s"),
];

pub fn yt_filename_preset_label(val: &str) -> &'static str {
    YT_FILENAME_PRESETS
        .iter()
        .find(|(k, _, _)| k.eq_ignore_ascii_case(val))
        .map(|(_, l, _)| *l)
        .unwrap_or("Title")
}

pub fn parse_yt_filename_preset(label: &str) -> &'static str {
    YT_FILENAME_PRESETS
        .iter()
        .find(|(_, l, _)| *l == label)
        .map(|(k, _, _)| *k)
        .unwrap_or("title")
}

pub const YT_SPONSORBLOCK_PRESETS: &[(&str, &str)] = &[
    ("off", "Off"),
    ("remove", "Remove sponsors"),
    ("mark", "Mark as chapters"),
];

pub fn yt_sponsorblock_label(val: &str) -> &'static str {
    YT_SPONSORBLOCK_PRESETS
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(val))
        .map(|(_, l)| *l)
        .unwrap_or("Off")
}

pub fn parse_yt_sponsorblock(label: &str) -> &'static str {
    YT_SPONSORBLOCK_PRESETS
        .iter()
        .find(|(_, l)| *l == label)
        .map(|(k, _)| *k)
        .unwrap_or("off")
}

pub const YT_RATE_LIMIT_PRESETS: &[(&str, &str)] = &[
    ("", "Unlimited"),
    ("1M", "1 MB/s"),
    ("5M", "5 MB/s"),
    ("10M", "10 MB/s"),
    ("25M", "25 MB/s"),
];

pub fn yt_rate_limit_label(val: &str) -> &'static str {
    YT_RATE_LIMIT_PRESETS
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(val.trim()))
        .map(|(_, l)| *l)
        .unwrap_or("Unlimited")
}

pub fn parse_yt_rate_limit(label: &str) -> &'static str {
    YT_RATE_LIMIT_PRESETS
        .iter()
        .find(|(_, l)| *l == label)
        .map(|(k, _)| *k)
        .unwrap_or("")
}

pub const YT_RETRIES_PRESETS: &[(u32, &str)] = &[
    (3, "3 retries"),
    (5, "5 retries"),
    (10, "10 retries"),
    (20, "20 retries"),
];

pub fn yt_retries_label(n: u32) -> &'static str {
    YT_RETRIES_PRESETS
        .iter()
        .find(|(k, _)| *k == n)
        .map(|(_, l)| *l)
        .unwrap_or("5 retries")
}

pub fn parse_yt_retries(label: &str) -> u32 {
    YT_RETRIES_PRESETS
        .iter()
        .find(|(_, l)| *l == label)
        .map(|(k, _)| *k)
        .unwrap_or(5)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppConfig {
    pub override_root: String,
    pub auto_hide_premiere: bool,
    pub hide_to_tray: bool,
    pub always_on_top: bool,
    pub dock_mode: DockMode,
    pub dock_position: DockMode,
    pub dock_pinned: bool,
    pub auto_dock_target_apps: bool,
    pub target_apps: Vec<TargetApp>,
    pub tab_bar_position: TabBarPosition,
    pub sidebar_position: SidebarPosition,
    pub auto_collapse: bool,
    pub expanded_width: i32,
    pub expanded_height: i32,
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
    pub ytdlp_cookies_profile: String,
    pub ytdlp_cookies_file: String,
    pub ytdlp_cookies_container: String,
    pub ytdlp_default_audio_format: String,
    pub ytdlp_audio_quality: String,
    pub ytdlp_default_video_quality: String,
    pub ytdlp_default_video_container: String,
    pub ytdlp_prefer_mp4_compat: bool,
    pub ytdlp_output_dir: String,
    pub ytdlp_filename_template: String,
    pub ytdlp_custom_template: String,
    pub ytdlp_embed_metadata: bool,
    pub ytdlp_embed_thumbnail: bool,
    pub ytdlp_write_subtitles: bool,
    pub ytdlp_sub_langs: String,
    pub ytdlp_split_chapters: bool,
    pub ytdlp_sponsorblock: String,
    pub ytdlp_no_playlist: bool,
    pub ytdlp_use_deno_js: bool,
    pub ytdlp_remote_ejs: bool,
    pub ytdlp_force_ipv4: bool,
    pub ytdlp_rate_limit: String,
    pub ytdlp_retries: u32,
    pub ytdlp_proxy: String,
    pub ytdlp_extra_args: String,
    pub ytdlp_grid_view: bool,
    pub font_default_format: String,
    pub font_include_italic_default: bool,
    pub vc_default_format: String,
    pub vc_default_codec: String,
    pub vc_default_resolution: String,
    pub rmbg_default_engine: String,
    pub sfx_auto_cache: bool,
    pub auto_check_updates: bool,
    pub global_hotkey: String,
    pub shortcuts: HashMap<String, String>,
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
            dock_position: DockMode::Right,
            dock_pinned: false,
            auto_dock_target_apps: true,
            target_apps: default_target_apps(),
            tab_bar_position: TabBarPosition::Top,
            sidebar_position: SidebarPosition::Left,
            auto_collapse: true,
            expanded_width: crate::platform::docking::DEFAULT_EXPANDED_WIDTH,
            expanded_height: crate::platform::docking::DEFAULT_EXPANDED_HEIGHT,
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
            ytdlp_cookies_profile: String::new(),
            ytdlp_cookies_file: String::new(),
            ytdlp_cookies_container: String::new(),
            ytdlp_default_audio_format: "mp3".into(),
            ytdlp_audio_quality: "best".into(),
            ytdlp_default_video_quality: "best".into(),
            ytdlp_default_video_container: "mp4".into(),
            ytdlp_prefer_mp4_compat: true,
            ytdlp_output_dir: String::new(),
            ytdlp_filename_template: "title".into(),
            ytdlp_custom_template: "%(title).120s.%(ext)s".into(),
            ytdlp_embed_metadata: true,
            ytdlp_embed_thumbnail: true,
            ytdlp_write_subtitles: false,
            ytdlp_sub_langs: "en".into(),
            ytdlp_split_chapters: false,
            ytdlp_sponsorblock: "off".into(),
            ytdlp_no_playlist: true,
            ytdlp_use_deno_js: true,
            ytdlp_remote_ejs: false,
            ytdlp_force_ipv4: false,
            ytdlp_rate_limit: String::new(),
            ytdlp_retries: 5,
            ytdlp_proxy: String::new(),
            ytdlp_extra_args: String::new(),
            ytdlp_grid_view: false,
            font_default_format: "ttf".into(),
            font_include_italic_default: false,
            vc_default_format: "mp4".into(),
            vc_default_codec: "h264".into(),
            vc_default_resolution: "source".into(),
            rmbg_default_engine: "auto".into(),
            sfx_auto_cache: true,
            auto_check_updates: true,
            global_hotkey: "ctrl+shift+k".into(),
            shortcuts: default_shortcuts(),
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
    pub fn preferred_dock_mode(&self) -> DockMode {
        if self.dock_position != DockMode::Off {
            self.dock_position
        } else if self.dock_mode != DockMode::Off {
            self.dock_mode
        } else {
            DockMode::Right
        }
    }

    pub fn shortcut_for(&self, action: ShortcutAction) -> String {
        if let Some(val) = self.shortcuts.get(action.id()) {
            return val.trim().to_lowercase();
        }
        if action == ShortcutAction::ToggleWindow && !self.global_hotkey.trim().is_empty() {
            return self.global_hotkey.trim().to_lowercase();
        }
        action.default_chord().to_string()
    }

    pub fn set_shortcut(&mut self, action: ShortcutAction, chord: &str) {
        let normalized = chord.trim().to_lowercase();
        self.shortcuts.insert(action.id().to_string(), normalized.clone());
        if action == ShortcutAction::ToggleWindow {
            self.global_hotkey = normalized;
        }
    }

    pub fn reset_shortcuts(&mut self) {
        self.shortcuts = default_shortcuts();
        self.global_hotkey = ShortcutAction::ToggleWindow.default_chord().to_string();
    }

    pub fn global_shortcuts_map(&self) -> HashMap<ShortcutAction, String> {
        let mut map = HashMap::new();
        for action in ShortcutAction::GLOBAL {
            let chord = self.shortcut_for(action);
            if !chord.is_empty() {
                map.insert(action, chord);
            }
        }
        map
    }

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
