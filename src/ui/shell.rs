use crate::cache;
use crate::config::{DockMode, PinnedTab, ShortcutAction, SidebarPosition, TabBarPosition};
use crate::state::{AppState, Route, SettingsTab};
use crate::ui::components::{Paint, icon_glyph};
use crate::ui::icons as ic;
use rune::{ChromeInsets, Color, Cursor, El, Icon, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Menu, MenuItem};
use std::sync::atomic::Ordering;

pub const TITLEBAR_H: f32 = 38.0;
pub const NAVBAR_H: f32 = 34.0;
pub const LEFT_RAIL_W: f32 = 128.0;

fn tab_icon(tab: PinnedTab) -> &'static Icon {
    match tab {
        PinnedTab::Home => &ic::HOME,
        PinnedTab::Media => &ic::LAYOUT_GRID,
        PinnedTab::Notes => &ic::NOTEBOOK_PEN,
        PinnedTab::Browser => &ic::GLOBE,
        PinnedTab::Fonts => &ic::TYPE,
        PinnedTab::RemoveBg => &ic::SCISSORS,
        PinnedTab::VideoConvert => &ic::ARROW_LEFT_RIGHT,
        PinnedTab::Sfx => &ic::VOLUME_2,
        PinnedTab::Music => &ic::MUSIC,
        PinnedTab::Video => &ic::VIDEO,
        PinnedTab::Settings => &ic::SETTINGS,
    }
}

fn tab_route(tab: PinnedTab) -> Route {
    match tab {
        PinnedTab::Home => Route::Home,
        PinnedTab::Media => Route::Media,
        PinnedTab::Notes => Route::Notes,
        PinnedTab::Browser => Route::Browser,
        PinnedTab::Fonts => Route::Fonts,
        PinnedTab::RemoveBg => Route::RemoveBg,
        PinnedTab::VideoConvert => Route::VideoConvert,
        PinnedTab::Sfx => Route::Sfx,
        PinnedTab::Music => Route::Music,
        PinnedTab::Video => Route::Video,
        PinnedTab::Settings => Route::Settings(SettingsTab::General),
    }
}

fn tab_tooltip(tab: PinnedTab) -> &'static str {
    match tab {
        PinnedTab::Home => "Open Home (right-click to customize)",
        PinnedTab::Media => "Search images and GIFs (right-click to customize)",
        PinnedTab::Notes => "Open Notepad (right-click to customize)",
        PinnedTab::Browser => "Open web browser (right-click to customize)",
        PinnedTab::Fonts => "Google Fonts Downloader (right-click to customize)",
        PinnedTab::RemoveBg => "Remove BG (right-click to customize)",
        PinnedTab::VideoConvert => "Video Converter (right-click to customize)",
        PinnedTab::Sfx => "Myinstants SFX Grabber (right-click to customize)",
        PinnedTab::Music => "Music Grabber (right-click to customize)",
        PinnedTab::Video => "Video Grabber (right-click to customize)",
        PinnedTab::Settings => "Open preferences (right-click to customize)",
    }
}

fn crumb_link(
    p: Paint,
    key: &'static str,
    label: &'static str,
    tooltip: &'static str,
    active: bool,
    action: fn(&mut AppState, &mut Tx),
) -> El {
    let k = p.k;
    if active {
        return row()
            .key(key)
            .h(22.0)
            .px(3.0)
            .center_y()
            .child(text(label).font(p.ui()).color(k.c.text_base));
    }
    row()
        .key(key)
        .role("button")
        .label(label)
        .help(tooltip)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .h(22.0)
        .px(3.0)
        .center_y()
        .radius(k.radius.sm)
        .hover(k.c.hover)
        .press(k.c.pressed)
        .on_press(action)
        .child(text(label).font(p.ui()).color(k.c.text_muted).a11y_hidden())
}

fn crumb_sep(p: Paint) -> El {
    text("/").font(p.ui()).color(p.k.c.text_faint).a11y_hidden()
}

