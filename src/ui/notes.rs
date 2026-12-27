use crate::notes;
use crate::state::{AppState, NoteViewMode};
use crate::ui::components::Paint;
use crate::ui::icons as ic;
use rune::{Color, Cursor, El, Key, ScrollFade, ScrollSpec, col, el, row, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, Dialog, IconButton, IconButtonVariant, Markdown,
    MarkdownStyle, MenuItem, SegmentedControl, TextArea, TextInput,
};

const SIDEBAR_BREAKPOINT: f32 = 520.0;
const SPLIT_BREAKPOINT: f32 = 640.0;
const NOTES_SIDEBAR_W: f32 = 168.0;

pub fn view(s: &AppState, p: Paint, avail_w: f32, overlays: &mut Vec<El>) -> El {
    let k = p.k;
    let show_sidebar = avail_w >= SIDEBAR_BREAKPOINT;
    let allow_split = avail_w >= SPLIT_BREAKPOINT;

    note_context_menu(s, p, overlays);
    delete_confirm_dialog(s, p, overlays);

    let effective_mode = if s.note_view_mode == NoteViewMode::Split && !allow_split {
        NoteViewMode::Preview
    } else {
        s.note_view_mode
    };

    let mode_seg = if allow_split {
        let idx = match effective_mode {
            NoteViewMode::Edit => 0,
            NoteViewMode::Split => 1,
            NoteViewMode::Preview => 2,
        };
        SegmentedControl::new(&["Edit", "Split", "Preview"], Some(idx))
            .key("note-mode-seg")
            .label("Note view mode")
            .icon(0, &ic::NOTEBOOK_PEN)
            .icon(1, &ic::PANEL_LEFT)
            .icon(2, &ic::EYE)
            .help(0, "Edit raw Markdown")
            .help(1, "Side-by-side editor and Markdown preview")
            .help(2, "Render Markdown preview")
            .fit()
            .flat()
            .on_pick(|s: &mut AppState, i, _| {
                let next = match i {
                    1 => NoteViewMode::Split,
                    2 => NoteViewMode::Preview,
                    _ => NoteViewMode::Edit,
                };
                s.set_note_view_mode(next);
            })
            .build(k)
    } else {
        let idx = match effective_mode {
            NoteViewMode::Edit => 0,
            NoteViewMode::Split | NoteViewMode::Preview => 1,
        };
        SegmentedControl::new(&["Edit", "Preview"], Some(idx))
            .key("note-mode-seg")
            .label("Note view mode")
            .icon(0, &ic::NOTEBOOK_PEN)
            .icon(1, &ic::EYE)
            .help(0, "Edit raw Markdown")
            .help(1, "Render Markdown preview")
            .fit()
            .flat()
            .on_pick(|s: &mut AppState, i, _| {
                let next = if i == 1 {
                    NoteViewMode::Preview
                } else {
                    NoteViewMode::Edit
                };
                s.set_note_view_mode(next);
            })
            .build(k)
    };

    let action_btns = row()
        .gap(4.0)
        .center_y()
        .child(mode_seg)
        .child(
            IconButton::new(&ic::PLUS)
                .label("New note")
                .help("Create a new note")
                .variant(IconButtonVariant::Neutral)
                .control_size(ControlSize::Small)
                .on_press(|s: &mut AppState| s.create_new_note())
                .build(k)
                .key("note-new-btn"),
        )
        .child(
            IconButton::new(&ic::TRASH_2)
                .label("Delete note")
                .help("Delete the current note")
                .variant(IconButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .on_press(|s: &mut AppState| s.delete_active_note())
                .build(k)
                .key("note-del-btn"),
        );

    let top_bar = if show_sidebar {
        row()
            .key("notes-topbar")
            .w_full()
            .gap(8.0)
            .center_y()
            .justify_between()
            .child(el().grow(1.0).min_w(0.0).child(title_input(s, p)))
            .child(action_btns)
    } else {
        let mut tabs = row()
            .key("notes-tabs")
            .grow(1.0)
            .min_w(0.0)
            .gap(4.0)
            .center_y()
            .scroll_x()
            .scroll_x_wheel(true)
            .scroll_edge_fade(20.0);

        for note in &s.notes.notes {
            let active = note.id == s.notes.active_id;
            let id_press = note.id.clone();
            let id_ctx = note.id.clone();
            let id_mid = note.id.clone();
            let display_title = if note.title.trim().is_empty() {
                "Untitled"
            } else {
                note.title.trim()
            };
            tabs = tabs.child(
                row()
                    .key(format!("note-tab-{}", note.id))
                    .role("tab")
                    .label(display_title.to_string())
                    .help("Right-click for options · Middle-click to delete")
                    .checked(active)
                    .focusable(true)
                    .cursor(Cursor::Pointer)
                    .h(26.0)
                    .px(8.0)
                    .max_w(140.0)
                    .center_y()
                    .radius(k.radius.sm)
                    .fill(if active { k.c.layer_02 } else { Color::TRANSPARENT })
                    .hover(k.c.hover)
                    .press(k.c.pressed)
                    .on_press(move |s: &mut AppState| s.select_note(&id_press))
                    .on_secondary_press(move |s: &mut AppState, pt, _| {
                        s.open_overlay = None;
                        s.pin_ctx_menu = None;
                        s.note_ctx_menu = Some((id_ctx.clone(), pt));
                    })
                    .on_middle_press(move |s: &mut AppState| {
                        s.request_delete_note(&id_mid);
                    })
                    .child(
                        el().min_w(0.0).clip_x().child(
                            text(display_title.to_string())
                                .font(p.caption())
                                .color(if active { k.c.text_base } else { k.c.text_muted })
                                .a11y_hidden(),
                        ),
                    ),
            );
        }

        row()
            .key("notes-topbar")
            .w_full()
            .gap(6.0)
            .center_y()
            .justify_between()
            .child(tabs)
            .child(action_btns)
    };

    let editor_pane = || {
        let body_editor = TextArea::new(&s.note_body_edit)
            .width(None)
            .auto_grow(14, 200)
            .return_inserts_newline(true)
            .scroll_fade(ScrollFade::strength(16.0))
            .placeholder("Write Markdown: # headings, **bold**, *italic*, - lists, - [ ] tasks…")
            .on_edit(|s: &mut AppState| &mut s.note_body_edit)
            .on_change(|s: &mut AppState, _| s.autosave_active_note())
            .on_key_preview(|s: &mut AppState, ev, _| {
                if ev.mods.ctrl || ev.mods.alt {
                    return false;
                }
                match &ev.key {
                    Key::Enter if !ev.mods.shift => {
                        if notes::smart_enter(&mut s.note_body_edit) {
                            s.autosave_active_note();
                            return true;
                        }
                        false
                    }
                    Key::Backspace => {
                        if notes::smart_backspace(&mut s.note_body_edit) {
                            s.autosave_active_note();
                            return true;
                        }
                        false
                    }
                    Key::Text(t) => {
                        let mut chars = t.chars();
                        if let (Some(ch), None) = (chars.next(), chars.next()) {
                            if notes::smart_key_pair(&mut s.note_body_edit, ch) {
                                s.autosave_active_note();
                                return true;
                            }
                        }
                        false
                    }
                    _ => false,
                }
            })
            .build(k)
            .key("note-body-editor");

        el().key("note-editor-pane")
            .grow(1.0)
            .min_w(0.0)
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .scroll_edge_fade(16.0)
            .child(body_editor)
    };

    let preview_pane = || {
        let src = s.note_body_edit.text.as_str();
        let inner = if src.trim().is_empty() {
            el().w_full().padding(12.0).child(
                text("Nothing to preview yet. Use # headings, **bold**, *italic*, - lists, or - [ ] tasks.")
                    .font(p.caption())
                    .color(k.c.text_faint)
                    .wrap(),
            )
        } else {
            let md_style = MarkdownStyle::from_kit(k).task_checkbox(
                15.0,
                k.radius.sm,
                2.0,
                None,
                k.c.layer_02,
                k.c.text_base,
                k.c.bg_base,
                k.c.border_base,
            );
            Markdown::new(src)
                .key("note-md-preview")
                .style(md_style)
                .selectable(true)
                .on_task(|s: &mut AppState, _blk, offset, checked| {
                    s.toggle_note_task(offset, checked);
                })
                .on_link(|s: &mut AppState, url| {
                    if let Err(e) = crate::platform::win32::open_external_url(url) {
                        s.show_toast(e, true);
                    }
                })
                .build(k)
        };

        col()
            .key("note-preview-pane")
            .grow(1.0)
            .min_w(0.0)
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .scroll_edge_fade(18.0)
            .padding(12.0)
            .radius(k.radius.md)
            .fill(k.c.layer_01)
            .border(p.hair, k.c.border_muted)
            .child(inner)
    };

    let main_area = match effective_mode {
        NoteViewMode::Edit => el().w_full().grow(1.0).min_h(0.0).child(editor_pane()),
        NoteViewMode::Preview => el().w_full().grow(1.0).min_h(0.0).child(preview_pane()),
        NoteViewMode::Split => row()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .gap(10.0)
            .child(editor_pane())
            .child(preview_pane()),
    };

    let body_text = &s.note_body_edit.text;
    let words = body_text.split_whitespace().count();
    let chars = body_text.chars().count();

    let footer = row()
        .key("notes-footer")
        .w_full()
        .center_y()
        .justify_between()
        .child(
            text(format!("{words} words · {chars} chars"))
                .font(p.micro())
                .color(k.c.text_faint),
        )
        .child(
            Button::new("Copy all")
                .variant(ButtonVariant::Ghost)
                .icon(&ic::COPY)
                .control_size(ControlSize::Small)
                .help("Copy note text to clipboard")
                .on_press(|s: &mut AppState| s.copy_active_note())
                .build(k)
                .key("note-copy-btn"),
        );

    let mut editor_col = col()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .fill(k.c.surface_base)
        .padding(12.0)
        .gap(10.0)
        .child(top_bar);

    if !show_sidebar {
        editor_col = editor_col.child(title_input(s, p));
    }

    editor_col = editor_col.child(main_area).child(footer);

    if show_sidebar {
        row()
            .key("notes-view")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(notes_sidebar(s, p))
            .child(editor_col)
    } else {
        editor_col.key("notes-view").w_full()
    }
}

fn title_input(s: &AppState, p: Paint) -> El {
    TextInput::new(&s.note_title_edit)
        .width(None)
        .placeholder("Note title…")
        .text_style(p.heading())
        .on_edit(|s: &mut AppState| &mut s.note_title_edit)
        .on_change(|s: &mut AppState, _| s.autosave_active_note())
        .on_blur(|s: &mut AppState, _| s.autosave_active_note())
        .build(p.k)
        .key("note-title-input")
}

fn notes_sidebar(s: &AppState, p: Paint) -> El {
    let k = p.k;
    let mut list = col()
        .key("notes-sidebar-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .scroll_edge_fade(18.0)
        .gap(2.0);

    for note in &s.notes.notes {
        let active = note.id == s.notes.active_id;
        let id_press = note.id.clone();
        let id_ctx = note.id.clone();
        let id_mid = note.id.clone();
        let display_title = if note.title.trim().is_empty() {
            "Untitled"
        } else {
            note.title.trim()
        };
        let snippet_src = if active {
            s.note_body_edit.text.as_str()
        } else {
            note.body.as_str()
        };
        let snippet = snippet_src
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("Empty note");

        list = list.child(
            col()
                .key(format!("note-side-{}", note.id))
                .role("tab")
                .label(display_title.to_string())
                .help("Right-click for options · Middle-click to delete")
                .checked(active)
                .focusable(true)
                .cursor(Cursor::Pointer)
                .w_full()
                .px(8.0)
                .py(7.0)
                .gap(2.0)
                .radius(k.radius.sm)
                .fill(if active { k.c.layer_02 } else { Color::TRANSPARENT })
                .hover(k.c.hover)
                .press(k.c.pressed)
                .on_press(move |s: &mut AppState| s.select_note(&id_press))
                .on_secondary_press(move |s: &mut AppState, pt, _| {
                    s.open_overlay = None;
                    s.pin_ctx_menu = None;
                    s.note_ctx_menu = Some((id_ctx.clone(), pt));
                })
                .on_middle_press(move |s: &mut AppState| {
                    s.request_delete_note(&id_mid);
                })
                .child(
                    el().w_full().min_w(0.0).clip_x().child(
                        text(display_title.to_string())
                            .font(p.label())
                            .color(if active { k.c.text_base } else { k.c.text_muted })
                            .a11y_hidden(),
                    ),
                )
                .child(
                    el().w_full().min_w(0.0).clip_x().child(
                        text(snippet.to_string())
                            .font(p.micro())
                            .color(k.c.text_faint)
                            .a11y_hidden(),
                    ),
                ),
        );
    }

    col()
        .key("notes-sidebar")
        .w(NOTES_SIDEBAR_W)
        .h_full()
        .px(8.0)
        .py(10.0)
        .gap(8.0)
        .fill(k.c.bg_base)
        .border_sides([0.0, p.hair, 0.0, 0.0], k.c.border_muted)
        .child(
            row()
                .w_full()
                .px(4.0)
                .center_y()
                .justify_between()
                .child(text("Notes").font(p.micro()).color(k.c.text_muted))
                .child(
                    text(s.notes.notes.len().to_string())
                        .font(p.micro())
                        .color(k.c.text_faint),
                ),
        )
        .child(list)
}

fn note_context_menu(s: &AppState, p: Paint, overlays: &mut Vec<El>) {
    let Some((target_id, pt)) = s.note_ctx_menu.clone() else {
        return;
    };
    let dup_id = target_id.clone();
    let del_id = target_id;
    let menu = rune_kit::context_menu("note-ctx-menu", el().key("note-ctx-anchor"), Some(pt))
        .label("Note options")
        .on_close(|s: &mut AppState| s.note_ctx_menu = None)
        .item(
            MenuItem::new("New note")
                .key("note-ctx-new")
                .icon(&ic::PLUS)
                .on_select(|s: &mut AppState| {
                    s.note_ctx_menu = None;
                    s.create_new_note();
                }),
        )
        .item(
            MenuItem::new("Duplicate")
                .key("note-ctx-dup")
                .icon(&ic::COPY)
                .on_select(move |s: &mut AppState| {
                    s.duplicate_note(&dup_id);
                }),
        )
        .separator()
        .item(
            MenuItem::new("Delete note…")
                .key("note-ctx-del")
                .icon(&ic::TRASH_2)
                .on_select(move |s: &mut AppState| {
                    s.request_delete_note(&del_id);
                }),
        );
    let _ = menu.build(p.k, overlays);
}

fn delete_confirm_dialog(s: &AppState, p: Paint, overlays: &mut Vec<El>) {
    let Some((_, title)) = &s.note_delete_confirm else {
        return;
    };
    let k = p.k;
    let footer = row()
        .w_full()
        .justify_end()
        .gap(8.0)
        .child(
            Button::new("Cancel")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .help("Cancel: keep this note and close the dialog")
                .on_press(|s: &mut AppState| s.note_delete_confirm = None)
                .build(k)
                .key("note-del-cancel"),
        )
        .child(
            Button::new("Delete")
                .variant(ButtonVariant::Danger)
                .icon(&ic::TRASH_2)
                .control_size(ControlSize::Small)
                .help("Delete: permanently remove this note")
                .on_press(|s: &mut AppState| s.confirm_delete_note())
                .build(k)
                .key("note-del-confirm"),
        );

    Dialog::alert("note-delete-dialog", "Delete note?")
        .open(true)
        .width(340.0)
        .fit()
        .description(format!("Permanently delete \"{title}\"? This cannot be undone."))
        .footer(footer)
        .on_close(|s: &mut AppState| s.note_delete_confirm = None)
        .build(k, overlays);
}
