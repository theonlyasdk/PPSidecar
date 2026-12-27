use crate::state::AppState;
use crate::ui::components::{
    Paint, icon_glyph, modal_backdrop, setting_row, settings_section, switch_row,
};
use crate::ui::icons as ic;
use rune::{Color, Cursor, El, ScrollSpec, SurfaceFit, col, el, row, text};
use rune_kit::{
    Badge, BadgeVariant, Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant,
    Switch, TextInput,
};

fn app_icon_tile(s: &AppState, p: Paint, exe: &str, size: f32, is_running: bool) -> El {
    let k = p.k;
    let key = exe
        .trim()
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(exe)
        .to_lowercase();
    let img_opt = s.app_icons.get(&key).and_then(|o| o.as_ref());
    let base = if let Some(img) = img_opt {
        el().w(size)
            .h(size)
            .radius(k.radius.sm)
            .clip_rounded(k.radius.sm)
            .fill(k.c.layer_02)
            .padding(3.0)
            .center()
            .child(
                el().w_full()
                    .h_full()
                    .pixels_fit(img.pixels(), SurfaceFit::Fit)
                    .a11y_hidden(),
            )
            .a11y_hidden()
    } else {
        el().w(size)
            .h(size)
            .radius(k.radius.sm)
            .fill(k.c.layer_02)
            .border(p.hair, k.c.border_muted)
            .center()
            .child(icon_glyph(&ic::APP_WINDOW, (size * 0.54).round(), k.c.icon_muted))
            .a11y_hidden()
    };

    if is_running {
        el().w(size)
            .h(size)
            .child(base)
            .child(
                el().pin(None, None, Some(-1.5), Some(-1.5))
                    .w(8.0)
                    .h(8.0)
                    .radius(4.0)
                    .fill(k.c.success.icon)
                    .border(1.5, k.c.layer_01)
                    .a11y_hidden(),
            )
    } else {
        base
    }
}