pub fn titlebar(s: &AppState, p: Paint, insets: ChromeInsets, overlays: &mut Vec<El>) -> El {
    let k = p.k;

    let app_menu = s.config.show_menu_button.then(|| {
        let menu_trigger = IconButton::new(&ic::MENU)
            .label("Menu")
            .help("Open application menu")
            .variant(IconButtonVariant::Ghost)
            .control_size(ControlSize::Regular)
            .expanded(s.is_overlay_open("app-menu"))
            .on_press(|s: &mut AppState| s.toggle_overlay("app-menu"))
            .build(k)
            .key("title-menu-btn");

        Menu::new("app-menu")
            .trigger(menu_trigger)
            .open(s.is_overlay_open("app-menu"))
            .on_close(|s: &mut AppState| s.open_overlay = None)
            .item(
                MenuItem::new("Home")
                    .key("menu-home")
                    .icon(&ic::HOME)
                    .on_select_tx(|s: &mut AppState, tx: &mut Tx| s.navigate(Route::Home, tx)),
            )
            .item(
                MenuItem::new("Media")
                    .key("menu-media")
                    .icon(&ic::LAYOUT_GRID)
                    .on_select_tx(|s: &mut AppState, tx: &mut Tx| s.navigate(Route::Media, tx)),
            )
            .item(
                MenuItem::new("Notes")
                    .key("menu-notes")
                    .icon(&ic::NOTEBOOK_PEN)
                    .on_select_tx(|s: &mut AppState, tx: &mut Tx| s.navigate(Route::Notes, tx)),
            )
            .item(
                MenuItem::new("Browser")
                    .key("menu-browser")
                    .icon(&ic::GLOBE)
                    .on_select_tx(|s: &mut AppState, tx: &mut Tx| s.navigate(Route::Browser, tx)),
            )
            .separator()
            .item(
                MenuItem::new("Settings")
                    .key("menu-settings")
                    .icon(&ic::SETTINGS)
                    .on_select_tx(|s: &mut AppState, tx: &mut Tx| {
                        s.navigate(Route::Settings(SettingsTab::General), tx);
                    }),
            )
            .item(
                MenuItem::new("Open Downloads")
                    .key("menu-downloads")
                    .icon(&ic::FOLDER)
                    .on_select(|s: &mut AppState| {
                        s.open_overlay = None;
                        let dir = cache::resolve_downloads_dir(s.config.override_root_opt());
                        if let Err(e) = cache::open_folder_sync(&dir) {
                            s.show_toast(e, true);
                        }
                    }),
            )
            .separator()
            .item(
                MenuItem::new("Quit PPSidecar")
                    .key("menu-quit")
                    .icon(&ic::X)
                    .on_select_tx(|s: &mut AppState, tx: &mut Tx| {
                        s.shared.exiting.store(true, Ordering::Relaxed);
                        tx.quit();
                    }),
            )
            .build(k, overlays)
    });

    let sidebar_btn = IconButton::new(&ic::PANEL_LEFT)
        .label("Toggle sidebar")
        .help(if s.sidebar_open {
            "Toggle sidebar: hide side rail and show tab bar"
        } else {
            "Toggle sidebar: show side rail and hide tab bar"
        })
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::Regular)
        .pressed(s.sidebar_open)
        .on_press(|s: &mut AppState| {
            s.sidebar_open = !s.sidebar_open;
        })
        .build(k)
        .key("title-sidebar-btn");

    let is_docked = s.config.dock_mode != DockMode::Off || s.config.dock_pinned;
    let dock_edge = s.config.preferred_dock_mode();
    let dock_ic = match dock_edge {
        DockMode::Top => &ic::PANEL_TOP,
        DockMode::Bottom => &ic::PANEL_BOTTOM,
        DockMode::Left => &ic::PANEL_LEFT_CLOSE,
        _ => &ic::PANEL_RIGHT_CLOSE,
    };
    let dock_sc = s.config.shortcut_for(ShortcutAction::ToggleDock);
    let dock_sc_hint = if dock_sc.is_empty() {
        String::new()
    } else {
        format!(" ({})", crate::config::hotkey_label(&dock_sc))
    };
    let dock_target = if s.premiere_open {
        s.host_label.as_str()
    } else {
        "screen edge"
    };
    let dock_tip = if is_docked {
        format!(
            "Undock: exit docked mode and return to a normal window{dock_sc_hint}"
        )
    } else {
        format!(
            "Dock: stay docked to the {dock_target} ({}){dock_sc_hint}",
            dock_edge.label()
        )
    };
    let dock_btn = IconButton::new(dock_ic)
        .label(if is_docked { "Undock window" } else { "Dock window" })
        .help(dock_tip)
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::Regular)
        .pressed(is_docked)
        .on_press(|s: &mut AppState| s.toggle_dock())
        .build(k)
        .key("win-dock");

    // Interactive OpenCode breadcrumbs with the user's adapted logo mark.
    let mut breadcrumb = row()
        .key("breadcrumbs")
        .grow(1.0)
        .min_w(0.0)
        .clip_x()
        .center_y()
        .gap(2.0)
        .pl(2.0);

    match s.route {
        Route::Home => {
            breadcrumb = breadcrumb
                .child(
                    row()
                        .key("crumb-root")
                        .role("button")
                        .label("PPSidecar")
                        .help("Go to Home")
                        .focusable(true)
                        .cursor(Cursor::Pointer)
                        .h(22.0)
                        .px(4.0)
                        .gap(5.0)
                        .center_y()
                        .radius(k.radius.sm)
                        .hover(k.c.hover)
                        .press(k.c.pressed)
                        .on_press(|s: &mut AppState, tx: &mut Tx| s.navigate(Route::Home, tx))
                        .child(icon_glyph(&ic::PPSIDECAR_LOGO, 14.0, k.c.text_base))
                        .child(text("PPSidecar").font(p.ui()).color(k.c.text_muted).a11y_hidden()),
                )
                .child(crumb_sep(p))
                .child(crumb_link(
                    p,
                    "crumb-home",
                    "Home",
                    "Home",
                    true,
                    |s, tx| s.navigate(Route::Home, tx),
                ));
        }
        Route::Media => {
            breadcrumb = breadcrumb
                .child(
                    row()
                        .key("crumb-root")
                        .role("button")
                        .label("PPSidecar")
                        .help("Go to Home")
                        .focusable(true)
                        .cursor(Cursor::Pointer)
                        .h(22.0)
                        .px(4.0)
                        .gap(5.0)
                        .center_y()
                        .radius(k.radius.sm)
                        .hover(k.c.hover)
                        .press(k.c.pressed)
                        .on_press(|s: &mut AppState, tx: &mut Tx| s.navigate(Route::Home, tx))
                        .child(icon_glyph(&ic::PPSIDECAR_LOGO, 14.0, k.c.text_base))
                        .child(text("PPSidecar").font(p.ui()).color(k.c.text_muted).a11y_hidden()),
                )
                .child(crumb_sep(p))
                .child(crumb_link(
                    p,
                    "crumb-media",
                    "Media",
                    "Media",
                    true,
                    |s, tx| s.navigate(Route::Media, tx),
                ));
        }
        Route::Notes => {
            breadcrumb = breadcrumb
                .child(
                    row()
                        .key("crumb-root")
                        .role("button")
                        .label("PPSidecar")
                        .help("Go to Home")
                        .focusable(true)
                        .cursor(Cursor::Pointer)
                        .h(22.0)
                        .px(4.0)
                        .gap(5.0)
                        .center_y()
                        .radius(k.radius.sm)
                        .hover(k.c.hover)
                        .press(k.c.pressed)
                        .on_press(|s: &mut AppState, tx: &mut Tx| s.navigate(Route::Home, tx))
                        .child(icon_glyph(&ic::PPSIDECAR_LOGO, 14.0, k.c.text_base))
                        .child(text("PPSidecar").font(p.ui()).color(k.c.text_muted).a11y_hidden()),
                )
                .child(crumb_sep(p))
                .child(crumb_link(
                    p,
                    "crumb-notes",
                    "Notes",
                    "Notes",
                    true,
                    |s, tx| s.navigate(Route::Notes, tx),
                ));
        }
        Route::Browser => {
            breadcrumb = breadcrumb
                .child(
                    row()
                        .key("crumb-root")
                        .role("button")
                        .label("PPSidecar")
                        .help("Go to Home")
                        .focusable(true)
                        .cursor(Cursor::Pointer)
                        .h(22.0)
                        .px(4.0)
                        .gap(5.0)
                        .center_y()
                        .radius(k.radius.sm)
                        .hover(k.c.hover)
                        .press(k.c.pressed)
                        .on_press(|s: &mut AppState, tx: &mut Tx| s.navigate(Route::Home, tx))
                        .child(icon_glyph(&ic::PPSIDECAR_LOGO, 14.0, k.c.text_base))
                        .child(text("PPSidecar").font(p.ui()).color(k.c.text_muted).a11y_hidden()),
                )
                .child(crumb_sep(p))
                .child(crumb_link(
                    p,
                    "crumb-browser",
                    "Browser",
                    "Browser",
                    true,
                    |s, tx| s.navigate(Route::Browser, tx),
                ));
        }
        Route::Fonts | Route::RemoveBg | Route::VideoConvert | Route::Sfx | Route::Music | Route::Video => {
            let (ckey, clabel) = match s.route {
                Route::Fonts => ("crumb-fonts", "Fonts"),
                Route::RemoveBg => ("crumb-removebg", "Remove BG"),
                Route::Sfx => ("crumb-sfx", "SFX"),
                Route::Music => ("crumb-music", "Music"),
                Route::Video => ("crumb-video", "Video"),
                _ => ("crumb-convert", "Convert"),
            };
            breadcrumb = breadcrumb
                .child(
                    row()
                        .key("crumb-root")
                        .role("button")
                        .label("PPSidecar")
                        .help("Go to Home")
                        .focusable(true)
                        .cursor(Cursor::Pointer)
                        .h(22.0)
                        .px(4.0)
                        .gap(5.0)
                        .center_y()
                        .radius(k.radius.sm)
                        .hover(k.c.hover)
                        .press(k.c.pressed)
                        .on_press(|s: &mut AppState, tx: &mut Tx| s.navigate(Route::Home, tx))
                        .child(icon_glyph(&ic::PPSIDECAR_LOGO, 14.0, k.c.text_base))
                        .child(text("PPSidecar").font(p.ui()).color(k.c.text_muted).a11y_hidden()),
                )
                .child(crumb_sep(p))
                .child(crumb_link(p, ckey, clabel, clabel, true, |_, _| {}));
        }
        Route::Settings(tab) => {
            breadcrumb = breadcrumb
                .child(
                    IconButton::new(&ic::PPSIDECAR_LOGO)
                        .label("Home")
                        .help("Go to Home")
                        .variant(IconButtonVariant::Ghost)
                        .control_size(ControlSize::Small)
                        .on_press(|s: &mut AppState, tx: &mut Tx| s.navigate(Route::Home, tx))
                        .build(k)
                        .key("crumb-root"),
                )
                .child(crumb_sep(p))
                .child(crumb_link(
                    p,
                    "crumb-settings",
                    "Settings",
                    "Go to General settings",
                    false,
                    |s, tx| s.navigate(Route::Settings(SettingsTab::General), tx),
                ))
                .child(crumb_sep(p))
                .child(crumb_link(
                    p,
                    "crumb-settings-tab",
                    tab.label(),
                    tab.label(),
                    true,
                    |_, _| {},
                ));
        }
    }

    let pin_btn = row()
        .key("win-pin")
        .role("button")
        .label(if s.config.always_on_top { "Unpin window" } else { "Pin window" })
        .help(if s.config.always_on_top {
            "Disable always on top"
        } else {
            "Keep window always on top"
        })
        .focusable(true)
        .cursor(Cursor::Pointer)
        .w(28.0)
        .h(28.0)
        .center()
        .radius(k.radius.sm)
        .hover(k.c.hover)
        .press(k.c.pressed)
        .on_press(|s: &mut AppState| {
            let next = !s.config.always_on_top;
            s.set_pinned(next);
            s.show_toast(
                if next {
                    "Always on top enabled"
                } else {
                    "Always on top disabled"
                },
                false,
            );
        })
        .child(icon_glyph(
            if s.config.always_on_top { &ic::PIN_FILLED } else { &ic::PIN_OFF },
            15.0,
            if s.config.always_on_top { k.c.text_base } else { k.c.icon_muted },
        ));

    let right_actions = row().center_y().gap(2.0);

    let pad_right = if insets.trailing > 0.0 {
        insets.trailing + 4.0
    } else {
        8.0
    };
    let pad_left = if insets.leading > 0.0 {
        insets.leading + 4.0
    } else {
        8.0
    };

    row()
        .key("titlebar")
        .w_full()
        .h(TITLEBAR_H)
        .pl(pad_left)
        .pr(pad_right)
        .gap(8.0)
        .center_y()
        .justify_between()
        .fill(k.c.bg_base)
        .window_drag()
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .center_y()
                .gap(2.0)
                .children(app_menu)
                .child(pin_btn)
                .child(sidebar_btn)
                .child(dock_btn)
                .child(breadcrumb),
        )
        .child(right_actions)
}

