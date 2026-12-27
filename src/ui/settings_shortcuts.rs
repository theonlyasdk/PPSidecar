use crate::config::{self, ShortcutAction, ShortcutGroup};
use crate::state::AppState;
use crate::ui::components::{Paint, icon_glyph, settings_section};
use crate::ui::icons as ic;
use rune::{El, Icon, col, row, text};
use rune_kit::{
    Badge, BadgeVariant, Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant,
};
use std::collections::HashMap;

fn action_icon(action: ShortcutAction) -> &'static Icon {
    match action {
        ShortcutAction::ToggleWindow => &ic::EYE,
        ShortcutAction::ToggleDock => &ic::PANEL_RIGHT,
        ShortcutAction::ToggleCollapse => &ic::PANEL_RIGHT_CLOSE,
        ShortcutAction::CycleDockEdge => &ic::ROTATE_CW,
        ShortcutAction::CommandPalette => &ic::COMMAND,
        ShortcutAction::ToggleSidebar => &ic::PANEL_LEFT,
        ShortcutAction::TogglePin => &ic::PIN,
        ShortcutAction::OpenSettings => &ic::SETTINGS,
        ShortcutAction::NewNote => &ic::NOTEBOOK_PEN,
        ShortcutAction::OpenDownloads => &ic::FOLDER,
        ShortcutAction::GoHome => &ic::HOME,
        ShortcutAction::GoMedia => &ic::LAYOUT_GRID,
        ShortcutAction::GoNotes => &ic::NOTEBOOK_PEN,
        ShortcutAction::GoBrowser => &ic::GLOBE,
        ShortcutAction::GoFonts => &ic::TYPE,
        ShortcutAction::GoRemoveBg => &ic::SCISSORS,
        ShortcutAction::GoConvert => &ic::ARROW_LEFT_RIGHT,
        ShortcutAction::GoSfx => &ic::VOLUME_2,
        ShortcutAction::GoMusic => &ic::MUSIC,
        ShortcutAction::GoVideo => &ic::VIDEO,
    }
}

pub fn pane(s: &AppState, p: Paint, _overlays: &mut Vec<El>) -> El {
    let k = p.k;

    // Count duplicate bindings so we can highlight conflicts immediately.
    let mut chord_counts: HashMap<String, usize> = HashMap::new();
    for action in ShortcutAction::ALL {
        let chord = s.config.shortcut_for(action);
        if !chord.is_empty() {
            *chord_counts.entry(chord).or_insert(0) += 1;
        }
    }

    let make_group = |group: ShortcutGroup| -> El {
        let rows: Vec<El> = ShortcutAction::ALL
            .into_iter()
            .filter(|a| a.group() == group)
            .map(|action| {
                let chord = s.config.shortcut_for(action);
                let is_recording = s.shortcut_recording_action == Some(action);
                let is_conflict = !chord.is_empty()
                    && chord_counts.get(&chord).copied().unwrap_or(0) > 1;
                let key_label = config::hotkey_label(&chord);

                let record_ctrl = if is_recording {
                    Button::new("Press keys...")
                        .variant(ButtonVariant::Contrast)
                        .control_size(ControlSize::Small)
                        .help("Recording: press a key combination, or press Escape to cancel")
                        .on_press(|s: &mut AppState| {
                            s.shortcut_recording_action = None;
                            s.shortcut_recording = false;
                        })
                        .build(k)
                        .key(format!("sc-rec-{}", action.id()))
                } else {
                    Button::new(key_label.clone())
                        .variant(if chord.is_empty() {
                            ButtonVariant::GhostMuted
                        } else {
                            ButtonVariant::Neutral
                        })
                        .control_size(ControlSize::Small)
                        .help(format!(
                            "Bind {}: click then press a key combination (currently {key_label})",
                            action.label()
                        ))
                        .on_press(move |s: &mut AppState| {
                            s.shortcut_recording_action = Some(action);
                            s.shortcut_recording = false;
                        })
                        .build(k)
                        .key(format!("sc-bind-{}", action.id()))
                };

                let clear_btn = (!chord.is_empty() && !is_recording).then(|| {
                    IconButton::new(&ic::X)
                        .label(format!("Clear {} shortcut", action.label()))
                        .help(format!("Clear: remove the shortcut binding for {}", action.label()))
                        .variant(IconButtonVariant::Ghost)
                        .control_size(ControlSize::Small)
                        .on_press(move |s: &mut AppState| s.clear_shortcut(action))
                        .build(k)
                        .key(format!("sc-clear-{}", action.id()))
                });

                let conflict_badge = is_conflict.then(|| {
                    rune::el()
                        .help("Conflict: this shortcut is assigned to more than one action")
                        .child(
                            Badge::new("Conflict")
                                .variant(BadgeVariant::Subtle)
                                .build(k),
                        )
                });

                row()
                    .key(format!("sc-row-{}", action.id()))
                    .w_full()
                    .min_h(40.0)
                    .px(12.0)
                    .py(6.0)
                    .gap(8.0)
                    .center_y()
                    .justify_between()
                    .child(
                        row()
                            .gap(10.0)
                            .center_y()
                            .grow(1.0)
                            .min_w(0.0)
                            .child(icon_glyph(action_icon(action), 14.0, k.c.icon_muted))
                            .child(
                                text(action.label())
                                    .font(p.label())
                                    .color(k.c.text_base)
                                    .max_lines(1),
                            ),
                    )
                    .child(
                        row()
                            .gap(4.0)
                            .center_y()
                            .children(conflict_badge)
                            .child(record_ctrl)
                            .children(clear_btn),
                    )
            })
            .collect();

        settings_section(p, &format!("sc-sec-{group:?}"), group.label(), rows)
    };

    col()
        .key("settings-shortcuts-pane")
        .w_full()
        .gap(12.0)
        .child(
            text("Click any shortcut to record a new key combination. Global shortcuts apply immediately and work even when PPSidecar is unfocused or no editor is open.")
                .font(p.caption())
                .color(k.c.text_muted)
                .wrap(),
        )
        .child(make_group(ShortcutGroup::Global))
        .child(make_group(ShortcutGroup::Window))
        .child(make_group(ShortcutGroup::Views))
        .child(
            row()
                .w_full()
                .justify_end()
                .child(
                    Button::new("Reset defaults")
                        .variant(ButtonVariant::GhostMuted)
                        .icon(&ic::ROTATE_CW)
                        .control_size(ControlSize::Small)
                        .help("Reset defaults: restore all shortcut bindings to their default keys")
                        .on_press(|s: &mut AppState| s.reset_all_shortcuts())
                        .build(k)
                        .key("sc-reset-btn"),
                ),
        )
}
