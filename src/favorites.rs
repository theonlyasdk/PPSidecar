use crate::cache;
use crate::providers::{CacheState, MediaItem};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const FAVORITES_FILE: &str = "favorites.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SavedItem {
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
    pub cached_path: Option<String>,
    pub saved_at: u64,
}

impl SavedItem {
    pub fn from_media(item: &MediaItem) -> Self {
        Self {
            id: item.id.clone(),
            title: item.title.clone(),
            source: item.source.clone(),
            source_label: item.source_label.clone(),
            source_page_url: item.source_page_url.clone(),
            thumb_url: item.thumb_url.clone(),
            full_url: item.full_url.clone(),
            width: item.width,
            height: item.height,
            extension: item.extension.clone(),
            has_alpha_hint: item.has_alpha_hint,
            license_hint: item.license_hint.clone(),
            cached_path: item.cached_path.clone(),
            saved_at: now_ms(),
        }
    }

    pub fn to_media_item(&self) -> MediaItem {
        let valid_cache = self
            .cached_path
            .as_ref()
            .filter(|p| std::path::Path::new(p).exists())
            .cloned();
        MediaItem {
            id: self.id.clone(),
            title: self.title.clone(),
            source: self.source.clone(),
            source_label: self.source_label.clone(),
            source_page_url: self.source_page_url.clone(),
            thumb_url: self.thumb_url.clone(),
            full_url: self.full_url.clone(),
            width: self.width,
            height: self.height,
            extension: self.extension.clone(),
            has_alpha_hint: self.has_alpha_hint,
            license_hint: self.license_hint.clone(),
            quality_score: 80,
            cache_state: if valid_cache.is_some() {
                CacheState::Cached
            } else {
                CacheState::Idle
            },
            cached_path: valid_cache,
            cache_error: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FavoritePack {
    pub id: String,
    pub name: String,
    pub items: Vec<SavedItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FavoritesStore {
    pub packs: Vec<FavoritePack>,
}

impl Default for FavoritesStore {
    fn default() -> Self {
        Self {
            packs: vec![FavoritePack {
                id: "saved".into(),
                name: "Saved".into(),
                items: Vec::new(),
            }],
        }
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn favorites_path(override_root: Option<&str>) -> PathBuf {
    cache::app_data_root(override_root).join(FAVORITES_FILE)
}

pub fn load(override_root: Option<&str>) -> FavoritesStore {
    load_from(&favorites_path(override_root))
}

pub fn load_from(path: &std::path::Path) -> FavoritesStore {
    let mut store: FavoritesStore = std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    if store.packs.is_empty() {
        store = FavoritesStore::default();
    }
    store
}

pub fn save(store: &FavoritesStore, override_root: Option<&str>) {
    save_to(&favorites_path(override_root), store);
}

pub fn save_to(path: &std::path::Path, store: &FavoritesStore) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(store) {
        let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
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

impl FavoritesStore {
    pub fn contains(&self, item_id: &str) -> bool {
        self.packs
            .iter()
            .any(|p| p.items.iter().any(|i| i.id == item_id))
    }

    #[cfg(test)]
    pub fn pack_contains(&self, pack_id: &str, item_id: &str) -> bool {
        self.packs
            .iter()
            .find(|p| p.id == pack_id)
            .map(|p| p.items.iter().any(|i| i.id == item_id))
            .unwrap_or(false)
    }

    pub fn toggle_in_pack(&mut self, pack_id: &str, item: &MediaItem) -> bool {
        if let Some(pack) = self.packs.iter_mut().find(|p| p.id == pack_id) {
            if let Some(pos) = pack.items.iter().position(|i| i.id == item.id) {
                pack.items.remove(pos);
                return false;
            }
            pack.items.insert(0, SavedItem::from_media(item));
            return true;
        }
        if let Some(first) = self.packs.first_mut() {
            if let Some(pos) = first.items.iter().position(|i| i.id == item.id) {
                first.items.remove(pos);
                return false;
            }
            first.items.insert(0, SavedItem::from_media(item));
            return true;
        }
        false
    }

    pub fn add_pack(&mut self, name: &str) -> Option<String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return None;
        }
        let slug = cache::slugify(trimmed);
        let id = if self.packs.iter().any(|p| p.id == slug) {
            format!("{slug}-{}", now_ms() % 10000)
        } else {
            slug
        };
        self.packs.push(FavoritePack {
            id: id.clone(),
            name: trimmed.to_string(),
            items: Vec::new(),
        });
        Some(id)
    }

    pub fn remove_pack(&mut self, pack_id: &str) -> bool {
        if pack_id == "saved" || self.packs.len() <= 1 {
            return false;
        }
        let before = self.packs.len();
        self.packs.retain(|p| p.id != pack_id);
        self.packs.len() != before
    }

    pub fn all_items(&self, pack_filter: Option<&str>) -> Vec<MediaItem> {
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for pack in &self.packs {
            if let Some(pid) = pack_filter {
                if pack.id != pid {
                    continue;
                }
            }
            for item in &pack.items {
                if seen.insert(item.id.clone()) {
                    out.push(item.to_media_item());
                }
            }
        }
        out
    }

    pub fn total_count(&self) -> usize {
        let mut seen = std::collections::HashSet::new();
        for pack in &self.packs {
            for item in &pack.items {
                seen.insert(item.id.as_str());
            }
        }
        seen.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn favorites_round_trip_and_packs() {
        let dir = std::env::temp_dir().join(format!("ppsidecar_fav_test_{}", std::process::id()));
        let path = dir.join("favorites.json");
        let _ = std::fs::remove_dir_all(&dir);

        let mut store = FavoritesStore::default();
        let pack_id = store.add_pack("Memes").unwrap();
        let item = MediaItem {
            id: "g1".into(),
            title: "Reaction GIF".into(),
            source: "tenor".into(),
            source_label: "Tenor".into(),
            source_page_url: "https://tenor.com/1".into(),
            thumb_url: "https://media.tenor.com/1t.gif".into(),
            full_url: "https://media.tenor.com/1.gif".into(),
            width: 480,
            height: 270,
            extension: "gif".into(),
            has_alpha_hint: false,
            license_hint: None,
            quality_score: 80,
            cache_state: CacheState::Idle,
            cached_path: None,
            cache_error: None,
        };
        assert!(store.toggle_in_pack(&pack_id, &item));
        assert!(store.contains("g1"));
        assert!(store.pack_contains(&pack_id, "g1"));
        assert_eq!(store.all_items(Some(&pack_id)).len(), 1);

        save_to(&path, &store);
        let mut loaded = load_from(&path);
        assert_eq!(loaded.total_count(), 1);
        assert!(loaded.remove_pack(&pack_id));
        assert!(!loaded.contains("g1"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