/// Customizable favourites bar. Hold and drag items to reorder; right-click to customize.
pub fn navbar(s: &AppState, p: Paint) -> El {
    let k = p.k;
    let display = s.config.favourites_display;
    let show_icon = display.show_icon();
    let show_text = display.show_text();
    let slot_w = if show_text { 74.0 } else { 30.0 };

    let tab_border = if s.config.tab_bar_position == TabBarPosition::Bottom {
        [p.hair, 0.0, 0.0, 0.0]
    } else {
        [0.0, 0.0, p.hair, 0.0]
    };
    let mut bar = row()
        .key("navbar")
        .w_full()
        .h(NAVBAR_H)
        .px(10.0)
        .gap(2.0)
        .center_y()
        .scroll_x()
        .scroll_x_wheel(true)
        .scroll_edge_fade(12.0)
        .fill(k.c.bg_base)
        .border_sides(tab_border, k.c.border_muted)
        .on_secondary_press(|s: &mut AppState, pt, _| {
            s.open_overlay = None;
            s.pin_ctx_menu = Some((None, pt));
        });

    for (idx, tab) in s.config.pinned_tabs.iter().enumerate() {
        let tab = *tab;
        let target = tab_route(tab);
        let active = match (s.route, target) {
            (Route::Settings(_), Route::Settings(_)) => true,
            (a, b) => a == b,
        };
        let is_dragging = s.nav_drag.as_ref().is_some_and(|(t, _, _)| *t == tab);
        let is_lifted = is_dragging
            || s.nav_lifted == Some(tab)
            || s.nav_hold
                .is_some_and(|(t, since)| t == tab && since.elapsed().as_millis() >= 1000);
        let mut chip = row()
            .key(format!("nav-{}", tab.key_suffix()))
            .role("tab")
            .label(tab.label())
            .help(format!("{} · Hold 1s & drag to reorder", tab_tooltip(tab)))
            .checked(active)
            .focusable(true)
            .cursor(if is_lifted { Cursor::Grabbing } else { Cursor::Pointer })
            .h(24.0)
            .px(if show_text { 8.0 } else { 6.0 })
            .gap(if show_icon && show_text { 6.0 } else { 0.0 })
            .center_y()
            .radius(k.radius.sm)
            .fill(if is_lifted {
                k.c.layer_03
            } else if active {
                k.c.layer_02
            } else {
                Color::TRANSPARENT
            })
            .border(
                if is_lifted { p.hair } else { 0.0 },
                if is_lifted { k.c.border_base } else { Color::TRANSPARENT },
            )
            .mt(if is_lifted { -2.0 } else { 0.0 })
            .hover(k.c.hover)
            .press(k.c.pressed)
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                s.nav_hold = None;
                s.nav_lifted = None;
                s.navigate(target, tx);
            })
            .on_secondary_press(move |s: &mut AppState, pt, _| {
                s.open_overlay = None;
                s.pin_ctx_menu = Some((Some(tab), pt));
            })
            .on_drag(move |s: &mut AppState, drag, _| {
                if drag.cancelled {
                    if let Some((_, _, orig)) = s.nav_drag.take() {
                        s.config.pinned_tabs = orig;
                    }
                    s.nav_hold = None;
                    s.nav_lifted = None;
                    return;
                }
                let (_, since) = *s
                    .nav_hold
                    .get_or_insert_with(|| (tab, std::time::Instant::now()));
                if since.elapsed().as_millis() >= 1000 || drag.dx.abs() >= 10.0 {
                    s.nav_lifted = Some(tab);
                    let (_, start_idx, _) = s.nav_drag.get_or_insert_with(|| {
                        let cur_idx = s
                            .config
                            .pinned_tabs
                            .iter()
                            .position(|t| *t == tab)
                            .unwrap_or(idx);
                        (tab, cur_idx, s.config.pinned_tabs.clone())
                    });
                    let start = *start_idx;
                    let len = s.config.pinned_tabs.len();
                    if len > 1 {
                        let delta_slots = (drag.dx / slot_w).round() as isize;
                        let dest =
                            (start as isize + delta_slots).clamp(0, len as isize - 1) as usize;
                        s.config.move_pinned_tab(tab, dest);
                    }
                }
                if drag.phase == rune::Phase::Up {
                    s.nav_drag = None;
                    s.nav_hold = None;
                    s.nav_lifted = None;
                    s.save_config();
                }
            });

        if show_icon {
            chip = chip.child(icon_glyph(
                tab_icon(tab),
                14.0,
                if active { k.c.icon_base } else { k.c.icon_muted },
            ));
        }
        if show_text {
            chip = chip.child(
                text(tab.label())
                    .font(p.label())
                    .color(if active { k.c.text_base } else { k.c.text_muted })
                    .a11y_hidden(),
            );
        }

        bar = bar.child(chip);
    }

    bar
}

