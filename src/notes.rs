use crate::cache;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static NOTE_SEQ: AtomicU64 = AtomicU64::new(0);

fn next_note_id() -> String {
    let seq = NOTE_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("note-{}-{seq}", now_ms())
}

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
        let id = next_note_id();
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

    #[cfg(test)]
    pub fn delete_active(&mut self) {
        let active = self.active_id.clone();
        self.delete_by_id(&active);
    }

    pub fn duplicate_note(&mut self, id: &str) -> Option<String> {
        let src = self.notes.iter().find(|n| n.id == id)?.clone();
        let new_id = next_note_id();
        let copy = NoteEntry {
            id: new_id.clone(),
            title: format!("{} (copy)", src.title),
            body: src.body,
            updated_at: now_ms(),
        };
        let pos = self.notes.iter().position(|n| n.id == id).unwrap_or(0);
        self.notes.insert(pos + 1, copy);
        self.active_id = new_id.clone();
        Some(new_id)
    }

    pub fn delete_by_id(&mut self, id: &str) {
        if self.notes.len() <= 1 {
            if let Some(n) = self.notes.first_mut() {
                n.title = "Quick Note".into();
                n.body.clear();
                n.updated_at = now_ms();
                self.active_id = n.id.clone();
            }
            return;
        }
        self.notes.retain(|n| n.id != id);
        if !self.notes.iter().any(|n| n.id == self.active_id) {
            if let Some(first) = self.notes.first() {
                self.active_id = first.id.clone();
            }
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

/// Smart Enter continuation for Markdown todo lists, bullet lists, numbered lists, and quotes.
/// Returns `true` if handled (preventing default newline insertion).
pub fn smart_enter(edit: &mut rune::TextEdit) -> bool {
    let (start, end) = edit.range();
    if start != end || !edit.text.is_char_boundary(start) {
        return false;
    }
    let before = &edit.text[..start];
    let line_start = before.rfind('\n').map(|i| i + 1).unwrap_or(0);
    let line_before = &before[line_start..];
    let line_end = edit.text[start..]
        .find('\n')
        .map(|i| start + i)
        .unwrap_or(edit.text.len());
    let full_line = &edit.text[line_start..line_end];

    let indent_len = line_before
        .bytes()
        .take_while(|b| *b == b' ' || *b == b'\t')
        .count();
    let indent = &line_before[..indent_len];
    let rest_before = &line_before[indent_len..];
    let rest_full = &full_line[indent_len..];

    // Helper: empty prefix on Enter exits the list by clearing the marker.
    let clear_prefix = |edit: &mut rune::TextEdit, prefix_len: usize| {
        edit.anchor = line_start;
        edit.focus = (line_start + indent_len + prefix_len).min(edit.text.len());
        edit.insert("");
    };

    // 1) Task list: `- [ ] `, `- [x] `, `- [X] `, `* [ ] `, `* [x] `
    for bullet in ["- ", "* ", "+ "] {
        if let Some(after_b) = rest_before.strip_prefix(bullet) {
            for box_tok in ["[ ] ", "[x] ", "[X] "] {
                if after_b.starts_with(box_tok) {
                    let plen = bullet.len() + box_tok.len();
                    let content = rest_full.get(plen..).unwrap_or("").trim();
                    if content.is_empty() {
                        clear_prefix(edit, plen);
                    } else {
                        edit.insert(&format!("\n{indent}{bullet}[ ] "));
                    }
                    return true;
                }
            }
            let content = rest_full.get(bullet.len()..).unwrap_or("").trim();
            if content.is_empty() {
                clear_prefix(edit, bullet.len());
            } else {
                edit.insert(&format!("\n{indent}{bullet}"));
            }
            return true;
        }
    }

    // 2) Numbered list: `1. `, `2. `, ...
    let digits_len = rest_before.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits_len > 0 && rest_before[digits_len..].starts_with(". ") {
        let plen = digits_len + 2;
        let content = rest_full.get(plen..).unwrap_or("").trim();
        if content.is_empty() {
            clear_prefix(edit, plen);
        } else if let Ok(n) = rest_before[..digits_len].parse::<u64>() {
            edit.insert(&format!("\n{indent}{}. ", n.saturating_add(1)));
        } else {
            return false;
        }
        return true;
    }

    // 3) Blockquote: `> ` (supports nested `> > `)
    if rest_before.starts_with("> ") {
        let mut qlen = 0;
        while rest_before[qlen..].starts_with("> ") {
            qlen += 2;
        }
        let prefix = &rest_before[..qlen];
        let content = rest_full.get(qlen..).unwrap_or("").trim();
        if content.is_empty() {
            clear_prefix(edit, qlen);
        } else {
            edit.insert(&format!("\n{indent}{prefix}"));
        }
        return true;
    }

    false
}

fn matching_close(open: char) -> Option<char> {
    match open {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        '"' => Some('"'),
        '\'' => Some('\''),
        '`' => Some('`'),
        '*' => Some('*'),
        '_' => Some('_'),
        '~' => Some('~'),
        _ => None,
    }
}

fn is_closing_delim(c: char) -> bool {
    matches!(c, ')' | ']' | '}' | '"' | '\'' | '`' | '*' | '_' | '~')
}

/// Auto-closes brackets, quotes, and Markdown marks (`*`, `_`, `~`, `` ` ``), wraps selected text,
/// and skips over an already-inserted closing delimiter. Returns `true` if handled.
pub fn smart_key_pair(edit: &mut rune::TextEdit, ch: char) -> bool {
    let (start, end) = edit.range();
    if !edit.text.is_char_boundary(start) || !edit.text.is_char_boundary(end) {
        return false;
    }

    // Wrap non-empty selection with opening + closing delimiter.
    if start < end {
        if let Some(close) = matching_close(ch) {
            let inner = edit.text[start..end].to_string();
            let wrapped = format!("{ch}{inner}{close}");
            edit.insert(&wrapped);
            edit.anchor = start + ch.len_utf8();
            edit.focus = start + ch.len_utf8() + inner.len();
            return true;
        }
        return false;
    }

    let prev = edit.text[..start].chars().next_back();
    let next = edit.text[start..].chars().next();

    // Double Markdown emphasis marks (`*|*` + `*` -> `**|**`, same for `_`, `~`).
    if matches!(ch, '*' | '_' | '~') && prev == Some(ch) && next == Some(ch) {
        let pair = format!("{ch}{ch}");
        edit.insert(&pair);
        let mid = start + ch.len_utf8();
        edit.anchor = mid;
        edit.focus = mid;
        return true;
    }

    // Skip over existing closing delimiter directly ahead of caret.
    if is_closing_delim(ch) && next == Some(ch) {
        let next_pos = start + ch.len_utf8();
        edit.anchor = next_pos;
        edit.focus = next_pos;
        return true;
    }

    // Avoid auto-closing apostrophes inside contractions (`don't`, `it's`).
    if ch == '\'' && prev.map(|c| c.is_alphanumeric()).unwrap_or(false) {
        return false;
    }

    if let Some(close) = matching_close(ch) {
        let pair = format!("{ch}{close}");
        edit.insert(&pair);
        let mid = start + ch.len_utf8();
        edit.anchor = mid;
        edit.focus = mid;
        return true;
    }

    false
}

/// Deletes both halves of an empty auto-closed pair on Backspace.
pub fn smart_backspace(edit: &mut rune::TextEdit) -> bool {
    let (start, end) = edit.range();
    if start != end || start == 0 || !edit.text.is_char_boundary(start) {
        return false;
    }
    let Some(prev) = edit.text[..start].chars().next_back() else {
        return false;
    };
    let Some(next) = edit.text[start..].chars().next() else {
        return false;
    };
    if matching_close(prev) == Some(next) {
        edit.anchor = start - prev.len_utf8();
        edit.focus = start + next.len_utf8();
        edit.insert("");
        return true;
    }
    false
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

    #[test]
    fn smart_enter_and_auto_close_pairs_work() {
        let mut e = rune::TextEdit::new("- [x] done");
        e.anchor = e.text.len();
        e.focus = e.text.len();
        assert!(smart_enter(&mut e));
        assert_eq!(e.text, "- [x] done\n- [ ] ");

        let mut num = rune::TextEdit::new("1. first");
        num.anchor = num.text.len();
        num.focus = num.text.len();
        assert!(smart_enter(&mut num));
        assert_eq!(num.text, "1. first\n2. ");

        let mut empty_b = rune::TextEdit::new("- ");
        empty_b.anchor = 2;
        empty_b.focus = 2;
        assert!(smart_enter(&mut empty_b));
        assert_eq!(empty_b.text, "");

        let mut pair = rune::TextEdit::new("");
        assert!(smart_key_pair(&mut pair, '('));
        assert_eq!(pair.text, "()");
        assert_eq!(pair.focus, 1);
        // Typing closing paren skips over it
        assert!(smart_key_pair(&mut pair, ')'));
        assert_eq!(pair.text, "()");
        assert_eq!(pair.focus, 2);

        // Bold double-asterisk expansion
        let mut md = rune::TextEdit::new("");
        assert!(smart_key_pair(&mut md, '*'));
        assert!(smart_key_pair(&mut md, '*'));
        assert_eq!(md.text, "****");
        assert_eq!(md.focus, 2);
        assert!(smart_backspace(&mut md));
        assert_eq!(md.text, "**");
    }
}
