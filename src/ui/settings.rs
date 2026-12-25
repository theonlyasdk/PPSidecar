use crate::cache;
use crate::config::{self, DockMode, PinnedTab, UI_SCALE_PRESETS};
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
            SettingsTab::Sources => sources_pane(s, p),
            SettingsTab::Browser => browser_pane(s, p, overlays),
            SettingsTab::Storage => storage_pane(s, p, overlays),
            SettingsTab::About => about_pane(s, p),
        }
    } else {
        search_results_pane(s, p, &q, overlays)
    };

    let tab_bar = (!wide).then(|| {
        let idx = match tab {
            SettingsTab::General => 0,
            SettingsTab::Sources => 1,
            SettingsTab::Browser => 2,
            SettingsTab::Storage => 3,
            SettingsTab::About => 4,
        };
        SegmentedControl::new(&["General", "Sources", "Browser", "Storage", "About"], Some(idx))
            .key("settings-tabs")
            .label("Settings section")
            .as_tabs()
            .width(None)
            .flat()
            .on_pick(|s: &mut AppState, i, tx: &mut Tx| {
                let target = match i {
                    1 => SettingsTab::Sources,
                    2 => SettingsTab::Browser,
                    3 => SettingsTab::Storage,
                    4 => SettingsTab::About,
                    _ => SettingsTab::General,
                };
                s.navigate(Route::Settings(target), tx);
            })
            .build(k)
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
            .w(5.0)
            .h_full()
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
            })
            .child(
                el().w(p.hair)
                    .h_full()
                    .fill(k.c.border_muted)
                    .a11y_hidden(),
            );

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
    let items: [(&str, &Icon, &str, SettingsTab); 5] = [
        ("stab-general", &ic::SLIDERS_HORIZONTAL, "General", SettingsTab::General),
        ("stab-sources", &ic::CPU, "Sources", SettingsTab::Sources),
        ("stab-browser", &ic::GLOBE, "Browser", SettingsTab::Browser),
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

fn dock_select(s: &AppState, p: Paint, overlays: &mut Vec<El>) -> El {
    let options = [
        DockMode::Off.label(),
        DockMode::Left.label(),
        DockMode::Right.label(),
    ];
    Select::new("dock-select", &options)
        .label("Dock position")
        .appearance(SelectAppearance::Inline)
        .current(Some(s.config.dock_mode.label()))
        .open(s.is_overlay_open("dock-select"))
        .on_toggle(|s: &mut AppState| s.toggle_overlay("dock-select"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .on_choose(|s: &mut AppState, v, _| {
            let mode = match v {
                "Left" => DockMode::Left,
                "Right" => DockMode::Right,
                _ => DockMode::Off,
            };
            s.set_dock_mode(mode);
            s.open_overlay = None;
        })
        .build(p.k, overlays)
}

fn hotkey_select(s: &AppState, p: Paint, overlays: &mut Vec<El>) -> El {
    let options: Vec<&'static str> = config::HOTKEY_PRESETS.iter().map(|(_, l)| *l).collect();
    let current = config::hotkey_label(&s.config.global_hotkey);
    Select::new("hotkey-select", &options)
        .label("Toggle shortcut")
        .appearance(SelectAppearance::Inline)
        .current(Some(current))
        .open(s.is_overlay_open("hotkey-select"))
        .on_toggle(|s: &mut AppState| s.toggle_overlay("hotkey-select"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .on_choose(|s: &mut AppState, v, _| {
            let chord = config::hotkey_chord(v);
            s.set_global_hotkey(chord);
            s.open_overlay = None;
        })
        .build(p.k, overlays)
}

fn general_pane(s: &AppState, p: Paint, overlays: &mut Vec<El>) -> El {
    let pinned_rows: Vec<El> = PinnedTab::ALL
        .into_iter()
        .map(|tab| {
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
                PinnedTab::Settings => &ic::SETTINGS,
            };
            setting_row(p, &format!("pin-row-{}", tab.key_suffix()), Some(ic_ref), tab.label(), sw)
        })
        .collect();

    let mut root = col()
        .w_full()
        .gap(12.0)
        .child(settings_section(
            p,
            "appearance-sec",
            "Appearance",
            [setting_row(
                p,
                "zoom-row",
                Some(&ic::ZOOM_IN),
                "Zoom",
                zoom_select(s, p, overlays),
            )],
        ))
        .child(settings_section(p, "pinned-sec", "Pinned bar", pinned_rows))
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
                    "Follow Premiere focus",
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
                    Some(&ic::COMMAND),
                    "Toggle shortcut",
                    hotkey_select(s, p, overlays),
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

    // Docking is enabled & shown only while Adobe Premiere Pro is running.
    if s.premiere_open {
        root = root.child(settings_section(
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
                    "dock-autocollapse",
                    Some(&ic::PANEL_LEFT_CLOSE),
                    "Auto-collapse",
                    s.config.auto_collapse,
                    |s| s.set_auto_collapse(!s.config.auto_collapse),
                ),
            ],
        ));
    }

    root
}

fn sources_pane(s: &AppState, p: Paint) -> El {
    let providers = [
        ("bing", &ic::SEARCH, "Bing"),
        ("openverse", &ic::IMAGE, "Openverse"),
        ("wikimedia", &ic::GLOBE, "Wikimedia"),
        ("tenor", &ic::FILM, "Tenor"),
        ("giphy", &ic::SPARKLES, "Giphy"),
    ];

    settings_section(
        p,
        "sources-card",
        "Media Providers",
        providers.into_iter().map(|(id, ic_ref, label)| {
            let enabled = s.config.is_provider_enabled(id);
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
                .build(p.k);
            setting_row(p, &format!("src-toggle-{id}"), Some(ic_ref), label, sw)
        }),
    )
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

    col()
        .w_full()
        .gap(12.0)
        .child(settings_section(
            p,
            "browser-privacy-sec",
            "Browsing",
            [switch_row(
                p,
                "br-adblock-row",
                Some(&ic::SHIELD),
                "Block ads & trackers",
                s.config.browser_adblock,
                |s| s.set_browser_adblock(!s.config.browser_adblock),
            )],
        ))
        .child(settings_section(p, "cookies-sec", "Cookie Import", cookie_rows))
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

    let root_row = row()
        .key("storage-root-row")
        .w_full()
        .padding(10.0)
        .center_y()
        .child(el().grow(1.0).min_w(0.0).child(root_input));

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

    col()
        .w_full()
        .gap(12.0)
        .child(settings_section(p, "storage-root-card", "Storage root", [root_row]))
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
                    Badge::new(format!("{total_files} · {}", format_bytes(total_bytes)))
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
            "Premiere Bridge",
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
                    if s.bridge_installed {
                        match &s.bridge_version {
                            Some(v) => format!("Extension (v{v})"),
                            None => "Extension (installed)".to_string(),
                        }
                    } else {
                        "Extension".to_string()
                    }
                    .as_str(),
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
    if matches(&["zoom", "scale", "appearance", "ui size"]) {
        sections.push(settings_section(
            p,
            "sr-appearance",
            "Appearance",
            [setting_row(p, "sr-zoom", Some(&ic::ZOOM_IN), "Zoom", zoom_select(s, p, overlays))],
        ));
    }

    // Pinned bar (per-row match)
    let mut pinned_rows = Vec::new();
    for tab in PinnedTab::ALL {
        if matches(&["pinned bar", "tab", tab.label()]) {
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
        sections.push(settings_section(p, "sr-pinned", "Pinned bar", pinned_rows));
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

    // Docking (only when Premiere is open)
    if s.premiere_open {
        let mut dock_rows = Vec::new();
        if matches(&["dock position", "docking", "left", "right", "premiere"]) {
            dock_rows.push(setting_row(
                p,
                "sr-dock-pos",
                Some(&ic::PANEL_RIGHT_CLOSE),
                "Dock position",
                dock_select(s, p, overlays),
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

    // Media Sources (per-row match)
    let mut source_rows = Vec::new();
    for (id, ic_ref, label) in [
        ("bing", &ic::SEARCH, "Bing"),
        ("openverse", &ic::IMAGE, "Openverse"),
        ("wikimedia", &ic::GLOBE, "Wikimedia"),
        ("tenor", &ic::FILM, "Tenor"),
        ("giphy", &ic::SPARKLES, "Giphy"),
    ] {
        if matches(&[id, label, "sources", "providers", "media"]) {
            let enabled = s.config.is_provider_enabled(id);
            let id_owned = id.to_string();
            let sw = Switch::new(enabled)
                .web()
                .key(format!("sr-src-sw-{id}"))
                .label(label)
                .hide_label()
                .on_toggle(move |s: &mut AppState| {
                    let next = !s.config.is_provider_enabled(&id_owned);
                    s.config.enabled_providers.insert(id_owned.clone(), next);
                    s.save_config();
                })
                .build(p.k);
            source_rows.push(setting_row(
                p,
                &format!("sr-src-{id}"),
                Some(ic_ref),
                label,
                sw,
            ));
        }
    }
    if !source_rows.is_empty() {
        sections.push(settings_section(p, "sr-sources", "Media Providers", source_rows));
    }

    // Browser Cookie Import
    if matches(&["cookie", "browser", "chrome", "firefox", "cromite", "waterfox", "brave", "edge", "import", "cookies.txt"]) {
        sections.push(browser_pane(s, p, overlays));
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
        sections.push(settings_section(
            p,
            "sr-storage-root",
            "Storage root",
            [row().w_full().padding(10.0).center_y().child(el().grow(1.0).min_w(0.0).child(root_input))],
        ));
    }
    if matches(&["cache", "max cache", "clear", "limit", "storage", "disk"]) {
        let total_files = s.cache_stats_images.file_count + s.cache_stats_gifs.file_count;
        let total_bytes = s.cache_stats_images.total_bytes + s.cache_stats_gifs.total_bytes;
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
                    Badge::new(format!("{total_files} · {}", format_bytes(total_bytes)))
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
            "Premiere Bridge",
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
                    if s.bridge_installed { "Extension (installed)" } else { "Extension" },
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