/// Optional OpenCode-style left navigation rail toggled via the top-left sidebar icon.
pub fn left_rail(s: &AppState, p: Paint) -> El {
    let k = p.k;

    let rail_border = if s.config.sidebar_position == SidebarPosition::Right {
        [0.0, 0.0, 0.0, p.hair]
    } else {
        [0.0, p.hair, 0.0, 0.0]
    };
    let mut rail = col()
        .key("left-rail")
        .w(LEFT_RAIL_W)
        .h_full()
        .px(8.0)
        .py(8.0)
        .gap(2.0)
        .fill(k.c.bg_base)
        .border_sides(rail_border, k.c.border_muted);

    for tab in PinnedTab::ALL {
        let target = tab_route(tab);
        let active = match (s.route, target) {
            (Route::Settings(_), Route::Settings(_)) => true,
            (a, b) => a == b,
        };
        rail = rail.child(
            row()
                .key(format!("rail-{}", tab.key_suffix()))
                .role("button")
                .label(tab.label())
                .help(tab_tooltip(tab))
                .focusable(true)
                .cursor(Cursor::Pointer)
                .w_full()
                .h(30.0)
                .px(8.0)
                .gap(8.0)
                .center_y()
                .radius(k.radius.sm)
                .fill(if active { k.c.layer_02 } else { Color::TRANSPARENT })
                .hover(k.c.hover)
                .press(k.c.pressed)
                .on_press(move |s: &mut AppState, tx: &mut Tx| s.navigate(target, tx))
                .on_secondary_press(move |s: &mut AppState, pt, _| {
                    s.open_overlay = None;
                    s.pin_ctx_menu = Some((Some(tab), pt));
                })
                .child(icon_glyph(
                    tab_icon(tab),
                    15.0,
                    if active { k.c.icon_base } else { k.c.icon_muted },
                ))
                .child(
                    text(tab.label())
                        .font(p.label())
                        .color(if active { k.c.text_base } else { k.c.text_muted })
                        .a11y_hidden(),
                ),
        );
    }

    rail = rail.child(el().grow(1.0)).child(
        row()
            .key("rail-downloads")
            .role("button")
            .label("Downloads")
            .help("Open Downloads folder in Explorer")
            .focusable(true)
            .cursor(Cursor::Pointer)
            .w_full()
            .h(30.0)
            .px(8.0)
            .gap(8.0)
            .center_y()
            .radius(k.radius.sm)
            .hover(k.c.hover)
            .press(k.c.pressed)
            .on_press(|s: &mut AppState| {
                let dir = cache::resolve_downloads_dir(s.config.override_root_opt());
                if let Err(e) = cache::open_folder_sync(&dir) {
                    s.show_toast(e, true);
                }
            })
            .child(icon_glyph(&ic::FOLDER, 15.0, k.c.icon_muted))
            .child(
                text("Downloads")
                    .font(p.ui())
                    .color(k.c.text_muted)
                    .a11y_hidden(),
            ),
    );

    rail
}

