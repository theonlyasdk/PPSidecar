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

pub fn hotkey_label(chord: &str) -> &'static str {
    let lower = chord.trim().to_lowercase();
    HOTKEY_PRESETS
        .iter()
        .find(|(c, _)| *c == lower)
        .map(|(_, l)| *l)
        .unwrap_or("Ctrl+Shift+K")
}

pub fn hotkey_chord(label: &str) -> &'static str {
    HOTKEY_PRESETS
        .iter()
        .find(|(_, l)| *l == label)
        .map(|(c, _)| *c)
        .unwrap_or("ctrl+shift+k")
}

pub fn hotkey_keys(chord: &str) -> Vec<&'static str> {
    match chord.trim().to_lowercase().as_str() {
        "ctrl+shift+p" => vec!["CTRL", "SHIFT", "P"],
        "ctrl+shift+space" => vec!["CTRL", "SHIFT", "SPACE"],
        "ctrl+alt+k" => vec!["CTRL", "ALT", "K"],
        "ctrl+alt+p" => vec!["CTRL", "ALT", "P"],
        "alt+space" => vec!["ALT", "SPACE"],
        _ => vec!["CTRL", "SHIFT", "K"],
    }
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
    Settings,
}

impl PinnedTab {
    pub const ALL: [Self; 5] = [Self::Home, Self::Media, Self::Notes, Self::Browser, Self::Settings];

    pub fn label(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Media => "Media",
            Self::Notes => "Notes",
            Self::Browser => "Browser",
            Self::Settings => "Settings",
        }
    }

    pub fn key_suffix(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Media => "media",
            Self::Notes => "notes",
            Self::Browser => "browser",
            Self::Settings => "settings",
        }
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
    pub auto_check_updates: bool,
    pub global_hotkey: String,
    pub bookmarks: Vec<BrowserBookmark>,
    pub pinned_tabs: Vec<PinnedTab>,
    pub enabled_providers: HashMap<String, bool>,
    pub recent_images: Vec<String>,
    pub recent_gifs: Vec<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        let mut enabled_providers = HashMap::new();
        for id in ["bing", "openverse", "wikimedia", "tenor", "giphy"] {
            enabled_providers.insert(id.to_string(), true);
        }
        Self {
            override_root: String::new(),
            auto_hide_premiere: false,
            hide_to_tray: true,
            always_on_top: true,
            dock_mode: DockMode::Off,
            auto_collapse: true,
            expanded_width: crate::platform::docking::DEFAULT_EXPANDED_WIDTH,
            ui_scale: 1.0,
            show_menu_button: false,
            settings_rail_width: 132.0,
            max_cache_mb: 500,
            browser_auto_import: true,
            browser_adblock: true,
            auto_check_updates: true,
            global_hotkey: "ctrl+shift+k".into(),
            bookmarks: default_bookmarks(),
            pinned_tabs: PinnedTab::ALL.to_vec(),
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
                // Keep canonical display order
                self.pinned_tabs
                    .sort_by_key(|t| PinnedTab::ALL.iter().position(|x| x == t).unwrap_or(99));
            }
        } else {
            self.pinned_tabs.retain(|t| *t != tab);
        }
    }

    pub fn toggle_tab_pinned(&mut self, tab: PinnedTab) {
        let next = !self.is_tab_pinned(tab);
        self.set_tab_pinned(tab, next);
    }

    pub fn is_provider_enabled(&self, id: &str) -> bool {
        self.enabled_providers.get(id).copied().unwrap_or(true)
    }

    pub fn enabled_list(&self, mode: SearchMode) -> Vec<String> {
        let candidates: &[&str] = match mode {
            SearchMode::Images => &["bing", "openverse", "wikimedia"],
            SearchMode::Gifs => &["tenor", "giphy", "bing"],
            SearchMode::Video | SearchMode::Sfx | SearchMode::Music => &[],
        };
        candidates
            .iter()
            .filter(|id| self.is_provider_enabled(id))
            .map(|s| (*s).to_string())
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
