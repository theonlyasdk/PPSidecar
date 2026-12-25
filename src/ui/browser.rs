use crate::cache;
use crate::state::{AppState, Route, SettingsTab};
use crate::ui::components::{Paint, icon_glyph};
use crate::ui::icons as ic;
use rune::{Cursor, El, ScrollSpec, Tx, col, el, row, text};
use rune_kit::{
    ControlSize, IconButton, IconButtonVariant, Menu, MenuItem, Placement, TextInput, popover,
};

pub const TOOLBAR_H: f32 = 42.0;
pub const BOOKMARKS_BAR_H: f32 = 28.0;

pub fn view(s: &AppState, p: Paint, avail_w: f32, overlays: &mut Vec<El>) -> El {
    let k = p.k;

    let url_input = TextInput::new(&s.browser_url)
        .width(None)
        .placeholder("Enter URL or search…")
        .on_edit(|s: &mut AppState| &mut s.browser_url)
        .on_focus_change(|s: &mut AppState, focused, _| {
            if focused {
                s.browser_url_focused = true;
            } else if !s.ac_list_hovered {
                s.browser_url_focused = false;
            }
            s.sync_webview(s.route == Route::Browser);
        })
        .on_submit(|s: &mut AppState, _| s.navigate_browser())
        .build(k)
        .key("browser-url-input");

    let url_anchor = el()
        .key("browser-url-anchor")
        .grow(1.0)
        .min_w(60.0)
        .pl(4.0)
        .pr(2.0)
        .child(url_input);

    let url_suggestions = if s.browser_url_focused {
        s.browser_url_suggestions(&s.browser_url.text)
    } else {
        Vec::new()
    };

    if !url_suggestions.is_empty() {
        let measured_w = rune::memo::layout_with("browser-url-anchor", |r| {
            if r[2].is_finite() && r[2] > 0.0 { r[2].to_bits() } else { 0 }
        })
        .filter(|&b| b != 0)
        .map(f32::from_bits)
        .unwrap_or_else(|| (avail_w - 180.0).max(180.0));

        let mut list = col()
            .key("browser-autocomplete")
            .w(measured_w)
            .max_h(220.0)
            .scroll(ScrollSpec::default())
            .scroll_edge_fade(14.0)
            .padding(4.0)
            .gap(1.0)
            .on_hover_change(|s: &mut AppState, hovered, _| {
                s.ac_list_hovered = hovered;
            });

        for (idx, (title, url, is_bm)) in url_suggestions.into_iter().enumerate() {
            let url_go = url.clone();
            list = list.child(
                row()
                    .key(format!("br-ac-{idx}"))
                    .role("option")
                    .label(title.clone())
                    .focusable(true)
                    .cursor(Cursor::Pointer)
                    .w_full()
                    .h(30.0)
                    .px(10.0)
                    .gap(8.0)
                    .center_y()
                    .radius(k.radius.sm)
                    .hover(k.c.hover)
                    .press(k.c.pressed)
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        s.browser_url_focused = false;
                        s.ac_list_hovered = false;
                        s.open_url_in_browser(&url_go, tx);
                        s.sync_webview(s.route == Route::Browser);
                    })
                    .child(icon_glyph(
                        if is_bm { &ic::BOOKMARK } else { &ic::HISTORY },
                        13.0,
                        k.c.icon_muted,
                    ))
                    .child(
                        text(title)
                            .font(p.ui())
                            .color(k.c.text_base)
                            .grow(1.0)
                            .min_w(0.0)
                            .clip_x()
                            .a11y_hidden(),
                    ),
            );
        }
        let surface = popover::raised(k, list, k.radius.md);
        overlays.push(popover::anchored(
            k,
            surface,
            "browser-url-anchor",
            Placement::BottomStart,
            4.0,
        ));
    }

    let menu_trigger = IconButton::new(&ic::MENU)
        .label("Browser menu")
        .help("More browser options")
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::Large)
        .expanded(s.is_overlay_open("br-menu"))
        .on_press(|s: &mut AppState| s.toggle_overlay("br-menu"))
        .build(k)
        .key("br-menu-btn");

    let bm_label = if s.config.show_bookmarks_bar {
        "Hide bookmarks bar"
    } else {
        "Show bookmarks bar"
    };
    let adblock_label = if s.config.browser_adblock {
        "Ad blocker (On)"
    } else {
        "Ad blocker (Off)"
    };
    let br_menu = Menu::new("br-menu")
        .trigger(menu_trigger)
        .open(s.is_overlay_open("br-menu"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .item(
            MenuItem::new("Reload page")
                .key("br-m-reload")
                .icon(&ic::ROTATE_CW)
                .on_select(|s: &mut AppState| {
                    s.open_overlay = None;
                    s.webview.reload();
                }),
        )
        .item(
            MenuItem::new("Copy URL")
                .key("br-m-copy")
                .icon(&ic::COPY)
                .on_select(|s: &mut AppState| {
                    s.open_overlay = None;
                    let url = s.browser_current_url.clone();
                    s.copy_to_clipboard(&url, "URL copied");
                }),
        )
        .item(
            MenuItem::new("Open in default browser")
                .key("br-m-ext")
                .icon(&ic::EXTERNAL_LINK)
                .on_select(|s: &mut AppState| {
                    s.open_overlay = None;
                    let url = s.browser_current_url.clone();
                    if let Err(e) = crate::platform::win32::open_external_url(&url) {
                        s.show_toast(e, true);
                    }
                }),
        )
        .separator()
        .item(
            MenuItem::new(bm_label)
                .key("br-m-bmbar")
                .icon(&ic::BOOKMARK)
                .on_select(|s: &mut AppState| {
                    s.open_overlay = None;
                    s.toggle_bookmarks_bar();
                }),
        )
        .item(
            MenuItem::new(adblock_label)
                .key("br-m-adblock")
                .icon(&ic::SHIELD)
                .on_select(|s: &mut AppState| {
                    s.open_overlay = None;
                    s.set_browser_adblock(!s.config.browser_adblock);
                }),
        )
        .separator()
        .item(
            MenuItem::new("Import cookies…")
                .key("br-m-cookies")
                .icon(&ic::LOCK)
                .on_select_tx(|s: &mut AppState, tx: &mut Tx| {
                    s.navigate(Route::Settings(SettingsTab::Browser), tx);
                }),
        )
        .item(
            MenuItem::new("Open Downloads folder")
                .key("br-m-dl")
                .icon(&ic::FOLDER)
                .on_select(|s: &mut AppState| {
                    s.open_overlay = None;
                    let dir = cache::resolve_downloads_dir(s.config.override_root_opt());
                    if let Err(e) = cache::open_folder_sync(&dir) {
                        s.show_toast(e, true);
                    }
                }),
        )
        .item(
            MenuItem::new("Browser settings")
                .key("br-m-settings")
                .icon(&ic::SETTINGS)
                .on_select_tx(|s: &mut AppState, tx: &mut Tx| {
                    s.navigate(Route::Settings(SettingsTab::Browser), tx);
                }),
        )
        .build(k, overlays);

    let dl_trigger = IconButton::new(&ic::DOWNLOAD)
        .label("Downloads")
        .help(if s.browser_downloads.is_empty() {
            "Recent downloads".to_string()
        } else {
            format!("Recent downloads ({})", s.browser_downloads.len())
        })
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::Large)
        .pressed(s.is_overlay_open("br-downloads"))
        .expanded(s.is_overlay_open("br-downloads"))
        .on_press(|s: &mut AppState| s.toggle_overlay("br-downloads"))
        .build(k)
        .key("br-downloads-btn");

    let mut dl_menu = Menu::new("br-downloads")
        .trigger(dl_trigger)
        .open(s.is_overlay_open("br-downloads"))
        .on_close(|s: &mut AppState| s.open_overlay = None);

    if s.browser_downloads.is_empty() {
        dl_menu = dl_menu.item(
            MenuItem::new("No downloads yet")
                .key("br-dl-empty")
                .disabled(true),
        );
    } else {
        for (idx, item) in s.browser_downloads.iter().take(8).enumerate() {
            let pth = item.local_path.clone();
            let name = item.file_name.clone();
            dl_menu = dl_menu.item(
                MenuItem::new(name)
                    .key(format!("br-dl-{idx}"))
                    .icon(&ic::DOWNLOAD)
                    .on_select(move |s: &mut AppState| {
                        s.open_overlay = None;
                        s.reveal_item_file(&pth);
                    }),
            );
        }
    }
    dl_menu = dl_menu.separator().item(
        MenuItem::new("Open Downloads folder")
            .key("br-dl-folder")
            .icon(&ic::FOLDER)
            .on_select(|s: &mut AppState| {
                s.open_overlay = None;
                let dir = cache::resolve_downloads_dir(s.config.override_root_opt());
                if let Err(e) = cache::open_folder_sync(&dir) {
                    s.show_toast(e, true);
                }
            }),
    );
    let br_downloads = dl_menu.build(k, overlays);

    let toolbar = row()
        .key("browser-toolbar")
        .w_full()
        .h(TOOLBAR_H)
        .px(8.0)
        .gap(4.0)
        .center_y()
        .fill(k.c.bg_base)
        .border_sides([0.0, 0.0, p.hair, 0.0], k.c.border_muted)
        .on_secondary_press(|s: &mut AppState, pt, _| {
            s.open_overlay = None;
            s.bm_ctx_menu = Some((None, pt));
            s.sync_webview(false);
        })
        .child(
            IconButton::new(&ic::ARROW_LEFT)
                .label("Back")
                .help("Go back")
                .variant(IconButtonVariant::Ghost)
                .control_size(ControlSize::Large)
                .on_press(|s: &mut AppState| s.webview.go_back())
                .build(k)
                .key("br-back"),
        )
        .child(
            IconButton::new(&ic::ARROW_RIGHT)
                .label("Forward")
                .help("Go forward")
                .variant(IconButtonVariant::Ghost)
                .control_size(ControlSize::Large)
                .on_press(|s: &mut AppState| s.webview.go_forward())
                .build(k)
                .key("br-fwd"),
        )
        .child(
            IconButton::new(&ic::ROTATE_CW)
                .label("Reload")
                .help("Reload page")
                .variant(IconButtonVariant::Ghost)
                .control_size(ControlSize::Large)
                .on_press(|s: &mut AppState| s.webview.reload())
                .build(k)
                .key("br-reload"),
        )
        .child(url_anchor)
        .child(
            IconButton::new(&ic::ARROW_RIGHT)
                .label("Go")
                .help("Navigate to URL")
                .variant(IconButtonVariant::Ghost)
                .control_size(ControlSize::Large)
                .on_press(|s: &mut AppState| s.navigate_browser())
                .build(k)
                .key("br-go"),
        )
        .child(
            IconButton::new(&ic::STAR)
                .label("Bookmark")
                .help("Bookmark / unbookmark current site")
                .variant(IconButtonVariant::Ghost)
                .control_size(ControlSize::Large)
                .pressed({
                    let norm = crate::browser::normalize_url(&s.browser_url.text);
                    s.config.bookmarks.iter().any(|b| b.url == norm)
                })
                .on_press(|s: &mut AppState| s.toggle_current_bookmark())
                .build(k)
                .key("br-bookmark"),
        )
        .child(br_downloads)
        .child(br_menu);

    // Track exact laid-out viewport bounds and push straight into WebView2 on every resize/move.
    let viewport_placeholder = col()
        .key("browser-viewport")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .gap(8.0)
        .fill(k.c.surface_base)
        .on_layout_tx(|s: &mut AppState, [x, y, w, h], tx| {
            let scale = tx.scale();
            let l = (x * scale).round() as i32;
            let t = (y * scale).round() as i32;
            let r = ((x + w) * scale).round() as i32;
            let b = ((y + h) * scale).round() as i32;
            let bounds = (l, t, r.max(l + 1), b.max(t + 1));
            s.browser_rect_px.set(bounds);
            let vis = s.webview_should_be_visible();
            s.webview.set_bounds_and_visible(bounds, vis);
            tx.live_only();
        })
        .child(icon_glyph(
            &ic::GLOBE,
            22.0,
            if s.browser_error.is_some() {
                k.c.danger.icon
            } else {
                k.c.icon_muted
            },
        ))
        .child(
            text(if let Some(err) = &s.browser_error {
                err.as_str()
            } else {
                "Embedded browser"
            })
            .font(p.caption())
            .color(if s.browser_error.is_some() {
                k.c.danger.fg
            } else {
                k.c.text_muted
            }),
        );

    let bookmarks_bar = (s.config.show_bookmarks_bar && !s.config.bookmarks.is_empty()).then(|| {
        let mut bar = row()
            .key("browser-bookmarks-bar")
            .w_full()
            .h(BOOKMARKS_BAR_H)
            .px(8.0)
            .gap(4.0)
            .center_y()
            .scroll_x()
            .scroll_x_wheel(true)
            .scroll_edge_fade(18.0)
            .fill(k.c.bg_base)
            .border_sides([0.0, 0.0, p.hair, 0.0], k.c.border_muted)
            .on_secondary_press(|s: &mut AppState, pt, _| {
                s.open_overlay = None;
                s.bm_ctx_menu = Some((None, pt));
                s.sync_webview(false);
            });
        for (idx, bm) in s.config.bookmarks.iter().enumerate() {
            let url = bm.url.clone();
            bar = bar.child(
                row()
                    .key(format!("bm-chip-{idx}"))
                    .role("button")
                    .label(bm.title.clone())
                    .help(format!("Open {} (right-click for options)", bm.url))
                    .focusable(true)
                    .cursor(Cursor::Pointer)
                    .h(20.0)
                    .px(7.0)
                    .gap(4.0)
                    .center_y()
                    .radius(k.radius.sm)
                    .hover(k.c.hover)
                    .on_press(move |s: &mut AppState, tx: &mut Tx| s.open_url_in_browser(&url, tx))
                    .on_secondary_press(move |s: &mut AppState, pt, _| {
                        s.open_overlay = None;
                        s.bm_ctx_menu = Some((Some(idx), pt));
                        s.sync_webview(false);
                    })
                    .child(icon_glyph(&ic::BOOKMARK, 11.0, k.c.icon_muted))
                    .child(
                        text(bm.title.clone())
                            .font(p.micro())
                            .color(k.c.text_muted)
                            .a11y_hidden(),
                    ),
            );
        }
        bar
    });

    if let Some((idx_opt, pt)) = s.bm_ctx_menu {
        let mut menu = rune_kit::context_menu("bm-ctx-menu", el().key("bm-ctx-anchor"), Some(pt))
            .label("Bookmarks")
            .on_close(|s: &mut AppState| {
                s.bm_ctx_menu = None;
                s.sync_webview(s.route == Route::Browser);
            });
        if let Some(idx) = idx_opt {
            if let Some(bm) = s.config.bookmarks.get(idx) {
                let u_open = bm.url.clone();
                let u_copy = bm.url.clone();
                menu = menu
                    .item(
                        MenuItem::new("Open")
                            .key("bm-ctx-open")
                            .icon(&ic::EXTERNAL_LINK)
                            .on_select_tx(move |s: &mut AppState, tx: &mut Tx| {
                                s.bm_ctx_menu = None;
                                s.open_url_in_browser(&u_open, tx);
                                s.sync_webview(true);
                            }),
                    )
                    .item(
                        MenuItem::new("Copy URL")
                            .key("bm-ctx-copy")
                            .icon(&ic::COPY)
                            .on_select(move |s: &mut AppState| {
                                s.bm_ctx_menu = None;
                                s.copy_to_clipboard(&u_copy, "Bookmark URL copied");
                                s.sync_webview(true);
                            }),
                    )
                    .item(
                        MenuItem::new("Remove bookmark")
                            .key("bm-ctx-del")
                            .icon(&ic::TRASH_2)
                            .on_select(move |s: &mut AppState| {
                                s.bm_ctx_menu = None;
                                s.remove_bookmark(idx);
                                s.sync_webview(true);
                            }),
                    )
                    .separator();
            }
        }
        let bar_toggle_lbl = if s.config.show_bookmarks_bar {
            "Hide bookmarks bar"
        } else {
            "Show bookmarks bar"
        };
        menu = menu.item(
            MenuItem::new(bar_toggle_lbl)
                .key("bm-ctx-toggle")
                .icon(&ic::BOOKMARK)
                .on_select(|s: &mut AppState| {
                    s.bm_ctx_menu = None;
                    s.toggle_bookmarks_bar();
                }),
        );
        let _ = menu.build(k, overlays);
    }

    col()
        .key("browser-view")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(toolbar)
        .children(bookmarks_bar)
        .child(viewport_placeholder)
}