/// Startup non-blocking status banner (missing Premiere Pro warning or Bridge install offer).
pub fn startup_banner(s: &AppState, p: Paint) -> Option<El> {
    let k = p.k;
    if let Some(upd) = &s.update_available {
        if !s.dismiss_update_banner {
            return Some(
                row()
                    .key("update-banner")
                    .w_full()
                    .min_h(36.0)
                    .px(12.0)
                    .py(5.0)
                    .gap(8.0)
                    .center_y()
                    .justify_between()
                    .fill(k.c.layer_01)
                    .border_sides([0.0, 0.0, p.hair, 0.0], k.c.border_muted)
                    .child(
                        row()
                            .gap(8.0)
                            .center_y()
                            .grow(1.0)
                            .min_w(0.0)
                            .child(icon_glyph(&ic::DOWNLOAD, 14.0, k.c.icon_base))
                            .child(
                                text(format!("PPSidecar v{} is available", upd.version))
                                    .font(p.caption())
                                    .color(k.c.text_base),
                            ),
                    )
                    .child(
                        row()
                            .gap(4.0)
                            .center_y()
                            .child(
                                Button::new(if s.update_downloading { "Updating…" } else { "Update" })
                                    .variant(ButtonVariant::Contrast)
                                    .control_size(ControlSize::Small)
                                    .disabled(s.update_downloading)
                                    .help("Download and install the latest version")
                                    .on_press(|s: &mut AppState| s.install_available_update())
                                    .build(k)
                                    .key("update-install-btn"),
                            )
                            .child(
                                IconButton::new(&ic::X)
                                    .label("Dismiss")
                                    .help("Dismiss")
                                    .variant(IconButtonVariant::Ghost)
                                    .control_size(ControlSize::Small)
                                    .on_press(|s: &mut AppState| s.dismiss_update_banner = true)
                                    .build(k)
                                    .key("update-dismiss-btn"),
                            ),
                    ),
            );
        }
    }

    if !s.premiere_installed && !s.dismiss_ppro_warning {
        return Some(
            row()
                .key("ppro-warning-banner")
                .w_full()
                .min_h(34.0)
                .px(12.0)
                .py(5.0)
                .gap(8.0)
                .center_y()
                .justify_between()
                .fill(k.c.layer_01)
                .border_sides([0.0, 0.0, p.hair, 0.0], k.c.border_muted)
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(icon_glyph(&ic::ALERT_TRIANGLE, 14.0, k.c.warning.icon))
                        .child(
                            text("Adobe Premiere Pro not detected")
                                .font(p.caption())
                                .color(k.c.text_base),
                        ),
                )
                .child(
                    IconButton::new(&ic::X)
                        .label("Dismiss")
                        .help("Dismiss warning")
                        .variant(IconButtonVariant::Ghost)
                        .control_size(ControlSize::Small)
                        .on_press(|s: &mut AppState| s.dismiss_ppro_warning = true)
                        .build(k)
                        .key("ppro-warn-dismiss"),
                ),
        );
    }

    if s.premiere_installed && !s.bridge_installed && !s.dismiss_bridge_offer {
        return Some(
            row()
                .key("bridge-offer-banner")
                .w_full()
                .min_h(36.0)
                .px(12.0)
                .py(5.0)
                .gap(8.0)
                .center_y()
                .justify_between()
                .fill(k.c.layer_01)
                .border_sides([0.0, 0.0, p.hair, 0.0], k.c.border_muted)
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(icon_glyph(&ic::PUZZLE, 14.0, k.c.icon_base))
                        .child(
                            text("Premiere Bridge not installed")
                                .font(p.caption())
                                .color(k.c.text_base),
                        ),
                )
                .child(
                    row()
                        .gap(4.0)
                        .center_y()
                        .child(
                            Button::new("Install")
                                .variant(ButtonVariant::Contrast)
                                .control_size(ControlSize::Small)
                                .help("Install Premiere Pro CEP Bridge")
                                .on_press(|s: &mut AppState| s.install_premiere_bridge())
                                .build(k)
                                .key("bridge-offer-install"),
                        )
                        .child(
                            IconButton::new(&ic::X)
                                .label("Dismiss")
                                .help("Dismiss")
                                .variant(IconButtonVariant::Ghost)
                                .control_size(ControlSize::Small)
                                .on_press(|s: &mut AppState| s.dismiss_bridge_offer = true)
                                .build(k)
                                .key("bridge-offer-dismiss"),
                        ),
                ),
        );
    }

    None
}

