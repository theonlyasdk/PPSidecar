use crate::cache;
use crate::config::{
    self, DockMode, FavouritesDisplay, MediaViewMode, PinnedTab, SidebarPosition, TabBarPosition,
    UI_SCALE_PRESETS,
};
use crate::providers::{self, ProviderCategory, guard::{HealthState, format_cooldown, now_unix}};
use crate::state::{AppState, Route, SettingsTab};
use crate::ui::components::{Paint, format_bytes, icon_glyph, setting_row, settings_section, switch_row};
use crate::ui::icons as ic;
use rune::{Color, Cursor, El, Icon, ScrollSpec, Tx, col, el, row, text};
use rune_kit::{
    Badge, BadgeVariant, Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant,
    SegmentedControl, Select, SelectAppearance, Switch, TextInput,
};

pub fn view(
    s: &AppState,
    p: Paint,
    tab: SettingsTab,
    avail_w: f32,
    overlays: &mut Vec<El>,
) -> El {
    let k = p.k;
    let wide = avail_w >= 460.0;
    let q = s.settings_search.text.trim().to_lowercase();

    let title = tab.label();
    let pane = if q.is_empty() {
        match tab {
            SettingsTab::General => general_pane(s, p, overlays),
            SettingsTab::Apps => crate::ui::settings_apps::pane(s, p, overlays),
            SettingsTab::Shortcuts => crate::ui::settings_shortcuts::pane(s, p, overlays),
            SettingsTab::Sources => sources_pane(s, p, overlays),
            SettingsTab::Browser => browser_pane(s, p, overlays),
            SettingsTab::YtDlp => crate::ui::settings_ytdlp::pane(s, p, overlays),
            SettingsTab::Tools => tools_pane(s, p, overlays),
            SettingsTab::Storage => storage_pane(s, p, overlays),
            SettingsTab::About => about_pane(s, p),
        }
    } else {
        search_results_pane(s, p, &q, overlays)
    };

    if let Some(dlg) = s.tool_update_dialog.as_ref() {
        overlays.push(tool_update_dialog_overlay(p, dlg));
    }

    let tab_bar = (!wide).then(|| {
        let idx = match tab {
            SettingsTab::General => 0,
            SettingsTab::Apps => 1,
            SettingsTab::Shortcuts => 2,
            SettingsTab::Sources => 3,
            SettingsTab::Browser => 4,
            SettingsTab::YtDlp => 5,
            SettingsTab::Tools => 6,
            SettingsTab::Storage => 7,
            SettingsTab::About => 8,
        };
        el().w_full()
            .scroll_x()
            .scroll_x_wheel(true)
            .child(
                SegmentedControl::new(
                    &[
                        "General",
                        "Target Apps",
                        "Shortcuts",
                        "Sources",
                        "Browser",
                        "yt-dlp",
                        "Tools",
                        "Storage",
                        "About",
                    ],
                    Some(idx),
                )
                .key("settings-tabs")
                .label("Settings section")
                .as_tabs()
                .fit()
                .flat()
                .on_pick(|s: &mut AppState, i, tx: &mut Tx| {
                    let target = match i {
                        1 => SettingsTab::Apps,
                        2 => SettingsTab::Shortcuts,
                        3 => SettingsTab::Sources,
                        4 => SettingsTab::Browser,
                        5 => SettingsTab::YtDlp,
                        6 => SettingsTab::Tools,
                        7 => SettingsTab::Storage,
                        8 => SettingsTab::About,
                        _ => SettingsTab::General,
                    };
                    s.navigate(Route::Settings(target), tx);
                })
                .build(k),
            )
    });

    let is_about = q.is_empty() && tab == SettingsTab::About;
    let heading = if q.is_empty() {
        title.to_string()
    } else {
        format!("Results for \"{q}\"")
    };

    let content = if is_about {
        col()
            .key("settings-about-container")
            .grow(1.0)
            .min_w(0.0)
            .h_full()
            .fill(k.c.surface_base)
            .padding(12.0)
            .gap(12.0)
            .children(tab_bar)
            .child(pane)
    } else {
        col()
            .key("settings-scroll")
            .grow(1.0)
            .min_w(0.0)
            .h_full()
            .scroll(ScrollSpec::default())
            .scroll_edge_fade(18.0)
            .fill(k.c.surface_base)
            .padding(12.0)
            .gap(12.0)
            .children(tab_bar)
            .child(text(heading).font(p.heading()).color(k.c.text_base))
            .child(pane)
    };

    if wide {
        let rail_w = s.config.settings_rail_width.clamp(108.0, 280.0);
        let splitter = el()
            .key("settings-rail-splitter")
            .w(p.hair)
            .h_full()
            .fill(k.c.border_muted)
            .cursor(Cursor::ResizeEw)
            .help("Drag to resize sidebar")
            .on_drag(|s: &mut AppState, drag, _| {
                if drag.cancelled {
                    if let Some(start) = s.settings_rail_drag_start.take() {
                        s.set_settings_rail_width(start);
                    }
                    return;
                }
                let start = *s
                    .settings_rail_drag_start
                    .get_or_insert(s.config.settings_rail_width);
                s.set_settings_rail_width(start + drag.dx);
                if drag.phase == rune::Phase::Up {
                    s.settings_rail_drag_start = None;
                }
            });

        row()
            .key("settings-view")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(settings_rail(s, p, tab, rail_w))
            .child(splitter)
            .child(content)
    } else {
        col()
            .key("settings-view")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(content)
    }
}

fn settings_rail(s: &AppState, p: Paint, active_tab: SettingsTab, width: f32) -> El {
    let k = p.k;
    let items: [(&str, &Icon, &str, SettingsTab); 9] = [
        ("stab-general", &ic::SLIDERS_HORIZONTAL, "General", SettingsTab::General),
        ("stab-apps", &ic::APP_WINDOW, "Target Apps", SettingsTab::Apps),
        ("stab-shortcuts", &ic::KEYBOARD, "Shortcuts", SettingsTab::Shortcuts),
        ("stab-sources", &ic::CPU, "Sources", SettingsTab::Sources),
        ("stab-browser", &ic::GLOBE, "Browser", SettingsTab::Browser),
        ("stab-ytdlp", &ic::DOWNLOAD, "yt-dlp", SettingsTab::YtDlp),
        ("stab-tools", &ic::SLIDERS_HORIZONTAL, "Tools", SettingsTab::Tools),
        ("stab-storage", &ic::HARD_DRIVE, "Storage", SettingsTab::Storage),
        ("stab-about", &ic::INFO, "About", SettingsTab::About),
    ];

    let search = TextInput::new(&s.settings_search)
        .width(None)
        .placeholder("Search")
        .leading_icon(&ic::SEARCH)
        .leading_icon_size(13.0)
        .on_edit(|s: &mut AppState| &mut s.settings_search)
        .build(k)
        .key("settings-search");

    let rail = col()
        .key("settings-subnav")
        .w(width)
        .h_full()
        .px(8.0)
        .py(10.0)
        .gap(8.0)
        .fill(k.c.bg_base)
        .child(search);

    let mut nav = col().w_full().gap(2.0);
    for (key, ic_ref, label, tab) in items {
        let active = active_tab == tab && s.settings_search.text.trim().is_empty();
        nav = nav.child(
            row()
                .key(key)
                .role("tab")
                .label(label)
                .checked(active)
                .focusable(true)
                .cursor(Cursor::Pointer)
                .w_full()
                .h(28.0)
                .px(8.0)
                .gap(7.0)
                .center_y()
                .radius(k.radius.sm)
                .fill(if active { k.c.layer_02 } else { Color::TRANSPARENT })
                .hover(k.c.hover)
                .press(k.c.pressed)
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    s.settings_search = rune::TextEdit::new("");
                    s.navigate(Route::Settings(tab), tx);
                })
                .child(icon_glyph(
                    ic_ref,
                    14.0,
                    if active { k.c.icon_base } else { k.c.icon_muted },
                ))
                .child(
                    text(label)
                        .font(p.label())
                        .color(if active { k.c.text_base } else { k.c.text_muted })
                        .a11y_hidden(),
                ),
        );
    }

    rail.child(nav)
}

