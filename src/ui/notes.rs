use crate::state::AppState;
use crate::ui::components::Paint;
use crate::ui::icons as ic;
use rune::{Color, Cursor, El, ScrollSpec, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, TextArea, TextInput};

pub fn view(s: &AppState, p: Paint) -> El {
    let k = p.k;

    let mut tabs = row()
        .key("notes-tabs")
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .center_y()
        .scroll(ScrollSpec::default());

    for note in &s.notes.notes {
        let active = note.id == s.notes.active_id;
        let id_owned = note.id.clone();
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
                .on_press(move |s: &mut AppState| s.select_note(&id_owned))
                .child(
                    el().min_w(0.0)
                        .clip_x()
                        .child(
                            text(display_title.to_string())
                                .font(p.caption())
                                .color(if active { k.c.text_base } else { k.c.text_muted })
                                .a11y_hidden(),
                        ),
                ),
        );
    }

    let top_bar = row()
        .key("notes-topbar")
        .w_full()
        .gap(6.0)
        .center_y()
        .justify_between()
        .child(tabs)
        .child(
            row()
                .gap(4.0)
                .center_y()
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
                ),
        );

    let title_input = TextInput::new(&s.note_title_edit)
        .width(None)
        .placeholder("Note title…")
        .text_style(p.heading())
        .on_edit(|s: &mut AppState| &mut s.note_title_edit)
        .on_change(|s: &mut AppState, _| s.autosave_active_note())
        .on_blur(|s: &mut AppState, _| s.autosave_active_note())
        .build(k)
        .key("note-title-input");

    let body_editor = TextArea::new(&s.note_body_edit)
        .width(None)
        .auto_grow(14, 48)
        .placeholder("Jot down timestamps, edit checklists, links, or ideas…")
        .on_edit(|s: &mut AppState| &mut s.note_body_edit)
        .on_change(|s: &mut AppState, _| s.autosave_active_note())
        .build(k)
        .key("note-body-editor");

    let body_text = &s.note_body_edit.text;
    let words = body_text.split_whitespace().count();
    let chars = body_text.chars().count();

    let footer = row()
        .key("notes-footer")
        .w_full()
        .center_y()
        .justify_between()
        .child(
            text(format!("{words} words · {chars} chars · Autosaved"))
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

    col()
        .key("notes-view")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(k.c.surface_base)
        .padding(12.0)
        .gap(10.0)
        .child(top_bar)
        .child(title_input)
        .child(
            el().w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(body_editor),
        )
        .child(footer)
}