/// Right-click context menu for adding/removing items on the pinned bar.
pub fn pin_context_menu(s: &AppState, p: Paint, overlays: &mut Vec<El>) {
    let Some((target_opt, pt)) = s.pin_ctx_menu else {
        return;
    };
    let mut menu = rune_kit::context_menu("pin-ctx-menu", el().key("pin-ctx-anchor"), Some(pt))
        .label("Favourites bar")
        .on_close(|s: &mut AppState| {
            s.pin_ctx_menu = None;
            s.sync_webview(s.route == Route::Browser);
        });

    if let Some(target) = target_opt {
        let pinned = s.config.is_tab_pinned(target);
        let lbl = if pinned {
            format!("Unpin {}", target.label())
        } else {
            format!("Pin {}", target.label())
        };
        let ic_ref = if pinned { &ic::PIN_OFF } else { &ic::PIN };
        menu = menu
            .item(
                MenuItem::new(lbl)
                    .key("pin-ctx-target")
                    .icon(ic_ref)
                    .on_select(move |s: &mut AppState| {
                        s.set_pinned_tab(target, !pinned);
                        s.pin_ctx_menu = None;
                        s.sync_webview(s.route == Route::Browser);
                    }),
            )
            .separator();
    }

    for tab in PinnedTab::ALL {
        let is_pinned = s.config.is_tab_pinned(tab);
        let ic_ref = if is_pinned {
            &ic::CHECK_CIRCLE_FILLED
        } else {
            &ic::PLUS
        };
        menu = menu.item(
            MenuItem::new(tab.label())
                .key(format!("pin-ctx-{}", tab.key_suffix()))
                .icon(ic_ref)
                .on_select(move |s: &mut AppState| {
                    s.toggle_pinned_tab(tab);
                    // Keep the right-click menu open so multiple tabs can be toggled in one go.
                }),
        );
    }

    let _ = menu.build(p.k, overlays);
}