pub fn pane(s: &AppState, p: Paint, overlays: &mut Vec<El>) -> El {
    let k = p.k;

    if s.apps_picker_open {
        overlays.push(running_apps_picker_overlay(s, p));
    }

    let running_set: std::collections::HashSet<String> = s
        .running_apps
        .iter()
        .map(|r| r.exe.to_lowercase())
        .collect();

    let behavior_sec = settings_section(
        p,
        "apps-behavior-sec",
        "Auto-dock behavior",
        [
            switch_row(
                p,
                "apps-autodock-row",
                Some(&ic::PANEL_RIGHT),
                "Auto-dock when target app opens",
                s.config.auto_dock_target_apps,
                |s| s.set_auto_dock_target_apps(!s.config.auto_dock_target_apps),
            ),
            switch_row(
                p,
                "apps-autohide-row",
                Some(&ic::EYE),
                "Follow target app focus",
                s.config.auto_hide_premiere,
                |s| s.set_auto_hide_premiere(!s.config.auto_hide_premiere),
            ),
        ],
    );

    let add_sec = settings_section(
        p,
        "apps-add-sec",
        "Add application",
        [
            row()
                .w_full()
                .min_h(44.0)
                .px(12.0)
                .py(8.0)
                .gap(8.0)
                .center_y()
                .child(
                    el().grow(1.0).min_w(0.0).child(
                        Button::new("Pick open app")
                            .variant(ButtonVariant::Contrast)
                            .icon(&ic::APP_WINDOW)
                            .control_size(ControlSize::Small)
                            .help("Pick open app: choose a currently running application to add to Target Apps")
                            .on_press(|s: &mut AppState| s.open_apps_picker())
                            .build(k)
                            .w_full()
                            .key("apps-pick-btn"),
                    ),
                )
                .child(
                    el().grow(1.0).min_w(0.0).child(
                        Button::new("Browse .exe")
                            .variant(ButtonVariant::Neutral)
                            .icon(&ic::FOLDER)
                            .control_size(ControlSize::Small)
                            .help("Browse .exe: select an application executable file from disk")
                            .on_press(|s: &mut AppState| s.pick_target_app_exe())
                            .build(k)
                            .w_full()
                            .key("apps-browse-btn"),
                    ),
                )
                .child(
                    IconButton::new(&ic::REFRESH_CW)
                        .label("Refresh running apps")
                        .help("Refresh: rescan currently open desktop applications and icons")
                        .variant(IconButtonVariant::Ghost)
                        .control_size(ControlSize::Small)
                        .on_press(|s: &mut AppState| {
                            s.refresh_running_apps();
                            s.refresh_target_app_icons();
                        })
                        .build(k)
                        .key("apps-refresh-btn"),
                ),
            row()
                .w_full()
                .px(12.0)
                .py(8.0)
                .gap(6.0)
                .center_y()
                .child(
                    el().grow(1.0).min_w(0.0).child(
                        TextInput::new(&s.apps_add_name)
                            .width(None)
                            .placeholder("Display name (e.g. Blender)")
                            .on_edit(|s: &mut AppState| &mut s.apps_add_name)
                            .on_submit(|s: &mut AppState, _| s.add_target_app_from_inputs())
                            .build(k)
                            .key("apps-name-input"),
                    ),
                )
                .child(
                    el().grow(1.0).min_w(0.0).child(
                        TextInput::new(&s.apps_add_exe)
                            .width(None)
                            .placeholder("Executable (e.g. blender.exe)")
                            .on_edit(|s: &mut AppState| &mut s.apps_add_exe)
                            .on_submit(|s: &mut AppState, _| s.add_target_app_from_inputs())
                            .build(k)
                            .key("apps-exe-input"),
                    ),
                )
                .child(
                    IconButton::new(&ic::PLUS)
                        .label("Add application")
                        .help("Add application: add the entered name and executable to Target Apps")
                        .variant(IconButtonVariant::Ghost)
                        .control_size(ControlSize::Small)
                        .on_press(|s: &mut AppState| s.add_target_app_from_inputs())
                        .build(k)
                        .key("apps-add-btn"),
                ),
        ],
    );

    let mut list_rows: Vec<El> = Vec::new();
    if s.config.target_apps.is_empty() {
        list_rows.push(
            row()
                .w_full()
                .px(12.0)
                .py(12.0)
                .center_y()
                .child(
                    text("No target apps configured. Add an app above to auto-dock when it opens.")
                        .font(p.caption())
                        .color(k.c.text_muted)
                        .wrap(),
                ),
        );
    } else {
        for app in &s.config.target_apps {
            let app_id_sw = app.id.clone();
            let app_id_rm = app.id.clone();
            let is_running = running_set.contains(&app.exe.to_lowercase());
            let name = app.name.clone();
            let exe = app.exe.clone();

            let sw = Switch::new(app.enabled)
                .web()
                .key(format!("app-sw-{}", app.id))
                .label(format!("Enable {name}"))
                .hide_label()
                .on_toggle(move |s: &mut AppState| s.toggle_target_app(&app_id_sw))
                .build(k);

            let rm_btn = IconButton::new(&ic::TRASH_2)
                .label(format!("Remove {name}"))
                .help(format!("Remove {name}: delete this application from Target Apps"))
                .variant(IconButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut AppState| s.remove_target_app(&app_id_rm))
                .build(k)
                .key(format!("app-rm-{}", app.id));

            let icon_tile = app_icon_tile(s, p, &exe, 30.0, is_running);

            let label_block = col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(
                    row()
                        .gap(6.0)
                        .center_y()
                        .child(
                            text(name)
                                .font(p.label())
                                .color(k.c.text_base)
                                .max_lines(1),
                        )
                        .children(is_running.then(|| {
                            Badge::new("Running")
                                .variant(BadgeVariant::Subtle)
                                .build(k)
                        })),
                )
                .child(
                    text(exe)
                        .font(p.micro())
                        .color(k.c.text_muted)
                        .max_lines(1),
                );

            list_rows.push(
                row()
                    .key(format!("app-row-{}", app.id))
                    .w_full()
                    .min_h(48.0)
                    .px(12.0)
                    .py(7.0)
                    .gap(10.0)
                    .center_y()
                    .justify_between()
                    .child(
                        row()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(10.0)
                            .center_y()
                            .child(icon_tile)
                            .child(label_block),
                    )
                    .child(row().gap(6.0).center_y().child(sw).child(rm_btn)),
            );
        }
    }

    let restore_row = setting_row(
        p,
        "apps-restore-row",
        Some(&ic::ROTATE_CW),
        "Default apps",
        IconButton::new(&ic::ROTATE_CW)
            .label("Restore default apps")
            .help("Restore defaults: reset Target Apps to Premiere Pro, After Effects, and DaVinci Resolve")
            .variant(IconButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .on_press(|s: &mut AppState| {
                s.restore_default_target_apps();
                s.refresh_target_app_icons();
            })
            .build(k)
            .key("apps-restore-btn"),
    );
    list_rows.push(restore_row);

    col()
        .key("settings-apps-pane")
        .w_full()
        .gap(12.0)
        .child(
            text("PPSidecar automatically enters docked sidebar mode whenever an enabled application in this list is open.")
                .font(p.caption())
                .color(k.c.text_muted)
                .wrap(),
        )
        .child(behavior_sec)
        .child(add_sec)
        .child(settings_section(
            p,
            "apps-list-sec",
            "Configured applications",
            list_rows,
        ))
}

fn running_apps_picker_overlay(s: &AppState, p: Paint) -> El {
    let k = p.k;
    let q = s.apps_picker_search.text.trim().to_lowercase();
    let existing: std::collections::HashSet<String> = s
        .config
        .target_apps
        .iter()
        .map(|a| a.exe.to_lowercase())
        .collect();

    let filtered: Vec<_> = s
        .running_apps
        .iter()
        .filter(|app| {
            q.is_empty()
                || app.name.to_lowercase().contains(&q)
                || app.exe.to_lowercase().contains(&q)
                || app.title.to_lowercase().contains(&q)
        })
        .collect();

    let mut list = col()
        .key("apps-picker-list")
        .w_full()
        .h(300.0)
        .gap(2.0)
        .scroll(ScrollSpec::default())
        .scroll_edge_fade(14.0);

    if filtered.is_empty() {
        list = list.child(
            row()
                .w_full()
                .h(48.0)
                .center()
                .child(
                    text("No matching running applications found.")
                        .font(p.caption())
                        .color(k.c.text_muted),
                ),
        );
    } else {
        for app in filtered {
            let added = existing.contains(&app.exe.to_lowercase());
            let name_add = app.name.clone();
            let exe_add = app.exe.clone();
            let icon_tile = app_icon_tile(s, p, &app.exe, 24.0, false);
            list = list.child(
                row()
                    .key(format!("apps-pick-{}", app.exe.to_lowercase()))
                    .role("button")
                    .label(format!("Add {}", app.name))
                    .help(if added {
                        format!("{}: already in Target Apps", app.exe)
                    } else {
                        format!("Add {}: dock automatically when {} is open", app.name, app.exe)
                    })
                    .focusable(true)
                    .cursor(if added { Cursor::Default } else { Cursor::Pointer })
                    .w_full()
                    .min_h(42.0)
                    .px(10.0)
                    .py(6.0)
                    .gap(10.0)
                    .center_y()
                    .justify_between()
                    .radius(k.radius.sm)
                    .hover(if added { Color::TRANSPARENT } else { k.c.hover })
                    .press(if added { Color::TRANSPARENT } else { k.c.pressed })
                    .on_press(move |s: &mut AppState| {
                        if !added {
                            let _ = s.add_target_app(&name_add, &exe_add);
                            s.close_apps_picker();
                        }
                    })
                    .child(icon_tile)
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(1.0)
                            .child(
                                text(app.name.clone())
                                    .font(p.label())
                                    .color(if added { k.c.text_muted } else { k.c.text_base })
                                    .max_lines(1),
                            )
                            .child(
                                text(format!("{} - {}", app.exe, app.title))
                                    .font(p.micro())
                                    .color(k.c.text_muted)
                                    .max_lines(1),
                            ),
                    )
                    .child(icon_glyph(
                        if added { &ic::CHECK } else { &ic::PLUS },
                        14.0,
                        if added { k.c.success.icon } else { k.c.icon_muted },
                    )),
            );
        }
    }

    let search = TextInput::new(&s.apps_picker_search)
        .width(None)
        .placeholder("Search open applications...")
        .leading_icon(&ic::SEARCH)
        .leading_icon_size(13.0)
        .on_edit(|s: &mut AppState| &mut s.apps_picker_search)
        .build(k)
        .key("apps-picker-search");

    let card = col()
        .key("apps-picker-card")
        .w_full()
        .max_w(420.0)
        .padding(14.0)
        .gap(10.0)
        .radius(k.radius.lg)
        .fill(k.c.bg_deep)
        .border(p.hair, k.c.border_base)
        .hit()
        .on_press(|_: &mut AppState| {})
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(text("Pick open application").font(p.label()).color(k.c.text_base))
                .child(
                    row()
                        .gap(4.0)
                        .center_y()
                        .child(
                            IconButton::new(&ic::REFRESH_CW)
                                .label("Refresh list")
                                .help("Refresh: rescan open desktop applications")
                                .variant(IconButtonVariant::Ghost)
                                .control_size(ControlSize::Small)
                                .on_press(|s: &mut AppState| s.refresh_running_apps())
                                .build(k)
                                .key("apps-picker-refresh"),
                        )
                        .child(
                            IconButton::new(&ic::X)
                                .label("Close picker")
                                .help("Close: dismiss the running apps picker")
                                .variant(IconButtonVariant::Ghost)
                                .control_size(ControlSize::Small)
                                .on_press(|s: &mut AppState| s.close_apps_picker())
                                .build(k)
                                .key("apps-picker-close"),
                        ),
                ),
        )
        .child(search)
        .child(list);

    modal_backdrop("apps-picker", card, |s| s.close_apps_picker())
}
