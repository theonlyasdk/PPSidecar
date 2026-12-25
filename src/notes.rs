use crate::cache;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const NOTES_FILE: &str = "notes.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteEntry {
    pub id: String,
    pub title: String,
    pub body: String,
    pub updated_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotesStore {
    pub active_id: String,
    pub notes: Vec<NoteEntry>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

impl Default for NotesStore {
    fn default() -> Self {
        let first = NoteEntry {
            id: "note-1".into(),
            title: "Quick Note".into(),
            body: String::new(),
            updated_at: now_ms(),
        };
        Self {
            active_id: first.id.clone(),
            notes: vec![first],
        }
    }
}

pub fn notes_path(override_root: Option<&str>) -> PathBuf {
    cache::app_data_root(override_root).join(NOTES_FILE)
}

pub fn load(override_root: Option<&str>) -> NotesStore {
    load_from(&notes_path(override_root))
}

pub fn load_from(path: &std::path::Path) -> NotesStore {
    let mut store: NotesStore = std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    if store.notes.is_empty() {
        store = NotesStore::default();
    }
    if !store.notes.iter().any(|n| n.id == store.active_id) {
        store.active_id = store.notes[0].id.clone();
    }
    store
}

pub fn save(store: &NotesStore, override_root: Option<&str>) {
    save_to(&notes_path(override_root), store);
}

pub fn save_to(path: &std::path::Path, store: &NotesStore) {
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

impl NotesStore {
    pub fn active(&self) -> Option<&NoteEntry> {
        self.notes
            .iter()
            .find(|n| n.id == self.active_id)
            .or_else(|| self.notes.first())
    }

    pub fn active_mut(&mut self) -> &mut NoteEntry {
        let idx = self
            .notes
            .iter()
            .position(|n| n.id == self.active_id)
            .unwrap_or(0);
        &mut self.notes[idx]
    }

    pub fn create_note(&mut self) -> String {
        let id = format!("note-{}", now_ms());
        let num = self.notes.len() + 1;
        let entry = NoteEntry {
            id: id.clone(),
            title: format!("Note {num}"),
            body: String::new(),
            updated_at: now_ms(),
        };
        self.notes.insert(0, entry);
        self.active_id = id.clone();
        id
    }

    pub fn delete_active(&mut self) {
        if self.notes.len() <= 1 {
            if let Some(n) = self.notes.first_mut() {
                n.title = "Quick Note".into();
                n.body.clear();
                n.updated_at = now_ms();
                self.active_id = n.id.clone();
            }
            return;
        }
        let target = self.active_id.clone();
        self.notes.retain(|n| n.id != target);
        if let Some(first) = self.notes.first() {
            self.active_id = first.id.clone();
        }
    }

    pub fn touch_active(&mut self, title: &str, body: &str) {
        let e = self.active_mut();
        if e.title != title || e.body != body {
            e.title = title.to_string();
            e.body = body.to_string();
            e.updated_at = now_ms();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_round_trip_and_crud() {
        let dir = std::env::temp_dir().join(format!("ppsidecar_notes_test_{}", std::process::id()));
        let path = dir.join("notes.json");
        let _ = std::fs::remove_dir_all(&dir);

        let mut store = NotesStore::default();
        store.touch_active("Edit Checklist", "- Trim intro\n- Color grade");
        let second = store.create_note();
        store.touch_active("Timestamps", "00:12 hook");
        save_to(&path, &store);

        let mut loaded = load_from(&path);
        assert_eq!(loaded.notes.len(), 2);
        assert_eq!(loaded.active_id, second);
        assert_eq!(loaded.active().unwrap().title, "Timestamps");
        loaded.delete_active();
        assert_eq!(loaded.notes.len(), 1);
        assert_eq!(loaded.active().unwrap().title, "Edit Checklist");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