pub fn collapsed_strip(s: &AppState, p: Paint, zoom: f32) -> El {
    let k = p.k;
    let mode = s.config.dock_mode;
    let host = s.host_label.as_str();

    let undock_btn = IconButton::new(&ic::X)
        .label("Disable docking")
        .help(format!("Undock: detach from {host} and return to normal window"))
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .on_press(|s: &mut AppState| {
            let host = s.host_label.clone();
            s.config.dock_pinned = false;
            s.shared
                .dock_pinned
                .store(false, std::sync::atomic::Ordering::Relaxed);
            s.set_dock_mode(DockMode::Off);
            s.show_toast(format!("Undocked from {host}"), false);
        })
        .build(k)
        .key("strip-undock-btn");

    if mode.is_horizontal() {
        let is_top = mode == DockMode::Top;
        let arrow = if is_top { &ic::CHEVRON_DOWN } else { &ic::CHEVRON_UP };
        let strip_h = (crate::platform::docking::STRIP_HEIGHT as f32 / zoom.max(0.5)).max(34.0);
        let border = if is_top {
            [0.0, 0.0, p.hair, 0.0]
        } else {
            [p.hair, 0.0, 0.0, 0.0]
        };
        let strip_row = row()
            .key("collapsed-strip")
            .w_full()
            .h(strip_h)
            .px(14.0)
            .center_y()
            .justify_between()
            .fill(k.c.bg_base)
            .border_sides(border, k.c.border_muted)
            .cursor(Cursor::Pointer)
            .help("Expand: hover or click to expand PPSidecar")
            .on_press(|s: &mut AppState| s.set_collapsed(false))
            .child(icon_glyph(&ic::PPSIDECAR_LOGO, 16.0, k.c.icon_base))
            .child(icon_glyph(arrow, 16.0, k.c.icon_muted))
            .child(undock_btn);
        let mut wrap = col().w_full().h_full().fill(k.c.bg_base);
        if !is_top {
            wrap = wrap.justify_end();
        }
        return wrap.child(strip_row);
    }

    let is_left = mode == DockMode::Left;
    let arrow = if is_left {
        &ic::CHEVRON_RIGHT
    } else {
        &ic::CHEVRON_LEFT
    };
    let strip_w = (crate::platform::docking::STRIP_WIDTH as f32 / zoom.max(0.5)).max(34.0);

    let mut strip_col = col()
        .key("collapsed-strip")
        .w(strip_w)
        .h_full()
        .px(4.0)
        // Clear the 38pt titlebar caption hit-zone so clicking the logo never hits close.
        .pt(44.0)
        .pb(16.0)
        .items_center()
        .justify_between()
        .fill(k.c.bg_base)
        .cursor(Cursor::Pointer)
        .help("Expand: hover or click to expand PPSidecar")
        .on_press(|s: &mut AppState| s.set_collapsed(false));

    if is_left {
        strip_col = strip_col.border_sides([0.0, p.hair, 0.0, 0.0], k.c.border_muted);
    } else {
        strip_col = strip_col.border_sides([0.0, 0.0, 0.0, p.hair], k.c.border_muted);
    }

    strip_col = strip_col
        .child(
            el().w_full()
                .h(24.0)
                .center()
                .child(icon_glyph(&ic::PPSIDECAR_LOGO, 16.0, k.c.icon_base)),
        )
        .child(
            el().w_full()
                .h(28.0)
                .center()
                .child(icon_glyph(arrow, 16.0, k.c.icon_muted)),
        )
        .child(el().w_full().h(26.0).center().child(undock_btn));

    // Anchor the narrow strip column to the on-screen window edge so icons never center
    // across the full hidden expanded width or clip into Windows 11 rounded corners.
    let mut wrap = row().w_full().h_full().fill(k.c.bg_base);
    if is_left {
        wrap = wrap.justify_end();
    }
    wrap.child(strip_col)
}