fn zoom_select(s: &AppState, p: Paint, overlays: &mut Vec<El>) -> El {
    let options: Vec<&'static str> = UI_SCALE_PRESETS.iter().map(|(_, l)| *l).collect();
    let current = config::ui_scale_label(s.config.ui_scale);
    Select::new("zoom-select", &options)
        .label("UI scale")
        .appearance(SelectAppearance::Inline)
        .current(Some(current))
        .open(s.is_overlay_open("zoom-select"))
        .on_toggle(|s: &mut AppState| s.toggle_overlay("zoom-select"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .on_choose(|s: &mut AppState, v, _| {
            let scale = config::parse_ui_scale(v);
            s.set_ui_scale(scale);
            s.open_overlay = None;
        })
        .build(p.k, overlays)
}

fn tab_bar_pos_select(s: &AppState, p: Paint, overlays: &mut Vec<El>) -> El {
    let options: Vec<&'static str> = TabBarPosition::ALL.iter().map(|m| m.label()).collect();
    Select::new("tab-bar-pos-select", &options)
        .label("Tab bar position")
        .appearance(SelectAppearance::Inline)
        .current(Some(s.config.tab_bar_position.label()))
        .open(s.is_overlay_open("tab-bar-pos-select"))
        .on_toggle(|s: &mut AppState| s.toggle_overlay("tab-bar-pos-select"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .on_choose(|s: &mut AppState, v, _| {
            s.set_tab_bar_position(TabBarPosition::from_label(v));
            s.open_overlay = None;
        })
        .build(p.k, overlays)
}

fn sidebar_pos_select(s: &AppState, p: Paint, overlays: &mut Vec<El>) -> El {
    let options: Vec<&'static str> = SidebarPosition::ALL.iter().map(|m| m.label()).collect();
    Select::new("sidebar-pos-select", &options)
        .label("Sidebar position")
        .appearance(SelectAppearance::Inline)
        .current(Some(s.config.sidebar_position.label()))
        .open(s.is_overlay_open("sidebar-pos-select"))
        .on_toggle(|s: &mut AppState| s.toggle_overlay("sidebar-pos-select"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .on_choose(|s: &mut AppState, v, _| {
            s.set_sidebar_position(SidebarPosition::from_label(v));
            s.open_overlay = None;
        })
        .build(p.k, overlays)
}

fn dock_select(s: &AppState, p: Paint, overlays: &mut Vec<El>) -> El {
    let options = [
        DockMode::Top.label(),
        DockMode::Left.label(),
        DockMode::Bottom.label(),
        DockMode::Right.label(),
    ];
    let cur = s.config.preferred_dock_mode();
    Select::new("dock-select", &options)
        .label("Dock position")
        .appearance(SelectAppearance::Inline)
        .current(Some(cur.label()))
        .open(s.is_overlay_open("dock-select"))
        .on_toggle(|s: &mut AppState| s.toggle_overlay("dock-select"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .on_choose(|s: &mut AppState, v, _| {
            let mode = DockMode::from_label(v);
            s.set_dock_position(mode);
            s.open_overlay = None;
        })
        .build(p.k, overlays)
}

fn favourites_display_select(s: &AppState, p: Paint, overlays: &mut Vec<El>) -> El {
    let options: Vec<&'static str> = FavouritesDisplay::ALL.iter().map(|d| d.label()).collect();
    let current = s.config.favourites_display.label();
    Select::new("fav-display-select", &options)
        .label("Favourites bar display")
        .appearance(SelectAppearance::Inline)
        .current(Some(current))
        .open(s.is_overlay_open("fav-display-select"))
        .on_toggle(|s: &mut AppState| s.toggle_overlay("fav-display-select"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .on_choose(|s: &mut AppState, v, _| {
            s.set_favourites_display(FavouritesDisplay::from_label(v));
            s.open_overlay = None;
        })
        .build(p.k, overlays)
}

fn media_view_select(s: &AppState, p: Paint, overlays: &mut Vec<El>) -> El {
    let options: Vec<&'static str> = MediaViewMode::ALL.iter().map(|m| m.label()).collect();
    let current = s.config.media_view_mode.label();
    Select::new("media-view-select", &options)
        .label("Media view mode")
        .appearance(SelectAppearance::Inline)
        .current(Some(current))
        .open(s.is_overlay_open("media-view-select"))
        .on_toggle(|s: &mut AppState| s.toggle_overlay("media-view-select"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .on_choose(|s: &mut AppState, v, _| {
            s.set_media_view_mode(MediaViewMode::from_label(v));
            s.open_overlay = None;
        })
        .build(p.k, overlays)
}

fn general_pane(s: &AppState, p: Paint, overlays: &mut Vec<El>) -> El {
    let mut pinned_rows: Vec<El> = vec![setting_row(
        p,
        "fav-display-row",
        Some(&ic::EYE),
        "Display",
        favourites_display_select(s, p, overlays),
    )];
    pinned_rows.extend(PinnedTab::ALL.into_iter().map(|tab| {
        let pinned = s.config.is_tab_pinned(tab);
        let sw = Switch::new(pinned)
            .web()
            .key(format!("pin-sw-{}", tab.key_suffix()))
            .label(tab.label())
            .hide_label()
            .on_toggle(move |s: &mut AppState| s.toggle_pinned_tab(tab))
            .build(p.k);
        let ic_ref = match tab {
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
        };
        setting_row(p, &format!("pin-row-{}", tab.key_suffix()), Some(ic_ref), tab.label(), sw)
    }));

    let root = col()
        .w_full()
        .gap(12.0)
        .child(settings_section(
            p,
            "appearance-sec",
            "Appearance",
            [
                setting_row(
                    p,
                    "zoom-row",
                    Some(&ic::ZOOM_IN),
                    "Zoom",
                    zoom_select(s, p, overlays),
                ),
                setting_row(
                    p,
                    "media-view-row",
                    Some(&ic::LAYOUT_GRID),
                    "Media view",
                    media_view_select(s, p, overlays),
                ),
                setting_row(
                    p,
                    "tab-bar-pos-row",
                    Some(if s.config.tab_bar_position == TabBarPosition::Bottom {
                        &ic::PANEL_BOTTOM
                    } else {
                        &ic::PANEL_TOP
                    }),
                    "Tab bar position",
                    tab_bar_pos_select(s, p, overlays),
                ),
                setting_row(
                    p,
                    "sidebar-pos-row",
                    Some(if s.config.sidebar_position == SidebarPosition::Right {
                        &ic::PANEL_RIGHT
                    } else {
                        &ic::PANEL_LEFT
                    }),
                    "Sidebar position",
                    sidebar_pos_select(s, p, overlays),
                ),
            ],
        ))
        .child(settings_section(p, "pinned-sec", "Favourites bar", pinned_rows))
        .child(settings_section(
            p,
            "docking-sec",
            "Docking",
            [
                setting_row(
                    p,
                    "dock-pos-row",
                    Some(&ic::PANEL_RIGHT_CLOSE),
                    "Dock position",
                    dock_select(s, p, overlays),
                ),
                switch_row(
                    p,
                    "dock-stay-row",
                    Some(&ic::PIN),
                    "Stay docked",
                    s.config.dock_mode != DockMode::Off || s.config.dock_pinned,
                    |s| s.toggle_dock(),
                ),
                switch_row(
                    p,
                    "dock-autocollapse",
                    Some(&ic::PANEL_LEFT_CLOSE),
                    "Auto-collapse",
                    s.config.auto_collapse,
                    |s| s.set_auto_collapse(!s.config.auto_collapse),
                ),
                switch_row(
                    p,
                    "dock-autotarget",
                    Some(&ic::APP_WINDOW),
                    "Auto-dock target apps",
                    s.config.auto_dock_target_apps,
                    |s| s.set_auto_dock_target_apps(!s.config.auto_dock_target_apps),
                ),
            ],
        ))
        .child(settings_section(
            p,
            "window-sec",
            "Window",
            [
                switch_row(
                    p,
                    "win-menu-btn-row",
                    Some(&ic::MENU),
                    "Show menu button",
                    s.config.show_menu_button,
                    |s| s.set_show_menu_button(!s.config.show_menu_button),
                ),
                switch_row(
                    p,
                    "win-pin-row",
                    Some(&ic::PIN),
                    "Always on top",
                    s.config.always_on_top,
                    |s| s.set_pinned(!s.config.always_on_top),
                ),
                switch_row(
                    p,
                    "win-autohide",
                    Some(&ic::EYE),
                    "Follow target app focus",
                    s.config.auto_hide_premiere,
                    |s| s.set_auto_hide_premiere(!s.config.auto_hide_premiere),
                ),
                switch_row(
                    p,
                    "win-hidetray",
                    Some(&ic::EYE_OFF),
                    "Hide to tray",
                    s.config.hide_to_tray,
                    |s| s.set_hide_to_tray(!s.config.hide_to_tray),
                ),
                switch_row(
                    p,
                    "win-startup",
                    Some(&ic::ROTATE_CW),
                    "Open at startup",
                    s.run_at_startup,
                    |s| s.toggle_run_at_startup(),
                ),
                setting_row(
                    p,
                    "win-hotkey-row",
                    Some(&ic::KEYBOARD),
                    "Shortcuts",
                    Button::new("Customize")
                        .variant(ButtonVariant::Neutral)
                        .control_size(ControlSize::Small)
                        .help("Shortcuts: open the Shortcuts page to customize key bindings")
                        .on_press(|s: &mut AppState, tx: &mut Tx| {
                            s.navigate(Route::Settings(SettingsTab::Shortcuts), tx);
                        })
                        .build(p.k)
                        .key("open-shortcuts-btn"),
                ),
                switch_row(
                    p,
                    "win-autoupdate",
                    Some(&ic::REFRESH_CW),
                    "Auto-check updates",
                    s.config.auto_check_updates,
                    |s| s.set_auto_check_updates(!s.config.auto_check_updates),
                ),
            ],
        ));

    root
}

fn provider_icon(id: &str) -> &'static Icon {
    match id {
        "bing" | "duckduckgo" | "yahoo" | "google" => &ic::SEARCH,
        "tenor" | "giphy" => &ic::FILM,
        "wallhaven" | "flickr" | "pexels" | "pixabay" | "unsplash" => &ic::IMAGE,
        "nasa" | "inaturalist" => &ic::SPARKLES,
        "wikimedia" | "openverse" | "archive" => &ic::GLOBE,
        "artic" | "cleveland" | "vam" => &ic::LAYERS,
        _ => &ic::GLOBE,
    }
}

fn source_health_control(s: &AppState, p: Paint, id: &str, missing_key: bool) -> Option<El> {
    let k = p.k;
    if missing_key {
        return Some(
            Badge::new("Key needed")
                .variant(BadgeVariant::Subtle)
                .build(k),
        );
    }
    let h = s.provider_health.get(id)?;
    let now = now_unix();
    if h.is_cooling_down(now) {
        let rem = format_cooldown(h.remaining_cooldown_secs(now));
        let tip = h
            .message
            .clone()
            .unwrap_or_else(|| "Rate-limited: cooling down".into());
        let id_reset = id.to_string();
        return Some(
            row()
                .gap(4.0)
                .center_y()
                .child(
                    el().help(tip)
                        .child(
                            Badge::new(format!("Paused · {rem}"))
                                .variant(BadgeVariant::Subtle)
                                .build(k),
                        ),
                )
                .child(
                    IconButton::new(&ic::ROTATE_CW)
                        .label("Retry now")
                        .help("Clear local cooldown timer")
                        .variant(IconButtonVariant::Ghost)
                        .control_size(ControlSize::Small)
                        .on_press(move |s: &mut AppState| s.reset_provider_cooldown(&id_reset))
                        .build(k)
                        .key(format!("src-retry-{id}")),
                ),
        );
    }
    match h.state {
        HealthState::Ok => Some(
            Badge::new(format!("{}", h.last_count))
                .variant(BadgeVariant::Subtle)
                .build(k),
        ),
        HealthState::Empty => Some(
            Badge::new("0")
                .variant(BadgeVariant::Subtle)
                .build(k),
        ),
        HealthState::Error => {
            let tip = h
                .message
                .clone()
                .unwrap_or_else(|| "Request failed".into());
            Some(
                el().help(tip)
                    .px(4.0)
                    .child(icon_glyph(&ic::ALERT_TRIANGLE, 13.0, k.c.warning.icon)),
            )
        }
        HealthState::Idle | HealthState::Throttled => None,
    }
}

fn provider_row(s: &AppState, p: Paint, id: &str, label: &str, requires_key: bool) -> El {
    let k = p.k;
    let enabled = s.config.is_provider_enabled(id);
    let missing_key = requires_key
        && s.config
            .provider_api_keys
            .get(id)
            .map(|v| v.trim().is_empty())
            .unwrap_or(true);
    let id_owned = id.to_string();
    let sw = Switch::new(enabled)
        .web()
        .key(format!("src-sw-{id}"))
        .label(label)
        .hide_label()
        .on_toggle(move |s: &mut AppState| {
            let next = !s.config.is_provider_enabled(&id_owned);
            s.config.enabled_providers.insert(id_owned.clone(), next);
            s.save_config();
        })
        .build(k);
    let health = source_health_control(s, p, id, missing_key);
    let ctrl = row()
        .gap(8.0)
        .center_y()
        .children(health)
        .child(sw);
    setting_row(p, &format!("src-toggle-{id}"), Some(provider_icon(id)), label, ctrl)
}

fn sources_pane(s: &AppState, p: Paint, overlays: &mut Vec<El>) -> El {
    let k = p.k;
    let depth_labels: Vec<&'static str> = config::SEARCH_DEPTH_PRESETS
        .iter()
        .map(|(_, l)| *l)
        .collect();
    let depth_cur = config::search_depth_label(s.config.search_depth);
    let depth_select = Select::new("search-depth-select", &depth_labels)
        .label("Pages per query")
        .appearance(SelectAppearance::Inline)
        .current(Some(depth_cur))
        .open(s.is_overlay_open("search-depth-select"))
        .on_toggle(|s: &mut AppState| s.toggle_overlay("search-depth-select"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .on_choose(|s: &mut AppState, v, _| {
            s.set_search_depth(config::parse_search_depth(v));
            s.open_overlay = None;
        })
        .build(k, overlays);

    let now = now_unix();
    let paused_count = s
        .provider_health
        .values()
        .filter(|h| h.is_cooling_down(now))
        .count();

    let mut depth_rows = vec![
        setting_row(
            p,
            "src-depth-row",
            Some(&ic::LAYERS),
            "Depth",
            depth_select,
        ),
        setting_row(
            p,
            "src-cache-row",
            Some(&ic::HARD_DRIVE),
            "Search cache (24h)",
            Button::new("Clear")
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Small)
                .help("Clear cached search results")
                .on_press(|s: &mut AppState| s.clear_search_cache())
                .build(k)
                .key("src-cache-clear-btn"),
        ),
    ];
    if paused_count > 0 {
        depth_rows.push(setting_row(
            p,
            "src-cooldowns-row",
            Some(&ic::ALERT_TRIANGLE),
            "Paused sources",
            row()
                .gap(6.0)
                .center_y()
                .child(
                    Badge::new(format!("{paused_count}"))
                        .variant(BadgeVariant::Subtle)
                        .build(k),
                )
                .child(
                    Button::new("Reset")
                        .variant(ButtonVariant::Neutral)
                        .control_size(ControlSize::Small)
                        .help("Clear local cooldown timers")
                        .on_press(|s: &mut AppState| s.reset_all_cooldowns())
                        .build(k)
                        .key("src-cooldowns-reset-btn"),
                ),
        ));
    }

    let make_cat_rows = |cat: ProviderCategory| -> Vec<El> {
        providers::PROVIDER_DEFS
            .iter()
            .filter(|d| d.category == cat)
            .map(|d| provider_row(s, p, d.id, d.label, d.requires_key))
            .collect()
    };

    let api_key_rows: Vec<El> = providers::PROVIDER_DEFS
        .iter()
        .filter(|d| d.category == ProviderCategory::ApiKeys)
        .filter_map(|d| {
            let edit = s.api_key_edits.get(d.id)?;
            let id_change = d.id.to_string();
            let id_blur = d.id.to_string();
            let id_sub = d.id.to_string();
            let id_edit = d.id.to_string();
            let input = TextInput::new(edit)
                .width(None)
                .placeholder("Optional API key…")
                .on_edit(move |s: &mut AppState| {
                    s.api_key_edits
                        .entry(id_edit.clone())
                        .or_insert_with(|| rune::TextEdit::new(""))
                })
                .on_change(move |s: &mut AppState, _| s.apply_provider_api_key(&id_change))
                .on_blur(move |s: &mut AppState, _| s.apply_provider_api_key(&id_blur))
                .on_submit(move |s: &mut AppState, _| s.apply_provider_api_key(&id_sub))
                .build(k)
                .key(format!("src-key-{}", d.id));
            let enabled = s.config.is_provider_enabled(d.id);
            let id_sw = d.id.to_string();
            let sw = Switch::new(enabled)
                .web()
                .key(format!("src-sw-{}", d.id))
                .label(d.label)
                .hide_label()
                .on_toggle(move |s: &mut AppState| {
                    let next = !s.config.is_provider_enabled(&id_sw);
                    s.config.enabled_providers.insert(id_sw.clone(), next);
                    s.save_config();
                })
                .build(k);
            Some(
                col()
                    .key(format!("src-api-row-{}", d.id))
                    .w_full()
                    .px(12.0)
                    .py(8.0)
                    .gap(6.0)
                    .child(
                        row()
                            .w_full()
                            .gap(10.0)
                            .center_y()
                            .justify_between()
                            .child(
                                row()
                                    .gap(10.0)
                                    .center_y()
                                    .grow(1.0)
                                    .min_w(0.0)
                                    .child(icon_glyph(provider_icon(d.id), 14.0, k.c.icon_muted))
                                    .child(text(d.label).font(p.label()).color(k.c.text_base)),
                            )
                            .child(sw),
                    )
                    .children(enabled.then_some(input)),
            )
        })
        .collect();

    col()
        .w_full()
        .gap(12.0)
        .child(settings_section(p, "src-depth-sec", "Search Depth", depth_rows))
        .child(settings_section(
            p,
            "src-web-sec",
            "Web Search",
            make_cat_rows(ProviderCategory::WebSearch),
        ))
        .child(settings_section(
            p,
            "src-open-sec",
            "Open Libraries & Media",
            make_cat_rows(ProviderCategory::OpenLibraries),
        ))
        .child(settings_section(
            p,
            "src-gif-sec",
            "GIFs",
            make_cat_rows(ProviderCategory::Gifs),
        ))
        .child(settings_section(
            p,
            "src-keys-sec",
            "Optional API Keys",
            api_key_rows,
        ))
        .child(custom_pages_section(s, p))
}

fn custom_pages_section(s: &AppState, p: Paint) -> El {
    let k = p.k;
    let notice = row()
        .key("custom-pages-login-notice")
        .w_full()
        .min_w(0.0)
        .px(10.0)
        .py(8.0)
        .gap(8.0)
        .center_y()
        .radius(k.radius.sm)
        .fill(k.c.layer_02)
        .child(icon_glyph(&ic::INFO, 13.0, k.c.warning.icon))
        .child(
            text("Only paste public web pages that do not require a login.")
                .font(p.caption())
                .color(k.c.text_muted)
                .grow(1.0)
                .min_w(0.0)
                .wrap(),
        );

    let url_input = TextInput::new(&s.custom_page_url_edit)
        .width(None)
        .leading_icon(&ic::GLOBE)
        .leading_icon_size(13.0)
        .placeholder("https://example.com/gallery (no login required)")
        .on_edit(|s: &mut AppState| &mut s.custom_page_url_edit)
        .on_submit(|s: &mut AppState, _| s.add_custom_page())
        .build(k)
        .key("custom-page-url-input");

    let label_input = TextInput::new(&s.custom_page_label_edit)
        .width(Some(110.0))
        .placeholder("Label (opt.)")
        .on_edit(|s: &mut AppState| &mut s.custom_page_label_edit)
        .on_submit(|s: &mut AppState, _| s.add_custom_page())
        .build(k)
        .key("custom-page-label-input");

    let add_btn = Button::new("Add")
        .variant(ButtonVariant::Contrast)
        .icon(&ic::PLUS)
        .control_size(ControlSize::Small)
        .help("Add a public web page without login")
        .on_press(|s: &mut AppState| s.add_custom_page())
        .build(k)
        .key("custom-page-add-btn");

    let mut form_rows = vec![
        col()
            .w_full()
            .px(12.0)
            .py(10.0)
            .gap(8.0)
            .child(notice)
            .child(url_input)
            .child(
                row()
                    .w_full()
                    .gap(6.0)
                    .center_y()
                    .justify_between()
                    .child(label_input)
                    .child(add_btn),
            )
            .children(s.custom_page_error.as_ref().map(|err| {
                text(err.clone())
                    .font(p.caption())
                    .color(k.c.warning.icon)
                    .wrap()
            })),
    ];

    for cp in &s.config.custom_pages {
        let id_tog = cp.id.clone();
        let id_del = cp.id.clone();
        let id_mode = cp.id.clone();
        let url_open = cp.url.clone();
        let cid = format!("custom_{}", cp.id);
        let health = source_health_control(s, p, &cid, false);
        let sw = Switch::new(cp.enabled)
            .web()
            .key(format!("cp-sw-{}", cp.id))
            .label(cp.label.clone())
            .hide_label()
            .on_toggle(move |s: &mut AppState| s.toggle_custom_page(&id_tog))
            .build(k);

        let mode_btn = Button::new(if cp.match_all { "All" } else { "Match" })
            .variant(ButtonVariant::GhostMuted)
            .control_size(ControlSize::Small)
            .help(if cp.match_all {
                "Include all images from this page on searches"
            } else {
                "Only include images matching search keywords"
            })
            .on_press(move |s: &mut AppState| s.toggle_custom_page_match_all(&id_mode))
            .build(k)
            .key(format!("cp-mode-{}", cp.id));

        form_rows.push(
            col()
                .key(format!("cp-row-{}", cp.id))
                .w_full()
                .min_w(0.0)
                .px(12.0)
                .py(8.0)
                .gap(4.0)
                .child(
                    row()
                        .w_full()
                        .min_w(0.0)
                        .gap(8.0)
                        .center_y()
                        .justify_between()
                        .child(
                            el().grow(1.0)
                                .min_w(0.0)
                                .clip_x()
                                .child(
                                    text(cp.label.clone())
                                        .font(p.label())
                                        .color(k.c.text_base),
                                ),
                        )
                        .child(
                            row()
                                .gap(4.0)
                                .center_y()
                                .children(health)
                                .child(sw),
                        ),
                )
                .child(
                    row()
                        .w_full()
                        .min_w(0.0)
                        .gap(6.0)
                        .center_y()
                        .justify_between()
                        .child(
                            el().grow(1.0)
                                .min_w(0.0)
                                .clip_x()
                                .child(
                                    text(cp.url.clone())
                                        .font(p.caption())
                                        .color(k.c.text_muted),
                                ),
                        )
                        .child(
                            row()
                                .gap(2.0)
                                .center_y()
                                .child(mode_btn)
                                .child(
                                    IconButton::new(&ic::EXTERNAL_LINK)
                                        .label("Open in Browser")
                                        .help("Open page in built-in Browser")
                                        .variant(IconButtonVariant::Ghost)
                                        .control_size(ControlSize::Small)
                                        .on_press(move |s: &mut AppState, tx: &mut Tx| {
                                            s.open_url_in_browser(&url_open, tx);
                                        })
                                        .build(k)
                                        .key(format!("cp-open-{}", cp.id)),
                                )
                                .child(
                                    IconButton::new(&ic::TRASH_2)
                                        .label("Remove")
                                        .help("Remove custom web page")
                                        .variant(IconButtonVariant::Ghost)
                                        .control_size(ControlSize::Small)
                                        .on_press(move |s: &mut AppState| s.remove_custom_page(&id_del))
                                        .build(k)
                                        .key(format!("cp-del-{}", cp.id)),
                                ),
                        ),
                ),
        );
    }

    settings_section(p, "src-custom-sec", "Custom Web Pages", form_rows)
}

fn browser_pane(s: &AppState, p: Paint, overlays: &mut Vec<El>) -> El {
    let k = p.k;
    let labels: Vec<&str> = s.detected_browsers.iter().map(|b| b.label.as_str()).collect();
    let current_label = s
        .selected_browser_id
        .as_deref()
        .and_then(|id| s.detected_browsers.iter().find(|b| b.id == id))
        .map(|b| b.label.as_str());

    let browser_control = if labels.is_empty() {
        Badge::new("No browsers found")
            .variant(BadgeVariant::Subtle)
            .build(k)
    } else {
        Select::new("cookie-browser-select", &labels)
            .label("Source browser")
            .appearance(SelectAppearance::Inline)
            .current(current_label)
            .open(s.is_overlay_open("cookie-browser-select"))
            .on_toggle(|s: &mut AppState| s.toggle_overlay("cookie-browser-select"))
            .on_close(|s: &mut AppState| s.open_overlay = None)
            .on_choose(|s: &mut AppState, v, _| {
                if let Some(found) = s.detected_browsers.iter().find(|b| b.label == v) {
                    s.selected_browser_id = Some(found.id.clone());
                }
                s.open_overlay = None;
            })
            .build(k, overlays)
    };

    let mut cookie_rows = vec![
        setting_row(p, "cookie-browser-row", Some(&ic::GLOBE), "Browser", browser_control),
        setting_row(
            p,
            "cookie-import-row",
            Some(&ic::LOCK),
            "Cookies",
            row()
                .gap(4.0)
                .center_y()
                .child(
                    IconButton::new(&ic::REFRESH_CW)
                        .label("Rescan")
                        .help("Rescan installed browsers")
                        .variant(IconButtonVariant::Ghost)
                        .control_size(ControlSize::Small)
                        .on_press(|s: &mut AppState| {
                            s.refresh_detected_browsers();
                            s.show_toast(
                                format!("Found {} browser profile(s)", s.detected_browsers.len()),
                                false,
                            );
                        })
                        .build(k)
                        .key("cookie-rescan-btn"),
                )
                .child(
                    Button::new("Import file")
                        .variant(ButtonVariant::Neutral)
                        .control_size(ControlSize::Small)
                        .disabled(s.cookie_import_busy)
                        .help("Import a Netscape cookies.txt file (useful for v20 app-bound browsers)")
                        .on_press(|s: &mut AppState| s.import_cookies_from_file())
                        .build(k)
                        .key("cookie-import-file-btn"),
                )
                .child(
                    Button::new(if s.cookie_import_busy { "Importing…" } else { "Import" })
                        .variant(ButtonVariant::Contrast)
                        .control_size(ControlSize::Small)
                        .disabled(s.cookie_import_busy || s.detected_browsers.is_empty())
                        .help("Import cookies into built-in browser")
                        .on_press(|s: &mut AppState| s.import_cookies_from_selected())
                        .build(k)
                        .key("cookie-import-btn"),
                ),
        ),
    ];

    if let Some(status) = &s.cookie_status {
        cookie_rows.push(
            row()
                .key("cookie-status-row")
                .w_full()
                .px(12.0)
                .py(8.0)
                .child(
                    text(status.clone())
                        .font(p.caption())
                        .color(k.c.text_muted)
                        .wrap(),
                ),
        );
    }

    let open_ytdlp_btn = Button::new("Open yt-dlp")
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Small)
        .help("Open yt-dlp: go to yt-dlp settings and cookie options")
        .on_press(|s: &mut AppState, tx: &mut Tx| s.navigate(Route::Settings(SettingsTab::YtDlp), tx))
        .build(k)
        .key("br-open-ytdlp-btn");

    let br_zoom_labels: Vec<&'static str> = config::BROWSER_ZOOM_PRESETS
        .iter()
        .map(|(_, l)| *l)
        .collect();
    let br_zoom_select = Select::new("br-zoom-select", &br_zoom_labels)
        .label("Default browser zoom")
        .appearance(SelectAppearance::Inline)
        .current(Some(config::browser_zoom_label(s.config.browser_zoom)))
        .open(s.is_overlay_open("br-zoom-select"))
        .on_toggle(|s: &mut AppState| s.toggle_overlay("br-zoom-select"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .on_choose(|s: &mut AppState, v, _| {
            s.set_browser_zoom(config::parse_browser_zoom(v));
            s.open_overlay = None;
        })
        .build(k, overlays);

    let se_labels: Vec<&'static str> = config::BrowserSearchEngine::ALL
        .iter()
        .map(|e| e.label())
        .collect();
    let se_select = Select::new("br-search-engine-select", &se_labels)
        .label("Search engine")
        .appearance(SelectAppearance::Inline)
        .current(Some(s.config.browser_search_engine.label()))
        .open(s.is_overlay_open("br-search-engine-select"))
        .on_toggle(|s: &mut AppState| s.toggle_overlay("br-search-engine-select"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .on_choose(|s: &mut AppState, v, _| {
            s.set_browser_search_engine(config::BrowserSearchEngine::from_label(v));
            s.open_overlay = None;
        })
        .build(k, overlays);

    let home_input = TextInput::new(&s.browser_home_edit)
        .width(None)
        .placeholder("https://www.google.com/imghp")
        .leading_icon(&ic::HOME)
        .leading_icon_size(13.0)
        .on_edit(|s: &mut AppState| &mut s.browser_home_edit)
        .on_blur(|s: &mut AppState, _| s.apply_browser_home_url())
        .on_submit(|s: &mut AppState, _| s.apply_browser_home_url())
        .build(k)
        .key("br-home-url-input");

    col()
        .w_full()
        .gap(12.0)
        .child(settings_section(
            p,
            "browser-privacy-sec",
            "Browsing",
            [
                switch_row(
                    p,
                    "br-adblock-row",
                    Some(&ic::SHIELD),
                    "Block ads & trackers",
                    s.config.browser_adblock,
                    |s| s.set_browser_adblock(!s.config.browser_adblock),
                ),
                switch_row(
                    p,
                    "br-popups-row",
                    Some(&ic::EXTERNAL_LINK),
                    "Block popups",
                    s.config.browser_block_popups,
                    |s| s.set_browser_block_popups(!s.config.browser_block_popups),
                ),
                switch_row(
                    p,
                    "br-bookmarks-row",
                    Some(&ic::BOOKMARK),
                    "Show bookmarks bar",
                    s.config.show_bookmarks_bar,
                    |s| s.set_show_bookmarks_bar(!s.config.show_bookmarks_bar),
                ),
                switch_row(
                    p,
                    "br-mute-row",
                    Some(&ic::VOLUME_X),
                    "Mute audio",
                    s.config.browser_mute,
                    |s| s.set_browser_mute(!s.config.browser_mute),
                ),
                setting_row(
                    p,
                    "br-zoom-row",
                    Some(&ic::ZOOM_IN),
                    "Default zoom",
                    br_zoom_select,
                ),
                setting_row(
                    p,
                    "br-se-row",
                    Some(&ic::SEARCH),
                    "Search engine",
                    se_select,
                ),
                col()
                    .key("br-home-row")
                    .w_full()
                    .px(12.0)
                    .py(8.0)
                    .gap(6.0)
                    .child(text("Home page").font(p.micro()).color(k.c.text_muted))
                    .child(home_input),
                setting_row(
                    p,
                    "br-clear-row",
                    Some(&ic::TRASH_2),
                    "Browsing data",
                    Button::new("Clear")
                        .variant(ButtonVariant::Danger)
                        .control_size(ControlSize::Small)
                        .help("Clear browser history, cookies, and cache")
                        .on_press(|s: &mut AppState| s.clear_browser_data())
                        .build(k)
                        .key("br-clear-data-btn"),
                ),
            ],
        ))
        .child(settings_section(p, "cookies-sec", "Cookie Import", cookie_rows))
        .child(settings_section(
            p,
            "ytdlp-cookies-sec",
            "yt-dlp",
            [setting_row(
                p,
                "ytdlp-cookies-row",
                Some(&ic::DOWNLOAD),
                "Cookies & options moved to yt-dlp",
                open_ytdlp_btn,
            )],
        ))
}

fn tools_pane(s: &AppState, p: Paint, overlays: &mut Vec<El>) -> El {
    let k = p.k;
    use crate::tools::fonts::FontFormat;
    use crate::tools::removebg::BgEngine;
    use crate::tools::updater::ToolId;
    use crate::tools::video_convert::{VideoCodec, VideoFormat, VideoResolution};
    use crate::tools::ytdlp::{YtAudioFormat, YtVideoContainer, YtVideoQuality};

    // Inbuilt binaries section
    let mut tool_rows: Vec<El> = Vec::new();
    for id in ToolId::ALL {
        let info = s.tools_info.iter().find(|t| t.id == id);
        let installed = info.is_some_and(|t| t.installed);
        let meta = match info {
            Some(t) if t.installed => {
                let mut parts = Vec::new();
                if let Some(v) = &t.version {
                    parts.push(v.clone());
                }
                if t.byte_size > 0 {
                    parts.push(format_bytes(t.byte_size));
                }
                if parts.is_empty() {
                    "Installed".to_string()
                } else {
                    parts.join(" · ")
                }
            }
            Some(_) => "Not installed".to_string(),
            None if s.tools_info_loading => "Checking…".to_string(),
            None => "Unknown".to_string(),
        };
        let path_tip = info
            .and_then(|t| t.path.clone())
            .unwrap_or_else(|| cache::shared_bin_dir().to_string_lossy().to_string());
        let action = if id.can_update() {
            Button::new(if installed { "Update" } else { "Install" })
                .variant(if installed {
                    ButtonVariant::Neutral
                } else {
                    ButtonVariant::Contrast
                })
                .control_size(ControlSize::Small)
                .help(if installed {
                    format!("Update {}: check for a newer release and update it", id.name())
                } else {
                    format!("Install {}: download and set up this tool automatically", id.name())
                })
                .disabled(s.tool_update_dialog.as_ref().is_some_and(|d| d.busy))
                .on_press(move |s: &mut AppState| s.start_tool_update(id))
                .build(k)
                .key(format!("tool-upd-{}", id.key()))
        } else {
            text(id.update_action_label())
                .font(p.micro())
                .color(k.c.text_faint)
        };
        tool_rows.push(
            row()
                .key(format!("tool-row-{}", id.key()))
                .w_full()
                .px(12.0)
                .py(8.0)
                .gap(10.0)
                .center_y()
                .justify_between()
                .help(path_tip)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(id.name()).font(p.label()).color(k.c.text_base))
                        .child(
                            text(meta)
                                .font(k.ty.mono)
                                .color(if installed {
                                    k.c.text_muted
                                } else {
                                    k.c.warning.icon
                                })
                                .clip_x(),
                        ),
                )
                .child(action),
        );
    }

    tool_rows.push(setting_row(
        p,
        "tools-bin-row",
        Some(&ic::FOLDER),
        "Tools folder",
        row()
            .gap(6.0)
            .center_y()
            .child(
                IconButton::new(&ic::REFRESH_CW)
                    .label("Rescan")
                    .help("Rescan tools: refresh installed tool versions and paths")
                    .variant(IconButtonVariant::Ghost)
                    .control_size(ControlSize::Small)
                    .disabled(s.tools_info_loading)
                    .on_press(|s: &mut AppState| s.refresh_tools_info())
                    .build(k)
                    .key("tools-rescan-btn"),
            )
            .child(
                IconButton::new(&ic::FOLDER)
                    .label("Open tools folder")
                    .help("Open tools folder: open the managed tools directory in Explorer")
                    .variant(IconButtonVariant::Ghost)
                    .control_size(ControlSize::Small)
                    .on_press(|s: &mut AppState| {
                        let dir = cache::shared_bin_dir();
                        if let Err(e) = cache::open_folder_sync(&dir) {
                            s.show_toast(e, true);
                        }
                    })
                    .build(k)
                    .key("tools-open-bin-btn"),
            ),
    ));

    // Fonts preferences (TTF / WOFF2 selector moved here from Fonts tool!)
    let font_fmt_cur = if s.config.font_default_format == "woff2" {
        "WOFF2"
    } else {
        "TTF"
    };
    let font_fmt_sel = Select::new("tools-font-fmt-select", &["TTF", "WOFF2"])
        .label("Font format")
        .appearance(SelectAppearance::Inline)
        .current(Some(font_fmt_cur))
        .open(s.is_overlay_open("tools-font-fmt-select"))
        .on_toggle(|s: &mut AppState| s.toggle_overlay("tools-font-fmt-select"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .on_choose(|s: &mut AppState, v, _| {
            s.set_font_default_format(if v == "WOFF2" {
                FontFormat::Woff2
            } else {
                FontFormat::Ttf
            });
            s.open_overlay = None;
        })
        .build(k, overlays);

    // yt-dlp preferences
    let afmt_labels: Vec<&'static str> = YtAudioFormat::ALL.iter().map(|f| f.label()).collect();
    let afmt_sel = Select::new("tools-yt-afmt-select", &afmt_labels)
        .label("Default audio format")
        .appearance(SelectAppearance::Inline)
        .current(Some(
            YtAudioFormat::ALL
                .iter()
                .find(|f| f.cli() == s.config.ytdlp_default_audio_format)
                .copied()
                .unwrap_or(YtAudioFormat::Mp3)
                .label(),
        ))
        .open(s.is_overlay_open("tools-yt-afmt-select"))
        .on_toggle(|s: &mut AppState| s.toggle_overlay("tools-yt-afmt-select"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .on_choose(|s: &mut AppState, v, _| {
            if let Some(f) = YtAudioFormat::ALL.iter().copied().find(|f| f.label() == v) {
                s.set_ytdlp_default_audio_format(f);
            }
            s.open_overlay = None;
        })
        .build(k, overlays);

    let vq_labels: Vec<&'static str> = YtVideoQuality::ALL.iter().map(|q| q.label()).collect();
    let vq_sel = Select::new("tools-yt-vq-select", &vq_labels)
        .label("Default video quality")
        .appearance(SelectAppearance::Inline)
        .current(Some(
            YtVideoQuality::ALL
                .iter()
                .find(|q| q.label().eq_ignore_ascii_case(&s.config.ytdlp_default_video_quality))
                .copied()
                .unwrap_or(YtVideoQuality::Best)
                .label(),
        ))
        .open(s.is_overlay_open("tools-yt-vq-select"))
        .on_toggle(|s: &mut AppState| s.toggle_overlay("tools-yt-vq-select"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .on_choose(|s: &mut AppState, v, _| {
            if let Some(q) = YtVideoQuality::ALL.iter().copied().find(|q| q.label() == v) {
                s.set_ytdlp_default_video_quality(q);
            }
            s.open_overlay = None;
        })
        .build(k, overlays);

    let vc_labels: Vec<&'static str> = YtVideoContainer::ALL.iter().map(|c| c.label()).collect();
    let vc_sel = Select::new("tools-yt-vc-select", &vc_labels)
        .label("Default video container")
        .appearance(SelectAppearance::Inline)
        .current(Some(
            YtVideoContainer::ALL
                .iter()
                .find(|c| c.cli() == s.config.ytdlp_default_video_container)
                .copied()
                .unwrap_or(YtVideoContainer::Mp4)
                .label(),
        ))
        .open(s.is_overlay_open("tools-yt-vc-select"))
        .on_toggle(|s: &mut AppState| s.toggle_overlay("tools-yt-vc-select"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .on_choose(|s: &mut AppState, v, _| {
            if let Some(c) = YtVideoContainer::ALL.iter().copied().find(|c| c.label() == v) {
                s.set_ytdlp_default_video_container(c);
            }
            s.open_overlay = None;
        })
        .build(k, overlays);

    // Video Convert preferences
    let cv_fmt_labels: Vec<&'static str> = VideoFormat::ALL.iter().map(|f| f.label()).collect();
    let cv_fmt_sel = Select::new("tools-vc-fmt-select", &cv_fmt_labels)
        .label("Default convert format")
        .appearance(SelectAppearance::Inline)
        .current(Some(
            VideoFormat::ALL
                .iter()
                .find(|f| f.ext() == s.config.vc_default_format)
                .copied()
                .unwrap_or(VideoFormat::Mp4)
                .label(),
        ))
        .open(s.is_overlay_open("tools-vc-fmt-select"))
        .on_toggle(|s: &mut AppState| s.toggle_overlay("tools-vc-fmt-select"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .on_choose(|s: &mut AppState, v, _| {
            if let Some(f) = VideoFormat::ALL.iter().copied().find(|f| f.label() == v) {
                s.set_vc_default_format(f);
            }
            s.open_overlay = None;
        })
        .build(k, overlays);

    let cv_codec_labels: Vec<&'static str> = VideoCodec::ALL.iter().map(|c| c.label()).collect();
    let cv_codec_sel = Select::new("tools-vc-codec-select", &cv_codec_labels)
        .label("Default codec")
        .appearance(SelectAppearance::Inline)
        .current(Some(match s.config.vc_default_codec.as_str() {
            "h265" => "H.265",
            "prores" => "ProRes",
            "copy" => "Copy",
            _ => "H.264",
        }))
        .open(s.is_overlay_open("tools-vc-codec-select"))
        .on_toggle(|s: &mut AppState| s.toggle_overlay("tools-vc-codec-select"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .on_choose(|s: &mut AppState, v, _| {
            s.set_vc_default_codec(VideoCodec::from_label(v));
            s.open_overlay = None;
        })
        .build(k, overlays);

    let cv_res_labels: Vec<&'static str> = VideoResolution::ALL.iter().map(|r| r.label()).collect();
    let cv_res_sel = Select::new("tools-vc-res-select", &cv_res_labels)
        .label("Default resolution")
        .appearance(SelectAppearance::Inline)
        .current(Some(
            VideoResolution::ALL
                .iter()
                .find(|r| r.label().eq_ignore_ascii_case(&s.config.vc_default_resolution))
                .copied()
                .unwrap_or(VideoResolution::Source)
                .label(),
        ))
        .open(s.is_overlay_open("tools-vc-res-select"))
        .on_toggle(|s: &mut AppState| s.toggle_overlay("tools-vc-res-select"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .on_choose(|s: &mut AppState, v, _| {
            s.set_vc_default_resolution(VideoResolution::from_label(v));
            s.open_overlay = None;
        })
        .build(k, overlays);

    // Remove BG preferences
    let rmbg_sel = Select::new("tools-rmbg-engine-select", &["Auto", "AI", "Fast"])
        .label("Default remove background engine")
        .appearance(SelectAppearance::Inline)
        .current(Some(match s.config.rmbg_default_engine.as_str() {
            "ai" => "AI",
            "fast" => "Fast",
            _ => "Auto",
        }))
        .open(s.is_overlay_open("tools-rmbg-engine-select"))
        .on_toggle(|s: &mut AppState| s.toggle_overlay("tools-rmbg-engine-select"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .on_choose(|s: &mut AppState, v, _| {
            let eng = match v {
                "AI" => BgEngine::Ai,
                "Fast" => BgEngine::Fast,
                _ => BgEngine::Auto,
            };
            s.set_rmbg_default_engine(eng);
            s.open_overlay = None;
        })
        .build(k, overlays);

    col()
        .w_full()
        .gap(12.0)
        .child(settings_section(p, "tools-bins-sec", "Inbuilt Tools", tool_rows))
        .child(settings_section(
            p,
            "tools-fonts-sec",
            "Fonts",
            [
                setting_row(
                    p,
                    "tools-font-fmt-row",
                    Some(&ic::TYPE),
                    "Download format",
                    font_fmt_sel,
                ),
                switch_row(
                    p,
                    "tools-font-italic-row",
                    Some(&ic::TYPE),
                    "Include italics by default",
                    s.config.font_include_italic_default,
                    |s| s.set_font_include_italic_default(!s.config.font_include_italic_default),
                ),
            ],
        ))
        .child(settings_section(
            p,
            "tools-yt-sec",
            "Music & Video",
            [
                setting_row(p, "tools-yt-afmt-row", Some(&ic::MUSIC), "Audio format", afmt_sel),
                setting_row(p, "tools-yt-vq-row", Some(&ic::VIDEO), "Video quality", vq_sel),
                setting_row(p, "tools-yt-vc-row", Some(&ic::FILM), "Video container", vc_sel),
            ],
        ))
        .child(settings_section(
            p,
            "tools-vc-sec",
            "Convert",
            [
                setting_row(p, "tools-vc-fmt-row", Some(&ic::ARROW_LEFT_RIGHT), "Format", cv_fmt_sel),
                setting_row(p, "tools-vc-codec-row", Some(&ic::CPU), "Codec", cv_codec_sel),
                setting_row(p, "tools-vc-res-row", Some(&ic::MONITOR), "Resolution", cv_res_sel),
            ],
        ))
        .child(settings_section(
            p,
            "tools-rmbg-sec",
            "Remove BG",
            [setting_row(p, "tools-rmbg-row", Some(&ic::SCISSORS), "Engine", rmbg_sel)],
        ))
        .child(settings_section(
            p,
            "tools-sfx-sec",
            "SFX",
            [switch_row(
                p,
                "tools-sfx-cache-row",
                Some(&ic::VOLUME_2),
                "Auto-cache on play",
                s.config.sfx_auto_cache,
                |s| s.set_sfx_auto_cache(!s.config.sfx_auto_cache),
            )],
        ))
}

pub fn tool_update_dialog_overlay(p: Paint, dlg: &crate::state::ToolUpdateDialog) -> El {
    let k = p.k;
    let pct = (dlg.progress.clamp(0.0, 1.0) * 100.0).round() as i32;
    let fill_flex = dlg.progress.clamp(0.0, 1.0);
    let rem_flex = (1.0 - fill_flex).max(0.0);
    let copied = dlg.copied_at.is_some();

    let bar = row()
        .w_full()
        .h(5.0)
        .radius(2.5)
        .fill(k.c.layer_03)
        .child(
            el().grow(fill_flex)
                .h_full()
                .radius(2.5)
                .fill(if dlg.error.is_some() {
                    k.c.danger.icon
                } else if dlg.done_msg.is_some() || dlg.up_to_date_version.is_some() {
                    k.c.success.icon
                } else {
                    k.c.bg_contrast
                })
                .a11y_hidden(),
        )
        .child(el().grow(rem_flex).h_full().a11y_hidden());

    let log_box = dlg.log_open.then(|| {
        let mut log_col = col()
            .key("tool-upd-log-body")
            .w_full()
            .max_h(160.0)
            .padding(8.0)
            .gap(2.0)
            .radius(k.radius.sm)
            .fill(k.c.layer_01)
            .border(p.hair, k.c.border_muted)
            .scroll(ScrollSpec::default())
            .selection_group(true);
        let skip = dlg.log.len().saturating_sub(200);
        for line in dlg.log.iter().skip(skip) {
            let color = if line.contains("ERROR:") {
                k.c.danger.icon
            } else if line.contains("WARNING:") {
                k.c.warning.icon
            } else if line.starts_with('$') {
                k.c.text_base
            } else {
                k.c.text_muted
            };
            log_col = log_col.child(
                text(line.clone())
                    .font(k.ty.mono)
                    .color(color)
                    .wrap()
                    .selectable(true),
            );
        }
        log_col
    });

    let toggle_log_btn = (!dlg.log.is_empty()).then(|| {
        IconButton::new(&ic::TERMINAL)
            .label(if dlg.log_open { "Hide CLI log" } else { "Show CLI log" })
            .help(if dlg.log_open {
                "Hide CLI log: collapse command output details"
            } else {
                "Show CLI log: expand command output details"
            })
            .variant(IconButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .pressed(dlg.log_open)
            .on_press(|s: &mut AppState| {
                if let Some(d) = s.tool_update_dialog.as_mut() {
                    d.log_open = !d.log_open;
                }
            })
            .build(k)
            .key("tool-upd-toggle-log")
    });

    let copy_btn = (!dlg.log.is_empty()).then(|| {
        IconButton::new(if copied { &ic::CHECK } else { &ic::COPY })
            .label(if copied { "Copied log" } else { "Copy log" })
            .help(if copied {
                "Copied: command output is in your clipboard"
            } else {
                "Copy log: copy command output to clipboard"
            })
            .variant(IconButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .on_press(|s: &mut AppState| s.copy_tool_update_log())
            .build(k)
            .key("tool-upd-copy-btn")
    });

    let retry_btn = (!dlg.busy && dlg.done_msg.is_none() && dlg.up_to_date_version.is_none()).then(|| {
        Button::new("Retry")
            .variant(ButtonVariant::Contrast)
            .icon(&ic::ROTATE_CW)
            .control_size(ControlSize::Small)
            .help("Retry: run the setup or update again")
            .on_press(|s: &mut AppState| s.retry_tool_update())
            .build(k)
            .key("tool-upd-retry-btn")
    });

    let force_btn = (!dlg.busy && dlg.up_to_date_version.is_some()).then(|| {
        Button::new("Update anyway")
            .variant(ButtonVariant::Neutral)
            .icon(&ic::REFRESH_CW)
            .control_size(ControlSize::Small)
            .help("Update anyway: reinstall or update even though the latest version is installed")
            .on_press(|s: &mut AppState| s.force_tool_update())
            .build(k)
            .key("tool-upd-force-btn")
    });

    let primary_btn = if dlg.busy {
        Button::new("Cancel")
            .variant(ButtonVariant::Neutral)
            .control_size(ControlSize::Small)
            .help("Cancel: stop the running setup or update")
            .on_press(|s: &mut AppState| s.cancel_tool_update())
            .build(k)
            .key("tool-upd-cancel-btn")
    } else {
        Button::new("Close")
            .variant(if dlg.done_msg.is_some() || dlg.up_to_date_version.is_some() {
                ButtonVariant::Contrast
            } else {
                ButtonVariant::Neutral
            })
            .control_size(ControlSize::Small)
            .help("Close: dismiss this setup dialog")
            .on_press(|s: &mut AppState| s.close_tool_update_dialog())
            .build(k)
            .key("tool-upd-close-btn")
    };

    let card = col()
        .key("tool-update-card")
        .w_full()
        .max_w(460.0)
        .padding(16.0)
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
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .children(dlg.busy.then(|| rune_kit::Spinner::new().size(13.0).build(k)))
                        .child(
                            text(format!("{} setup", dlg.tool_id.name()))
                                .font(p.label())
                                .color(k.c.text_base),
                        ),
                )
                .child(text(format!("{pct}%")).font(k.ty.mono).color(k.c.text_muted)),
        )
        .child(bar)
        .child(
            col()
                .w_full()
                .gap(2.0)
                .child(text(dlg.step.clone()).font(p.caption()).color(k.c.text_base))
                .child(
                    text(dlg.detail.clone())
                        .font(k.ty.mono)
                        .color(k.c.text_muted)
                        .max_lines(2)
                        .selectable(true),
                ),
        )
        .children(dlg.done_msg.as_ref().map(|m| {
            text(m.clone())
                .font(p.caption())
                .color(k.c.success.icon)
                .wrap()
                .selectable(true)
        }))
        .children(dlg.up_to_date_version.as_ref().map(|ver| {
            row()
                .w_full()
                .gap(6.0)
                .center_y()
                .child(icon_glyph(&ic::CHECK, 13.0, k.c.success.icon))
                .child(
                    text(format!("Already on the latest version ({ver})."))
                        .font(p.caption())
                        .color(k.c.success.icon)
                        .wrap()
                        .selectable(true),
                )
        }))
        .children(dlg.error.as_ref().map(|e| {
            text(e.clone())
                .font(p.caption())
                .color(k.c.danger.icon)
                .wrap()
                .selectable(true)
        }))
        .children(log_box)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .gap(6.0)
                .child(
                    row()
                        .gap(4.0)
                        .center_y()
                        .children(toggle_log_btn)
                        .children(copy_btn),
                )
                .child(
                    row()
                        .gap(6.0)
                        .center_y()
                        .children(retry_btn)
                        .children(force_btn)
                        .child(primary_btn),
                ),
        );

    crate::ui::components::modal_backdrop("tool-update", card, |s| s.close_tool_update_dialog())
}

fn storage_pane(s: &AppState, p: Paint, overlays: &mut Vec<El>) -> El {
    let k = p.k;
    let total_files = s.cache_stats_images.file_count + s.cache_stats_gifs.file_count;
    let total_bytes = s.cache_stats_images.total_bytes + s.cache_stats_gifs.total_bytes;

    let cache_options: Vec<&'static str> = config::MAX_CACHE_PRESETS.iter().map(|(_, l)| *l).collect();
    let cache_current = config::max_cache_label(s.config.max_cache_mb);
    let max_cache_select = Select::new("max-cache-select", &cache_options)
        .label("Max cache size")
        .appearance(SelectAppearance::Inline)
        .current(Some(cache_current))
        .open(s.is_overlay_open("max-cache-select"))
        .on_toggle(|s: &mut AppState| s.toggle_overlay("max-cache-select"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .on_choose(|s: &mut AppState, v, _| {
            s.set_max_cache_mb(config::parse_max_cache_mb(v));
            s.open_overlay = None;
        })
        .build(k, overlays);

    // Autosaving storage root input: actual default path pre-filled inside the box, folder icon, no Apply button.
    let root_input = TextInput::new(&s.override_root_edit)
        .width(None)
        .label("Storage root")
        .leading_icon(&ic::FOLDER)
        .leading_icon_size(14.0)
        .on_edit(|s: &mut AppState| &mut s.override_root_edit)
        .on_change(|s: &mut AppState, _| s.apply_override_root_autosave())
        .on_blur(|s: &mut AppState, _| s.apply_override_root_autosave())
        .on_submit(|s: &mut AppState, _| s.apply_override_root_autosave())
        .build(k)
        .key("storage-root-input");

    let root_section = col()
        .key("storage-root-card")
        .w_full()
        .gap(6.0)
        .child(text("Storage root").font(p.micro()).color(k.c.text_muted))
        .child(root_input);

    let items_word = if total_files == 1 { "item" } else { "items" };
    let bridge_btn = Button::new(if s.bridge_installed { "Reinstall" } else { "Install" })
        .variant(if s.bridge_installed {
            ButtonVariant::Neutral
        } else {
            ButtonVariant::Contrast
        })
        .control_size(ControlSize::Small)
        .help("Auto-install PPSidecar CEP Bridge into Premiere Pro")
        .on_press(|s: &mut AppState| s.install_premiere_bridge())
        .build(k)
        .key("bridge-install-btn");
    let bridge_ext_label = if s.bridge_installed {
        match &s.bridge_version {
            Some(v) => format!("Premiere Bridge Extension (v{v})"),
            None => "Premiere Bridge Extension".to_string(),
        }
    } else {
        "Premiere Bridge Extension".to_string()
    };

    col()
        .w_full()
        .gap(12.0)
        .child(root_section)
        .child(settings_section(
            p,
            "storage-cache-card",
            "Cache",
            [
                setting_row(
                    p,
                    "cache-summary",
                    Some(&ic::HARD_DRIVE),
                    "Cached media",
                    Badge::new(format!(
                        "{total_files} {items_word}, {}",
                        format_bytes(total_bytes)
                    ))
                    .variant(BadgeVariant::Subtle)
                    .build(k),
                ),
                setting_row(
                    p,
                    "cache-limit-row",
                    Some(&ic::SLIDERS_HORIZONTAL),
                    "Max cache",
                    max_cache_select,
                ),
                setting_row(
                    p,
                    "cache-actions-row",
                    Some(&ic::FOLDER),
                    "Files",
                    row()
                        .gap(6.0)
                        .child(
                            Button::new("Open")
                                .variant(ButtonVariant::Neutral)
                                .icon(&ic::FOLDER)
                                .control_size(ControlSize::Small)
                                .help("Open cache directory in Explorer")
                                .on_press(|s: &mut AppState| {
                                    let dir = cache::app_data_root(s.config.override_root_opt());
                                    if let Err(e) = cache::open_folder_sync(&dir) {
                                        s.show_toast(e, true);
                                    }
                                })
                                .build(k)
                                .key("cache-open-btn"),
                        )
                        .child(
                            Button::new("Clear")
                                .variant(ButtonVariant::Danger)
                                .icon(&ic::TRASH_2)
                                .control_size(ControlSize::Small)
                                .help("Delete all cached images and GIFs")
                                .on_press(|s: &mut AppState| s.clear_all_caches())
                                .build(k)
                                .key("cache-clear-btn"),
                        ),
                ),
            ],
        ))
        .child(settings_section(
            p,
            "storage-bridge-card",
            "Bridge Extensions",
            [
                switch_row(
                    p,
                    "br-autoimport-set-st",
                    Some(&ic::CLOUD_UPLOAD),
                    "Queue downloads",
                    s.config.browser_auto_import,
                    |s| s.set_browser_auto_import(!s.config.browser_auto_import),
                ),
                setting_row(
                    p,
                    "br-bridge-row",
                    Some(&ic::PUZZLE),
                    bridge_ext_label.as_str(),
                    bridge_btn,
                ),
            ],
        ))
}

fn about_pane(s: &AppState, p: Paint) -> El {
    let k = p.k;
    let title_style = rune::TextStyle::new(20.0, 700.0).lh(26.0).tracking(-0.02);

    let update_btn = Button::new(if s.update_checking {
        "Checking…"
    } else if s.update_available.is_some() {
        "Install update"
    } else {
        "Check for updates"
    })
    .variant(if s.update_available.is_some() {
        ButtonVariant::Contrast
    } else {
        ButtonVariant::Neutral
    })
    .icon(&ic::REFRESH_CW)
    .control_size(ControlSize::Small)
    .help("Check for updates: check GitHub for a newer version of PPSidecar")
    .disabled(s.update_checking || s.update_downloading)
    .on_press(|s: &mut AppState| {
        if s.update_available.is_some() {
            s.install_available_update();
        } else {
            s.check_for_updates(true);
        }
    })
    .build(k)
    .key("about-update-btn");

    let view_source = row()
        .key("about-source-link")
        .role("link")
        .label("View Source on GitHub")
        .help("Open https://github.com/theonlyasdk/PPSidecar")
        .focusable(true)
        .cursor(Cursor::Pointer)
        .h(26.0)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .radius(k.radius.sm)
        .hover(k.c.hover)
        .press(k.c.pressed)
        .on_press(|s: &mut AppState| {
            if let Err(e) = crate::platform::win32::open_external_url(
                "https://github.com/theonlyasdk/PPSidecar",
            ) {
                s.show_toast(e, true);
            }
        })
        .child(icon_glyph(&ic::CODE_XML, 14.0, k.c.icon_muted))
        .child(text("View Source").font(p.label()).color(k.c.text_base).a11y_hidden());

    let author_link = col()
        .key("about-author-link")
        .role("link")
        .label("theonlyasdk on GitHub")
        .help("Open https://github.com/theonlyasdk")
        .focusable(true)
        .cursor(Cursor::Pointer)
        .px(4.0)
        .py(2.0)
        .center()
        .radius(k.radius.sm)
        .hover(k.c.hover)
        .on_press(|s: &mut AppState| {
            if let Err(e) =
                crate::platform::win32::open_external_url("https://github.com/theonlyasdk")
            {
                s.show_toast(e, true);
            }
        })
        .child(text("theonlyasdk").font(p.caption()).color(k.c.text_muted).a11y_hidden())
        .child(el().w_full().h(p.hair).fill(k.c.text_muted).a11y_hidden());

    col()
        .key("about-view")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .pb(16.0)
        .child(el().grow(1.0))
        .child(
            col()
                .items_center()
                .gap(8.0)
                .px(20.0)
                .child(icon_glyph(&ic::PPSIDECAR_LOGO, 38.0, k.c.text_base))
                .child(
                    text("PPSidecar")
                        .font(title_style)
                        .color(k.c.text_base),
                )
                .child(
                    col()
                        .items_center()
                        .gap(2.0)
                        .child(
                            text("A fast, lightweight sidecar for Adobe Premiere Pro")
                                .font(p.ui())
                                .color(k.c.text_muted),
                        )
                        .child(
                            text("for finding images, GIFs, and quick web imports.")
                                .font(p.ui())
                                .color(k.c.text_muted),
                        ),
                )
                .child(
                    text(format!("v{} · MIT License", env!("CARGO_PKG_VERSION")))
                        .font(p.micro())
                        .color(k.c.text_faint),
                )
                .child(el().h(6.0))
                .child(update_btn),
        )
        .child(el().grow(1.0))
        .child(
            col()
                .items_center()
                .gap(4.0)
                .child(view_source)
                .child(author_link),
        )
}

fn search_results_pane(s: &AppState, p: Paint, q: &str, overlays: &mut Vec<El>) -> El {
    let mut sections = Vec::new();
    let matches = |terms: &[&str]| terms.iter().any(|t| t.to_lowercase().contains(q));

    // Appearance
    if matches(&["zoom", "scale", "appearance", "ui size", "bento", "cards", "media view", "grid", "masonry", "tab bar", "bottom", "top", "sidebar", "left", "right"]) {
        sections.push(settings_section(
            p,
            "sr-appearance",
            "Appearance",
            [
                setting_row(p, "sr-zoom", Some(&ic::ZOOM_IN), "Zoom", zoom_select(s, p, overlays)),
                setting_row(
                    p,
                    "sr-media-view",
                    Some(&ic::LAYOUT_GRID),
                    "Media view",
                    media_view_select(s, p, overlays),
                ),
                setting_row(
                    p,
                    "sr-tab-bar-pos",
                    Some(&ic::PANEL_TOP),
                    "Tab bar position",
                    tab_bar_pos_select(s, p, overlays),
                ),
                setting_row(
                    p,
                    "sr-sidebar-pos",
                    Some(&ic::PANEL_LEFT),
                    "Sidebar position",
                    sidebar_pos_select(s, p, overlays),
                ),
            ],
        ));
    }

    // Favourites bar (per-row match)
    let mut pinned_rows = Vec::new();
    if matches(&["favourites bar", "favorites bar", "pinned bar", "display", "icon only", "text only", "visibility"]) {
        pinned_rows.push(setting_row(
            p,
            "sr-fav-display",
            Some(&ic::EYE),
            "Display",
            favourites_display_select(s, p, overlays),
        ));
    }
    for tab in PinnedTab::ALL {
        if matches(&["favourites bar", "favorites bar", "pinned bar", "tab", tab.label()]) {
            let sw = Switch::new(s.config.is_tab_pinned(tab))
                .web()
                .key(format!("sr-pin-sw-{}", tab.key_suffix()))
                .label(tab.label())
                .hide_label()
                .on_toggle(move |s: &mut AppState| s.toggle_pinned_tab(tab))
                .build(p.k);
            pinned_rows.push(setting_row(
                p,
                &format!("sr-pin-{}", tab.key_suffix()),
                Some(&ic::PIN),
                tab.label(),
                sw,
            ));
        }
    }
    if !pinned_rows.is_empty() {
        sections.push(settings_section(p, "sr-pinned", "Favourites bar", pinned_rows));
    }

    // Window (per-row match)
    let mut window_rows = Vec::new();
    if matches(&["show menu button", "menu", "hamburger", "window"]) {
        window_rows.push(switch_row(
            p,
            "sr-win-menu",
            Some(&ic::MENU),
            "Show menu button",
            s.config.show_menu_button,
            |s| s.set_show_menu_button(!s.config.show_menu_button),
        ));
    }
    if matches(&["always on top", "pin window", "top", "window"]) {
        window_rows.push(switch_row(
            p,
            "sr-win-pin",
            Some(&ic::PIN),
            "Always on top",
            s.config.always_on_top,
            |s| s.set_pinned(!s.config.always_on_top),
        ));
    }
    if matches(&["follow premiere focus", "auto hide", "premiere", "window"]) {
        window_rows.push(switch_row(
            p,
            "sr-win-autohide",
            Some(&ic::EYE),
            "Follow Premiere focus",
            s.config.auto_hide_premiere,
            |s| s.set_auto_hide_premiere(!s.config.auto_hide_premiere),
        ));
    }
    if matches(&["hide to tray", "tray", "close", "window"]) {
        window_rows.push(switch_row(
            p,
            "sr-win-tray",
            Some(&ic::EYE_OFF),
            "Hide to tray",
            s.config.hide_to_tray,
            |s| s.set_hide_to_tray(!s.config.hide_to_tray),
        ));
    }
    if matches(&["open at startup", "startup", "boot", "window"]) {
        window_rows.push(switch_row(
            p,
            "sr-win-startup",
            Some(&ic::ROTATE_CW),
            "Open at startup",
            s.run_at_startup,
            |s| s.toggle_run_at_startup(),
        ));
    }
    if !window_rows.is_empty() {
        sections.push(settings_section(p, "sr-window", "Window", window_rows));
    }

    // Docking (always searchable)
    {
        let mut dock_rows = Vec::new();
        if matches(&["dock position", "docking", "top", "left", "bottom", "right", "stay docked", "pin"]) {
            dock_rows.push(setting_row(
                p,
                "sr-dock-pos",
                Some(&ic::PANEL_RIGHT_CLOSE),
                "Dock position",
                dock_select(s, p, overlays),
            ));
            dock_rows.push(switch_row(
                p,
                "sr-dock-stay",
                Some(&ic::PIN),
                "Stay docked",
                s.config.dock_mode != DockMode::Off || s.config.dock_pinned,
                |s| s.toggle_dock(),
            ));
        }
        if matches(&["auto-collapse", "autocollapse", "collapse", "docking"]) {
            dock_rows.push(switch_row(
                p,
                "sr-dock-collapse",
                Some(&ic::PANEL_LEFT_CLOSE),
                "Auto-collapse",
                s.config.auto_collapse,
                |s| s.set_auto_collapse(!s.config.auto_collapse),
            ));
        }
        if !dock_rows.is_empty() {
            sections.push(settings_section(p, "sr-docking", "Docking", dock_rows));
        }
    }

    if matches(&["target", "app", "apps", "exe", "blender", "premiere", "after effects", "resolve", "auto-dock", "sidebar"]) {
        sections.push(crate::ui::settings_apps::pane(s, p, overlays));
    }

    if matches(&["shortcut", "shortcuts", "hotkey", "keybind", "binding", "ctrl", "shift", "alt", "dock"]) {
        sections.push(crate::ui::settings_shortcuts::pane(s, p, overlays));
    }

    // Media Sources (per-row match across all 19 registered providers + custom web pages)
    let mut source_rows = Vec::new();
    for def in providers::PROVIDER_DEFS {
        if matches(&[def.id, def.label, "sources", "providers", "media", "api key"]) {
            source_rows.push(provider_row(s, p, def.id, def.label, def.requires_key));
        }
    }
    if !source_rows.is_empty() {
        sections.push(settings_section(p, "sr-sources", "Media Providers", source_rows));
    }
    if matches(&["custom", "url", "webpage", "web page", "link", "scrape", "login", "depth", "cooldown", "pause"]) {
        sections.push(custom_pages_section(s, p));
    }

    // Browser Cookie Import
    if matches(&["cookie", "browser", "zoom", "search engine", "home", "bookmark", "popup", "mute", "clear"]) {
        sections.push(browser_pane(s, p, overlays));
    }

    // Dedicated yt-dlp section
    if matches(&["yt-dlp", "ytdlp", "youtube", "music", "video", "cookie", "cookies.txt", "chrome", "firefox", "brave", "edge", "opera", "waterfox", "librewolf", "floorp", "zen", "mullvad", "tor", "vivaldi", "arc", "dia", "comet", "cromite", "thorium", "helium", "supermium", "yandex", "proxy", "subtitle", "sponsorblock", "deno", "ipv4", "playlist", "chapter"]) {
        sections.push(crate::ui::settings_ytdlp::pane(s, p, overlays));
    }

    // Tools & preferences
    if matches(&["tools", "update", "ffmpeg", "ffprobe", "deno", "rembg", "python", "yt-dlp", "ytdlp", "font", "ttf", "woff2", "italic", "audio", "video", "convert", "codec", "resolution", "remove bg", "engine", "sfx"]) {
        sections.push(tools_pane(s, p, overlays));
    }

    // Storage & Cache (per-row match)
    if matches(&["storage", "root", "folder", "path"]) {
        let root_input = TextInput::new(&s.override_root_edit)
            .width(None)
            .label("Storage root")
            .leading_icon(&ic::FOLDER)
            .leading_icon_size(14.0)
            .on_edit(|s: &mut AppState| &mut s.override_root_edit)
            .on_change(|s: &mut AppState, _| s.apply_override_root_autosave())
            .on_blur(|s: &mut AppState, _| s.apply_override_root_autosave())
            .on_submit(|s: &mut AppState, _| s.apply_override_root_autosave())
            .build(p.k)
            .key("sr-storage-root-input");
        sections.push(
            col()
                .key("sr-storage-root")
                .w_full()
                .gap(6.0)
                .child(text("Storage root").font(p.micro()).color(p.k.c.text_muted))
                .child(root_input),
        );
    }
    if matches(&["cache", "max cache", "clear", "limit", "storage", "disk"]) {
        let total_files = s.cache_stats_images.file_count + s.cache_stats_gifs.file_count;
        let total_bytes = s.cache_stats_images.total_bytes + s.cache_stats_gifs.total_bytes;
        let items_word = if total_files == 1 { "item" } else { "items" };
        let cache_options: Vec<&'static str> = config::MAX_CACHE_PRESETS.iter().map(|(_, l)| *l).collect();
        let max_cache_select = Select::new("sr-max-cache-select", &cache_options)
            .label("Max cache size")
            .appearance(SelectAppearance::Inline)
            .current(Some(config::max_cache_label(s.config.max_cache_mb)))
            .open(s.is_overlay_open("sr-max-cache-select"))
            .on_toggle(|s: &mut AppState| s.toggle_overlay("sr-max-cache-select"))
            .on_close(|s: &mut AppState| s.open_overlay = None)
            .on_choose(|s: &mut AppState, v, _| {
                s.set_max_cache_mb(config::parse_max_cache_mb(v));
                s.open_overlay = None;
            })
            .build(p.k, overlays);
        sections.push(settings_section(
            p,
            "sr-cache",
            "Cache",
            [
                setting_row(
                    p,
                    "sr-cache-summary",
                    Some(&ic::HARD_DRIVE),
                    "Cached media",
                    Badge::new(format!("{total_files} {items_word}, {}", format_bytes(total_bytes)))
                        .variant(BadgeVariant::Subtle)
                        .build(p.k),
                ),
                setting_row(
                    p,
                    "sr-cache-limit",
                    Some(&ic::SLIDERS_HORIZONTAL),
                    "Max cache",
                    max_cache_select,
                ),
            ],
        ));
    }
    if matches(&["bridge", "extension", "queue downloads", "install", "premiere"]) {
        let bridge_btn = Button::new(if s.bridge_installed { "Reinstall" } else { "Install" })
            .variant(if s.bridge_installed { ButtonVariant::Neutral } else { ButtonVariant::Contrast })
            .control_size(ControlSize::Small)
            .help("Auto-install PPSidecar CEP Bridge into Premiere Pro")
            .on_press(|s: &mut AppState| s.install_premiere_bridge())
            .build(p.k)
            .key("sr-bridge-install-btn");
        sections.push(settings_section(
            p,
            "sr-bridge",
            "Bridge Extensions",
            [
                switch_row(
                    p,
                    "sr-br-autoimport",
                    Some(&ic::CLOUD_UPLOAD),
                    "Queue downloads",
                    s.config.browser_auto_import,
                    |s| s.set_browser_auto_import(!s.config.browser_auto_import),
                ),
                setting_row(
                    p,
                    "sr-br-bridge",
                    Some(&ic::PUZZLE),
                    "Premiere Bridge Extension",
                    bridge_btn,
                ),
            ],
        ));
    }

    if matches(&["about", "version", "source", "license", "asdk", "author", "github"]) {
        sections.push(about_pane(s, p));
    }

    if sections.is_empty() {
        return text("No matching settings")
            .font(p.caption())
            .color(p.k.c.text_muted);
    }

    let mut out = col().w_full().gap(12.0);
    for sec in sections {
        out = out.child(sec);
    }
    out
}