pub fn toast_overlay(s: &AppState, p: Paint) -> Option<El> {
    let (msg, is_err, shown_at) = s.toast.as_ref()?;
    let k = p.k;
    let (ic_ref, ic_col) = if *is_err {
        (&ic::ALERT_CIRCLE, k.c.danger.icon)
    } else {
        (&ic::CHECK_CIRCLE_2, k.c.success.icon)
    };
    let elapsed = shown_at.elapsed().as_secs_f32();
    let total_secs = if *is_err { 6.0 } else { 3.0 };
    let fade_start = total_secs - 0.32;
    // 420ms cubic ease-out slide-up & fade-in; 320ms cubic ease-in fade-out & slide-down.
    let (alpha, y_offset) = if elapsed < 0.42 {
        let t = (elapsed / 0.42).clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - t).powi(3);
        (ease, (1.0 - ease) * 16.0)
    } else if elapsed >= fade_start {
        let t = ((elapsed - fade_start) / 0.32).clamp(0.0, 1.0);
        let ease = t * t * t;
        ((1.0 - ease).max(0.0), ease * 10.0)
    } else {
        (1.0, 0.0)
    };
    let bottom_px = 14.0 - y_offset;
    let err_actions = (*is_err).then(|| {
        row()
            .gap(2.0)
            .center_y()
            .child(
                IconButton::new(&ic::COPY)
                    .label("Copy error")
                    .help("Copy full message")
                    .variant(IconButtonVariant::Ghost)
                    .control_size(ControlSize::Small)
                    .on_press(|s: &mut AppState| s.copy_toast())
                    .build(k)
                    .key("toast-copy-btn"),
            )
            .child(
                IconButton::new(&ic::X)
                    .label("Dismiss")
                    .help("Dismiss")
                    .variant(IconButtonVariant::Ghost)
                    .control_size(ControlSize::Small)
                    .on_press(|s: &mut AppState| s.dismiss_toast())
                    .build(k)
                    .key("toast-close-btn"),
            )
    });
    Some(
        row()
            .key("toast")
            .pin(Some(14.0), None, Some(14.0), Some(bottom_px))
            .min_h(32.0)
            .pl(12.0)
            .pr(if *is_err { 6.0 } else { 12.0 })
            .py(6.0)
            .gap(8.0)
            .center_y()
            .radius(k.radius.md)
            .fill(k.c.layer_02)
            .border(p.hair, k.c.border_base)
            .opacity(alpha)
            .hit()
            .on_press(|_: &mut AppState| {})
            .child(icon_glyph(ic_ref, 14.0, ic_col))
            .child(
                el().grow(1.0)
                    .min_w(0.0)
                    .clip_x()
                    .child(
                        text(msg.clone())
                            .font(p.caption())
                            .color(k.c.text_base)
                            .max_lines(2)
                            .selectable(true),
                    ),
            )
            .children(err_actions),
    )
}
