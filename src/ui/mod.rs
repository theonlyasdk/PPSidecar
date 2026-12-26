pub mod browser;
pub mod components;
pub mod fonts;
pub mod home;
pub mod icons;
pub mod media_grid;
pub mod notes;
pub mod palette;
pub mod removebg;
pub mod settings;
pub mod sfx;
pub mod shell;
pub mod video_convert;
pub mod ytdlp;

use crate::config::DockMode;
use crate::platform::docking::EDGE_OVERHANG;
use crate::state::{AppState, Route};
use rune::{Cx, El, Tx, col, row};
use rune_kit::Kit;

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let zoom = s.config.ui_scale.clamp(0.75, 1.5);
    cx.zoom(zoom);

    let k: &'static Kit = rune_theme_opencode::kit(true);
    cx.caption_color(k.c.text_base);

    let win_size = cx.window_size();
    let eff_scale = cx.env().scale.max(0.5);
    let hair = 1.0 / eff_scale;
    let insets = cx.chrome_insets();
    let p = components::Paint { k, hair };

    // Only collapse into an edge strip when actively docked to a running Premiere Pro.
    if s.collapsed_ui && s.dock_attached && s.premiere_open && s.config.dock_mode != DockMode::Off {
        // Hide native caption button glyphs so they never overlap the narrow edge strip.
        cx.caption_color(rune::Color::TRANSPARENT);
        return shell::collapsed_strip(s, p, zoom);
    }

    // Only reserve edge overhang when docked flush against the monitor edge — eliminates any
    // blank right-edge gap on standalone or floating host windows.
    let active_dock = s.dock_attached && s.premiere_open && s.has_edge_overhang;
    let left_overhang = if active_dock && s.config.dock_mode == DockMode::Left {
        EDGE_OVERHANG as f32 / zoom
    } else {
        0.0
    };
    let right_overhang = if active_dock && s.config.dock_mode == DockMode::Right {
        EDGE_OVERHANG as f32 / zoom
    } else {
        0.0
    };

    let show_tabs = !s.sidebar_open && !s.config.pinned_tabs.is_empty();
    let rail_w = if s.sidebar_open {
        shell::LEFT_RAIL_W
    } else {
        0.0
    };
    let avail_w = (win_size.0 - left_overhang - right_overhang - rail_w).max(120.0);

    let banner = shell::startup_banner(s, p);
    let banner_h = if banner.is_some() { 36.0 } else { 0.0 };

    // Fallback WebView2 bounds before `on_layout_tx` fires on first frame.
    let br_top_pt = shell::TITLEBAR_H
        + (if show_tabs { shell::NAVBAR_H } else { 0.0 })
        + banner_h
        + browser::TOOLBAR_H
        + browser::PROGRESS_BAR_H
        + (if s.config.show_bookmarks_bar && !s.config.bookmarks.is_empty() {
            browser::BOOKMARKS_BAR_H
        } else {
            0.0
        });
    let br_left_px = ((left_overhang + rail_w) * eff_scale).round() as i32;
    let br_top_px = (br_top_pt * eff_scale).round() as i32;
    let br_right_px = ((win_size.0 - right_overhang).max(left_overhang + rail_w + 80.0) * eff_scale)
        .round() as i32;
    let br_bottom_px = (win_size.1.max(br_top_pt + 80.0) * eff_scale).round() as i32;
    s.browser_rect_px
        .set((br_left_px, br_top_px, br_right_px, br_bottom_px));

    let mut overlays = Vec::new();
    let body = match s.route {
        Route::Home => home::view(s, p, avail_w, &mut overlays),
        Route::Media => media_grid::view(s, p, avail_w, &mut overlays),
        Route::Notes => notes::view(s, p, avail_w, &mut overlays),
        Route::Browser => browser::view(s, p, avail_w, &mut overlays),
        Route::Fonts => fonts::view(s, p, avail_w, &mut overlays),
        Route::RemoveBg => removebg::view(s, p, avail_w, &mut overlays),
        Route::VideoConvert => video_convert::view(s, p, avail_w, &mut overlays),
        Route::Sfx => sfx::view(s, p, avail_w, &mut overlays),
        Route::Music | Route::Video => ytdlp::view(s, p, avail_w, &mut overlays),
        Route::Settings(tab) => settings::view(s, p, tab, avail_w, &mut overlays),
    };

    let title = shell::titlebar(s, p, insets, &mut overlays);
    let nav = show_tabs.then(|| shell::navbar(s, p));
    shell::pin_context_menu(s, p, &mut overlays);
    if s.palette_open {
        overlays.push(palette::overlay(s, p));
    }

    let workspace = row()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .children(s.sidebar_open.then(|| shell::left_rail(s, p)))
        .child(body);

    let window = col()
        .key("ppsidecar-root")
        .w_full()
        .h_full()
        .pl(left_overhang)
        .pr(right_overhang)
        .fill(p.k.c.bg_base)
        .on_key_preview(|s: &mut AppState, ev, tx: &mut Tx| {
            let is_k = matches!(&ev.key, rune::Key::Text(t) if t.eq_ignore_ascii_case("k"));
            if is_k && ev.mods.ctrl && !ev.mods.shift && !ev.mods.alt {
                if s.palette_open {
                    s.close_palette();
                } else {
                    s.open_palette();
                }
                return true;
            }
            if s.shortcut_recording {
                if ev.key == rune::Key::Escape {
                    s.shortcut_recording = false;
                    return true;
                }
                let key_name = match &ev.key {
                    rune::Key::Text(t) if t == " " => Some("space".to_string()),
                    rune::Key::Text(t) if !t.trim().is_empty() => Some(t.trim().to_lowercase()),
                    rune::Key::Tab => Some("tab".to_string()),
                    rune::Key::Enter => Some("enter".to_string()),
                    _ => None,
                };
                if let Some(kname) = key_name {
                    if ev.mods.ctrl || ev.mods.alt || ev.mods.shift {
                        let mut parts = Vec::new();
                        if ev.mods.ctrl { parts.push("ctrl"); }
                        if ev.mods.alt { parts.push("alt"); }
                        if ev.mods.shift { parts.push("shift"); }
                        parts.push(&kname);
                        let chord = parts.join("+");
                        s.shortcut_recording = false;
                        s.set_global_hotkey(&chord);
                        return true;
                    }
                }
                return true;
            }
            if ev.key == rune::Key::Escape {
                if s.open_overlay.is_some() {
                    s.close_overlay();
                    return true;
                }
                if s.pin_ctx_menu.is_some() {
                    s.pin_ctx_menu = None;
                    s.sync_webview(s.route == Route::Browser);
                    return true;
                }
                if s.bm_ctx_menu.is_some() {
                    s.bm_ctx_menu = None;
                    s.sync_webview(s.route == Route::Browser);
                    return true;
                }
                if s.item_info_dialog.is_some() {
                    s.close_item_info();
                    return true;
                }
                if s.tool_update_dialog.is_some() {
                    s.close_tool_update_dialog();
                    return true;
                }
                if s.yt_confirm_redl.is_some() {
                    s.yt_confirm_redl = None;
                    return true;
                }
                if s.note_delete_confirm.is_some() {
                    s.note_delete_confirm = None;
                    return true;
                }
                if s.note_ctx_menu.is_some() {
                    s.note_ctx_menu = None;
                    return true;
                }
                if s.palette_open {
                    s.close_palette();
                    return true;
                }
                if s.yt_log_open {
                    s.yt_log_open = false;
                    return true;
                }
                if s.lightbox_id.is_some() {
                    s.close_lightbox(tx);
                    return true;
                }
                if s.home_search_focused || s.media_search_focused || s.browser_url_focused {
                    s.home_search_focused = false;
                    s.media_search_focused = false;
                    s.browser_url_focused = false;
                    s.ac_list_hovered = false;
                    s.hovered_ac_item = None;
                    s.sync_webview(s.route == Route::Browser);
                    return true;
                }
            }
            false
        })
        .child(title)
        .children(nav)
        .children(banner)
        .child(workspace)
        .children(shell::toast_overlay(s, p));

    rune_kit::root(window, overlays)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::PinnedTab;
    use crate::state::SettingsTab;
    use rune::{Env, Runtime};

    #[test]
    fn navigates_between_all_primary_routes_and_hides_tabs_when_sidebar_open() {
        let mut rt = Runtime::new(
            AppState::for_headless_test(),
            view,
            (520.0, 760.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        assert_eq!(rt.state.route, Route::Home);
        assert!(rt.find("navbar").is_some());
        // Dock button MUST be hidden when Premiere Pro is not open
        assert!(rt.find("win-dock").is_none());

        for (key, expected) in [
            ("nav-media", Route::Media),
            ("nav-browser", Route::Browser),
            ("nav-settings", Route::Settings(SettingsTab::General)),
            ("nav-home", Route::Home),
        ] {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.0);
            assert_eq!(rt.state.route, expected);
        }

        // Open sidebar -> tabs MUST hide
        let (sb_x, sb_y) = rt.find("title-sidebar-btn").unwrap();
        rt.pointer_down(sb_x, sb_y);
        rt.pointer_up(sb_x, sb_y);
        rt.frame(0.0);
        assert!(rt.state.sidebar_open);
        assert!(rt.find("navbar").is_none());
        assert!(rt.find("left-rail").is_some());

        // Navigate via left rail
        let (rm_x, rm_y) = rt.find("rail-media").unwrap();
        rt.pointer_down(rm_x, rm_y);
        rt.pointer_up(rm_x, rm_y);
        rt.frame(0.0);
        assert_eq!(rt.state.route, Route::Media);
    }

    #[test]
    fn dock_controls_and_pinned_bar_work_headless() {
        let mut st = AppState::for_headless_test();
        st.premiere_open = true;
        st.dock_attached = true;
        let mut rt = Runtime::new(st, view, (520.0, 1500.0), Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(rt.find("win-dock").is_some());

        // Unpin Browser -> nav-browser disappears
        rt.update(|s, _| s.set_pinned_tab(PinnedTab::Browser, false));
        rt.frame(0.0);
        assert!(rt.find("nav-browser").is_none());
        assert!(rt.find("nav-media").is_some());

        // Open Settings -> Dock section visible because premiere_open = true
        let (sx, sy) = rt.find("nav-settings").unwrap();
        rt.pointer_down(sx, sy);
        rt.pointer_up(sx, sy);
        rt.frame(0.0);
        assert_eq!(rt.state.route, Route::Settings(SettingsTab::General));

        let (sel_x, sel_y) = rt.find("dock-select-trigger").unwrap();
        rt.pointer_down(sel_x, sel_y);
        rt.pointer_up(sel_x, sel_y);
        rt.frame(0.0);
        assert!(rt.state.is_overlay_open("dock-select"));

        // Click logo root breadcrumb -> back to Home
        rt.update(|s, _| s.open_overlay = None);
        rt.frame(1.0);
        let (cx, cy) = rt.find("crumb-root").unwrap();
        rt.pointer_down(cx, cy);
        rt.pointer_up(cx, cy);
        rt.frame(0.0);
        assert_eq!(rt.state.route, Route::Home);
    }

    #[test]
    fn filters_sort_and_collapsed_strip_work_headless() {
        use crate::providers::{CacheState, MediaItem};
        use crate::state::{AspectFilter, SortMode};

        let mut st = AppState::for_headless_test();
        st.route = Route::Media;
        st.results = vec![
            MediaItem {
                id: "m1".into(),
                title: "Wide Overlay".into(),
                source: "bing".into(),
                source_label: "Bing".into(),
                source_page_url: "https://example.com/1".into(),
                thumb_url: "https://example.com/1t.png".into(),
                full_url: "https://example.com/1.png".into(),
                width: 1920,
                height: 1080,
                extension: "png".into(),
                has_alpha_hint: true,
                license_hint: None,
                quality_score: 70,
                cache_state: CacheState::Cached,
                cached_path: Some("C:\\tmp\\wide.png".into()),
                cache_error: None,
            },
            MediaItem {
                id: "m2".into(),
                title: "Square Texture".into(),
                source: "openverse".into(),
                source_label: "Openverse".into(),
                source_page_url: "https://example.com/2".into(),
                thumb_url: "https://example.com/2t.jpg".into(),
                full_url: "https://example.com/2.jpg".into(),
                width: 1000,
                height: 1000,
                extension: "jpg".into(),
                has_alpha_hint: false,
                license_hint: Some("CC-BY".into()),
                quality_score: 90,
                cache_state: CacheState::Idle,
                cached_path: None,
                cache_error: None,
            },
        ];

        let mut rt = Runtime::new(st, view, (520.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(rt.find("bento-m1").is_some());
        assert!(rt.find("bento-m2").is_some());

        // Switching to Cards view renders card-* keys
        rt.update(|s, _| s.set_media_view_mode(crate::config::MediaViewMode::Cards));
        rt.frame(0.0);
        assert!(rt.find("card-m1").is_some());
        assert!(rt.find("card-m2").is_some());

        // Filter to Alpha/PNG only -> m2 hides, m1 stays
        let (ax, ay) = rt.find("filter-alpha").unwrap();
        rt.pointer_down(ax, ay);
        rt.pointer_up(ax, ay);
        rt.frame(0.0);
        assert!(rt.state.alpha_only);
        assert!(rt.find("card-m1").is_some());
        assert!(rt.find("card-m2").is_none());

        // Set AspectFilter directly & verify SortMode
        rt.update(|s, _| {
            s.alpha_only = false;
            s.aspect_filter = AspectFilter::Ratio16x9;
            s.sort_mode = SortMode::Resolution;
        });
        rt.frame(0.0);
        assert!(rt.find("card-m1").is_some());
        assert!(rt.find("card-m2").is_none());

        // Collapse when docked to open Premiere -> collapsed strip appears and clicking expands it
        rt.update(|s, _| {
            s.premiere_open = true;
            s.dock_attached = true;
            s.set_dock_mode(DockMode::Right);
            s.set_collapsed(true);
        });
        rt.frame(0.0);
        let (cx, cy) = rt.find("collapsed-strip").unwrap();
        rt.pointer_down(cx, cy);
        rt.pointer_up(cx, cy);
        rt.frame(0.0);
        assert!(!rt.state.collapsed_ui);
    }

    #[test]
    fn startup_banners_render_for_missing_premiere_or_bridge() {
        let mut st = AppState::for_headless_test();
        st.premiere_installed = false;
        let mut rt = Runtime::new(st, view, (520.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(rt.find("ppro-warning-banner").is_some());
        // Menu button MUST be hidden by default
        assert!(rt.find("title-menu-btn").is_none());

        rt.update(|s, _| {
            s.premiere_installed = true;
            s.bridge_installed = false;
            s.set_show_menu_button(true);
        });
        rt.frame(0.0);
        assert!(rt.find("bridge-offer-banner").is_some());
        assert!(rt.find("bridge-offer-install").is_some());
        assert!(rt.find("title-menu-btn").is_some());
    }

    #[test]
    fn media_filters_invalid_thumbs_and_opens_lightbox() {
        use crate::providers::{CacheState, MediaItem};
        let mut st = AppState::for_headless_test();
        st.route = Route::Media;
        st.results = vec![
            MediaItem {
                id: "valid1".into(),
                title: "A very long media title that should never overflow the card edge at all".into(),
                source: "bing".into(),
                source_label: "Bing".into(),
                source_page_url: "https://example.com/1".into(),
                thumb_url: "https://example.com/1t.jpg".into(),
                full_url: "https://example.com/1.jpg".into(),
                width: 1920,
                height: 1080,
                extension: "jpg".into(),
                has_alpha_hint: false,
                license_hint: None,
                quality_score: 80,
                cache_state: CacheState::Idle,
                cached_path: None,
                cache_error: None,
            },
            MediaItem {
                id: "broken1".into(),
                title: "Broken".into(),
                source: "bing".into(),
                source_label: "Bing".into(),
                source_page_url: "https://example.com/2".into(),
                thumb_url: "https://example.com/2t.jpg".into(),
                full_url: "https://example.com/2.jpg".into(),
                width: 0,
                height: 0,
                extension: "jpg".into(),
                has_alpha_hint: false,
                license_hint: None,
                quality_score: 50,
                cache_state: CacheState::Idle,
                cached_path: None,
                cache_error: None,
            },
        ];
        st.thumb_failed.insert("broken1".into());

        let mut rt = Runtime::new(st, view, (520.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(rt.find("bento-valid1").is_some());
        assert!(rt.find("bento-broken1").is_none());

        rt.update(|s, tx| s.open_lightbox("valid1", tx));
        rt.frame(0.0);
        assert!(rt.find("lightbox-backdrop").is_some());
        assert!(rt.find("lb-close").is_some());
    }

    #[test]
    fn hides_providers_from_media_ui_and_exposes_controls_in_settings() {
        use crate::providers::{CacheState, MediaItem, ProviderState, ProviderStatus};
        let mut st = AppState::for_headless_test();
        st.route = Route::Media;
        st.results = vec![MediaItem {
            id: "p1".into(),
            title: "Space Photo".into(),
            source: "nasa".into(),
            source_label: "NASA".into(),
            source_page_url: "https://images.nasa.gov/details/1".into(),
            thumb_url: "https://images.nasa.gov/1t.jpg".into(),
            full_url: "https://images.nasa.gov/1.jpg".into(),
            width: 1920,
            height: 1080,
            extension: "jpg".into(),
            has_alpha_hint: false,
            license_hint: Some("Public Domain".into()),
            quality_score: 70,
            cache_state: CacheState::Idle,
            cached_path: None,
            cache_error: None,
        }];
        st.statuses = vec![ProviderStatus {
            id: "nasa".into(),
            label: "NASA".into(),
            state: ProviderState::Ok,
            count: 1,
            message: None,
        }];

        let mut rt = Runtime::new(st, view, (520.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        // Provider filter pills must NOT appear on Media UI.
        assert!(rt.find("media-status-row").is_none());
        assert!(rt.find("src-nasa").is_none());
        assert!(rt.find("src-all").is_none());

        // When all sources fail/throttle with 0 results, show neutral link to Settings -> Sources.
        rt.update(|s, _| {
            s.results.clear();
            s.statuses = vec![ProviderStatus {
                id: "bing".into(),
                label: "Bing".into(),
                state: ProviderState::Throttled,
                count: 0,
                message: Some("HTTP 429".into()),
            }];
        });
        rt.frame(0.0);
        assert!(rt.find("media-manage-sources").is_some());

        // Click "Manage sources" -> Settings -> Sources shows grouped sources, cooldown & login notice.
        let (mx, my) = rt.find("media-manage-sources").unwrap();
        rt.pointer_down(mx, my);
        rt.pointer_up(mx, my);
        rt.frame(0.0);
        assert_eq!(rt.state.route, Route::Settings(SettingsTab::Sources));
        assert!(rt.find("src-toggle-duckduckgo").is_some());
        assert!(rt.find("src-toggle-nasa").is_some());
        assert!(rt.find("src-toggle-wallhaven").is_some());
        assert!(rt.find("src-toggle-google").is_some());
        assert!(rt.find("custom-pages-login-notice").is_some());
        assert!(rt.find("custom-page-add-btn").is_some());

        // Google Images starts disabled by default (best-effort HTML).
        assert!(!rt.state.config.is_provider_enabled("google"));
        assert!(rt.state.config.is_provider_enabled("duckduckgo"));
    }

    #[test]
    fn browser_hides_webview_under_overlays_and_settings_search_filters_rows() {
        let mut st = AppState::for_headless_test();
        st.route = Route::Browser;
        assert!(st.webview_should_be_visible());
        st.open_overlay = Some("app-menu".into());
        assert!(!st.webview_should_be_visible());
        st.open_overlay = None;
        st.show_toast("Saved", false);
        assert!(st.webview_should_be_visible());
        st.palette_open = true;
        assert!(!st.webview_should_be_visible());
        st.palette_open = false;
        assert!(st.webview_should_be_visible());

        // Settings search for "zoom" should show only the Zoom row, not unrelated Window rows.
        st.route = Route::Settings(SettingsTab::General);
        st.settings_search = rune::TextEdit::new("zoom");
        let mut rt = Runtime::new(st, view, (540.0, 680.0), Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(rt.find("sr-zoom").is_some());
        assert!(rt.find("sr-win-startup").is_none());
    }

    #[test]
    fn dock_button_disables_docking_and_strip_has_undock_button() {
        let mut st = AppState::for_headless_test();
        st.premiere_open = true;
        st.dock_attached = true;
        st.set_dock_mode(DockMode::Right);
        let mut rt = Runtime::new(st, view, (520.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        assert_eq!(rt.state.config.dock_mode, DockMode::Right);

        let (dx, dy) = rt.find("win-dock").unwrap();
        rt.pointer_down(dx, dy);
        rt.pointer_up(dx, dy);
        rt.frame(0.0);
        assert_eq!(rt.state.config.dock_mode, DockMode::Off);
        assert!(!rt.state.collapsed_ui);
        assert!(!rt.state.dock_attached);

        // Collapsed strip also exposes explicit undock button
        rt.update(|s, _| {
            s.premiere_open = true;
            s.dock_attached = true;
            s.set_dock_mode(DockMode::Right);
            s.set_collapsed(true);
        });
        rt.frame(0.0);
        let (ux, uy) = rt.find("strip-undock-btn").unwrap();
        rt.pointer_down(ux, uy);
        rt.pointer_up(ux, uy);
        rt.frame(0.0);
        assert_eq!(rt.state.config.dock_mode, DockMode::Off);
        assert!(!rt.state.collapsed_ui);
    }

    #[test]
    fn home_autocomplete_floats_without_shifting_layout_and_is_clickable() {
        let mut st = AppState::for_headless_test();
        st.config.recent_images = vec!["christmas".into(), "snow overlay".into()];
        let mut rt = Runtime::new(st, view, (520.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let (_, tools_y_closed) = rt.find("home-tools").unwrap();
        assert!(rt.find("home-autocomplete").is_none());

        rt.update(|s, _| s.home_search_focused = true);
        rt.frame(0.0);
        assert!(rt.find("home-autocomplete").is_some());
        let (_, tools_y_open) = rt.find("home-tools").unwrap();
        assert!(
            (tools_y_closed - tools_y_open).abs() < 0.5,
            "autocomplete pushed home-tools from {tools_y_closed} to {tools_y_open}"
        );

        let (ax, ay) = rt.find("home-ac-0").unwrap();
        rt.pointer_down(ax, ay);
        rt.pointer_up(ax, ay);
        rt.frame(0.0);
        assert_eq!(rt.state.route, Route::Media);
        assert_eq!(rt.state.media_query.text, "christmas");
    }

    #[test]
    fn notes_responsive_sidebar_and_markdown_tasks_work() {
        let mut st = AppState::for_headless_test();
        st.route = Route::Notes;
        st.note_body_edit = rune::TextEdit::new("# Plan\n\n- [ ] Check audio\n- [x] Export");
        st.autosave_active_note();

        // Narrow window -> tabs bar, no sidebar
        let mut narrow = Runtime::new(st, view, (440.0, 680.0), Env::new(true, 1.0));
        narrow.frame(0.0);
        assert!(narrow.find("notes-tabs").is_some());
        assert!(narrow.find("notes-sidebar").is_none());

        // Wide window -> sidebar, no tabs bar
        let mut st_wide = AppState::for_headless_test();
        st_wide.route = Route::Notes;
        st_wide.note_body_edit = rune::TextEdit::new("# Plan\n\n- [ ] Check audio\n- [x] Export");
        st_wide.autosave_active_note();
        let mut wide = Runtime::new(st_wide, view, (700.0, 680.0), Env::new(true, 1.0));
        wide.frame(0.0);
        assert!(wide.find("notes-sidebar").is_some());
        assert!(wide.find("notes-tabs").is_none());

        // Switch to Preview -> Markdown preview renders and task toggle mutates body
        wide.update(|s, _| s.set_note_view_mode(crate::state::NoteViewMode::Preview));
        wide.frame(0.0);
        assert!(wide.find("note-preview-pane").is_some());
        wide.update(|s, _| s.toggle_note_task(10, true));
        assert!(wide.state.note_body_edit.text.contains("- [x] Check audio"));

        // Middle-click / delete opens confirmation dialog before deleting
        wide.update(|s, _| {
            s.notes.create_note();
            let id = s.notes.active_id.clone();
            s.request_delete_note(&id);
        });
        wide.frame(0.0);
        assert!(wide.find("note-del-confirm").is_some());
        assert!(wide.find("note-del-cancel").is_some());
        assert_eq!(wide.state.notes.notes.len(), 2);
        let (cx, cy) = wide.find("note-del-cancel").unwrap();
        wide.pointer_down(cx, cy);
        wide.pointer_up(cx, cy);
        wide.frame(0.0);
        assert!(wide.state.note_delete_confirm.is_none());
        assert_eq!(wide.state.notes.notes.len(), 2);
        wide.update(|s, _| {
            let id = s.notes.active_id.clone();
            s.request_delete_note(&id);
        });
        wide.frame(0.0);
        let (dx, dy) = wide.find("note-del-confirm").unwrap();
        wide.pointer_down(dx, dy);
        wide.pointer_up(dx, dy);
        wide.frame(0.0);
        assert_eq!(wide.state.notes.notes.len(), 1);
    }

    #[test]
    fn browser_error_card_hides_webview_and_exposes_recovery() {
        let mut st = AppState::for_headless_test();
        st.route = Route::Browser;
        st.browser_error = Some(crate::browser::BrowserErrorInfo::new(
            "Tab crashed",
            "This page ran out of resources or crashed.",
            false,
        ));
        assert!(!st.webview_should_be_visible());

        let mut rt = Runtime::new(st, view, (520.0, 760.0), Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(rt.find("browser-error-card").is_some());
        assert!(rt.find("br-err-retry").is_some());
        assert!(rt.find("br-err-home").is_some());
        assert!(rt.find("br-err-external").is_some());
    }

    #[test]
    fn browser_restores_visibility_after_every_popup_closes() {
        let mut st = AppState::for_headless_test();
        st.route = Route::Browser;
        let bounds = (0, 100, 520, 760);
        st.browser_rect_px.set(bounds);
        st.webview.set_bounds_and_visible(bounds, true);
        assert!(st.webview.is_visible());

        // 1) Browser menu popup opens and closes via toggle / close_overlay
        st.toggle_overlay("br-menu");
        assert!(!st.webview_should_be_visible());
        assert!(!st.webview.is_visible());
        st.close_overlay();
        assert!(st.webview_should_be_visible());
        assert!(st.webview.is_visible());

        // 2) Overlay cleared directly (e.g. menu dismissed) -> drain_runtime_events restores it
        //    EVEN when bounds are unchanged!
        st.open_overlay = Some("br-downloads".into());
        st.drain_runtime_events();
        assert!(!st.webview.is_visible());
        st.open_overlay = None;
        st.drain_runtime_events();
        assert!(st.webview.is_visible());

        // 3) Focusing URL bar with NO matching suggestions does NOT blank the browser
        st.config.bookmarks.clear();
        st.config.browser_history.clear();
        st.browser_url_focused = true;
        assert!(st.webview_should_be_visible());

        // 4) With matching suggestions, hides while open and restores on close
        st.config.browser_history.push("https://pexels.com".into());
        st.browser_url = rune::TextEdit::new("pex");
        assert!(!st.webview_should_be_visible());
        st.browser_url_focused = false;
        st.drain_runtime_events();
        assert!(st.webview.is_visible());

        // 5) Command palette opens -> hides -> closes -> restored
        st.open_palette();
        assert!(!st.webview.is_visible());
        st.close_palette();
        assert!(st.webview.is_visible());

        // 6) Transient NavigationError hides WebView; clearing error restores it
        st.browser_error = Some(crate::browser::BrowserErrorInfo::new(
            "Timeout",
            "Took too long",
            false,
        ));
        st.drain_runtime_events();
        assert!(!st.webview.is_visible());
        st.browser_error = None;
        st.drain_runtime_events();
        assert!(st.webview.is_visible());
    }

    #[test]
    fn new_tools_navigate_and_interact_headless() {
        let mut rt = Runtime::new(
            AppState::for_headless_test(),
            view,
            (540.0, 820.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);

        // Open Fonts via Home card
        let (fx, fy) = rt.find("mod-fonts").unwrap();
        rt.pointer_down(fx, fy);
        rt.pointer_up(fx, fy);
        rt.frame(0.0);
        assert_eq!(rt.state.route, Route::Fonts);
        assert!(rt.find("fonts-view").is_some());
        assert!(rt.find("fonts-detail").is_some());
        assert!(rt.find("font-install-btn").is_some());
        assert!(rt.find("font-download-btn").is_some());

        // Filter category Mono -> JetBrains Mono stays, Inter hidden
        let (mx, my) = rt.find("font-cat-mono").unwrap();
        rt.pointer_down(mx, my);
        rt.pointer_up(mx, my);
        rt.frame(0.0);
        let mono_names: Vec<&str> = rt
            .state
            .filtered_fonts()
            .into_iter()
            .map(|f| f.family.as_str())
            .collect();
        assert!(mono_names.contains(&"JetBrains Mono"));
        assert!(!mono_names.contains(&"Inter"));

        // Go Home -> Remove BG
        let (hx, hy) = rt.find("crumb-root").unwrap();
        rt.pointer_down(hx, hy);
        rt.pointer_up(hx, hy);
        rt.frame(0.0);
        let (rx, ry) = rt.find("mod-removebg").unwrap();
        rt.pointer_down(rx, ry);
        rt.pointer_up(rx, ry);
        rt.frame(0.0);
        assert_eq!(rt.state.route, Route::RemoveBg);
        assert!(rt.find("removebg-view").is_some());
        assert!(rt.find("rmbg-pick-btn").is_some());
        assert!(rt.find("rmbg-run-btn").is_some());

        // Go Home -> Video Converter
        let (hx2, hy2) = rt.find("crumb-root").unwrap();
        rt.pointer_down(hx2, hy2);
        rt.pointer_up(hx2, hy2);
        rt.frame(0.0);
        let (cx, cy) = rt.find("mod-convert").unwrap();
        rt.pointer_down(cx, cy);
        rt.pointer_up(cx, cy);
        rt.frame(0.0);
        assert_eq!(rt.state.route, Route::VideoConvert);
        assert!(rt.find("convert-view").is_some());
        assert!(rt.find("vc-add-btn").is_some());
        assert!(rt.find("vc-run-btn").is_some());

        // Switching to WAV hides codec/res/fps selectors
        let (wx, wy) = rt.find("vc-fmt-wav").unwrap();
        rt.pointer_down(wx, wy);
        rt.pointer_up(wx, wy);
        rt.frame(0.0);
        assert_eq!(rt.state.vc_format, crate::tools::video_convert::VideoFormat::Wav);
        assert!(rt.find("vc-mute-btn").is_none());
    }

    #[test]
    fn browser_progress_bar_is_reserved_determinate_and_smooth() {
        let mut st = AppState::for_headless_test();
        st.route = Route::Browser;
        let mut rt = Runtime::new(st, view, (520.0, 760.0), Env::new(true, 1.0));
        rt.frame(0.0);
        // Reserved slot exists even while idle; bookmarks bar y never shifts.
        assert!(rt.find("browser-loading-bar").is_some());
        let (_, bm_y_idle) = rt.find("browser-bookmarks-bar").unwrap();

        rt.update(|s, _| {
            s.begin_browser_loading();
            s.set_browser_progress(0.55);
            s.drain_runtime_events();
        });
        rt.frame(0.0);
        assert!(rt.find("browser-loading-bar").is_some());
        let (_, bm_y_loading) = rt.find("browser-bookmarks-bar").unwrap();
        assert!(
            (bm_y_idle - bm_y_loading).abs() < 0.01,
            "loading bar shifted bookmarks bar from {bm_y_idle} to {bm_y_loading}"
        );
        // Lerped display value smoothly approaches target without snapping instantly.
        let disp = rt.state.browser_progress_display;
        assert!(disp > 0.0 && disp < 0.55, "expected smooth lerp, got {disp}");
        assert!(rt.state.browser_progress_alpha > 0.25);

        // Finishing sets target to 1.0 and schedules fade-out cleanly.
        rt.update(|s, _| s.finish_browser_loading());
        assert!(!rt.state.browser_loading);
        assert_eq!(rt.state.browser_progress_target, 1.0);
        assert!(rt.state.browser_progress_done_at.is_some());
    }

    #[test]
    fn toast_and_bookmark_star_render_cleanly() {
        let mut st = AppState::for_headless_test();
        st.route = Route::Browser;
        st.show_toast("Saved bookmark", false);
        let mut rt = Runtime::new(st, view, (520.0, 760.0), Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(rt.find("toast").is_some());
        assert!(rt.find("br-bookmark").is_some());
    }

    #[test]
    fn sfx_zebra_list_and_playback_progress_render() {
        use crate::tools::audio_player::{PlaybackSnapshot, PlaybackStatus};
        use crate::tools::sfx::SfxItem;

        let mut rt = Runtime::new(
            AppState::for_headless_test(),
            view,
            (540.0, 820.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let (sx, sy) = rt.find("mod-sfx").unwrap();
        rt.pointer_down(sx, sy);
        rt.pointer_up(sx, sy);
        rt.frame(0.0);
        assert_eq!(rt.state.route, Route::Sfx);
        assert!(rt.find("sfx-view").is_some());
        assert!(rt.find("sfx-search-input").is_some());
        assert!(rt.find("sfx-search-btn").is_some());

        rt.update(|s, _| {
            s.sfx_loading = false;
            s.sfx_results = vec![
                SfxItem {
                    id: "s1".into(),
                    title: "Vine Boom".into(),
                    mp3_url: "https://www.myinstants.com/media/sounds/vine-boom.mp3".into(),
                    page_url: "https://www.myinstants.com/en/instant/vine-boom/".into(),
                    accent_hex: Some([255, 0, 0]),
                    cached_path: None,
                    saved_path: None,
                    duration_ms: Some(2000),
                    byte_size: None,
                    sha256: None,
                },
                SfxItem {
                    id: "s2".into(),
                    title: "Bruh".into(),
                    mp3_url: "https://www.myinstants.com/media/sounds/bruh.mp3".into(),
                    page_url: "https://www.myinstants.com/en/instant/bruh/".into(),
                    accent_hex: None,
                    cached_path: None,
                    saved_path: None,
                    duration_ms: Some(1200),
                    byte_size: None,
                    sha256: None,
                },
            ];
            s.audio_snap = PlaybackSnapshot {
                active_id: Some("s1".into()),
                status: PlaybackStatus::Playing,
                position_ms: 1000,
                duration_ms: 2000,
                updated_at: std::time::Instant::now(),
                error: None,
                ended_naturally: false,
            };
        });
        rt.frame(0.0);
        assert!(rt.find("sfx-row-0").is_some());
        assert!(rt.find("sfx-row-1").is_some());
        assert!(rt.find("sfx-play-0").is_some());
        assert!(rt.find("sfx-save-0").is_some());
        assert!(rt.find("sfx-prog-0").is_some());
        assert!(rt.find("sfx-prog-1").is_none());
        // Bottom now-playing bar was completely removed per user request.
        assert!(rt.find("sfx-now-playing").is_none());

        // Stop playback -> row progress bar remains visible during fade-out, then disappears cleanly.
        rt.update(|s, _| s.stop_audio());
        rt.frame(0.0);
        assert!(rt.state.sfx_fade.is_some());
        let (frac, alpha) = rt.state.sfx_display_progress("s1");
        assert!(frac >= 0.45);
        assert!(alpha > 0.0);
        assert!(rt.find("sfx-prog-0").is_some());

        // After fade duration expires, progress bar vanishes.
        rt.update(|s, _| {
            s.sfx_fade = Some((
                "s1".into(),
                1.0,
                std::time::Instant::now() - std::time::Duration::from_secs(2),
            ));
            s.drain_runtime_events_with_tx(None);
        });
        rt.frame(0.0);
        assert!(rt.state.sfx_fade.is_none());
        assert!(rt.find("sfx-prog-0").is_none());

        // Opening item info modal renders hero-lerp dialog & closes cleanly.
        let sfx_sample = rt.state.sfx_results[0].clone();
        rt.update(|s, _| s.open_sfx_info(sfx_sample, "sfx-row-0"));
        rt.frame(0.0);
        assert!(rt.find("item-info-card").is_some());
        assert!(rt.find("item-info-close").is_some());
    }

    #[test]
    fn music_and_video_ytdlp_controls_and_log_popup_work() {
        use crate::tools::ytdlp::{YtAudioFormat, YtFinishedItem, YtMode};

        let mut rt = Runtime::new(
            AppState::for_headless_test(),
            view,
            (540.0, 820.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let (mx, my) = rt.find("mod-music").unwrap();
        rt.pointer_down(mx, my);
        rt.pointer_up(mx, my);
        rt.frame(0.0);
        assert_eq!(rt.state.route, Route::Music);
        assert_eq!(rt.state.yt_mode, YtMode::Audio);
        assert!(rt.find("ytdlp-view").is_some());
        assert!(rt.find("yt-url-input").is_some());
        assert!(rt.find("yt-afmt-wav").is_some());

        // Select WAV format
        let (wx, wy) = rt.find("yt-afmt-wav").unwrap();
        rt.pointer_down(wx, wy);
        rt.pointer_up(wx, wy);
        rt.frame(0.0);
        assert_eq!(rt.state.yt_audio_format, YtAudioFormat::Wav);

        // Switch to Video mode -> shows quality + container buttons
        let (vx, vy) = rt.find("yt-mode-video").unwrap();
        rt.pointer_down(vx, vy);
        rt.pointer_up(vx, vy);
        rt.frame(0.0);
        assert_eq!(rt.state.yt_mode, YtMode::Video);
        assert!(rt.find("yt-vq-1080p").is_some());
        assert!(rt.find("yt-vc-mp4").is_some());

        // Simulate active progress + log popup + finished audio item fallback icon
        rt.update(|s, _| {
            s.yt_finished.clear();
            s.yt_busy = true;
            s.yt_phase = "Downloading".into();
            s.yt_progress_target = 0.62;
            s.yt_progress_display = 0.62;
            s.yt_log = vec!["[download] 62.0% of 4.00MiB".into()];
            s.yt_finished.push((
                YtFinishedItem {
                    id: "yt-1".into(),
                    media_id: "yt:abc123".into(),
                    source_url: "https://www.youtube.com/watch?v=abc123".into(),
                    title: "Track One".into(),
                    path: std::path::PathBuf::from("C:\\tmp\\track.mp3"),
                    ext: "MP3".into(),
                    is_audio: true,
                    byte_size: 4_194_304,
                    duration_secs: Some(185.0),
                    cover_bytes: None,
                },
                None,
            ));
        });
        rt.frame(0.0);
        assert!(rt.find("yt-progress-stage").is_some());
        assert!(rt.find("yt-wave-bars").is_some());
        assert!(rt.find("yt-item-0").is_some());
        assert!(rt.find("yt-play-0").is_some());

        // Open log popup & verify top-right copy button is present
        let (lx, ly) = rt.find("yt-log-btn").unwrap();
        rt.pointer_down(lx, ly);
        rt.pointer_up(lx, ly);
        rt.frame(0.0);
        assert!(rt.state.yt_log_open);
        assert!(rt.find("yt-log-card").is_some());
        assert!(rt.find("yt-log-copy").is_some());
        assert!(rt.find("yt-log-close").is_some());

        // Close log popup
        let (cx, cy) = rt.find("yt-log-close").unwrap();
        rt.pointer_down(cx, cy);
        rt.pointer_up(cx, cy);
        rt.frame(0.0);
        assert!(!rt.state.yt_log_open);

        // Simulate failure -> useful error message + Copy button rendered
        rt.update(|s, _| {
            s.yt_busy = false;
            s.yt_phase = "Failed".into();
            s.yt_error = Some("Sign in to confirm you're not a bot — Enable browser cookies in Settings.".into());
        });
        rt.frame(0.0);
        assert!(rt.find("yt-err-row").is_some());
        assert!(rt.find("yt-err-copy").is_some());

        // Settings -> Browser exposes yt-dlp cookies selector with Waterfox + Chrome forks
        rt.update(|s, _| s.route = Route::Settings(SettingsTab::Browser));
        rt.frame(0.0);
        assert!(rt.find("ytdlp-cookies-row").is_some());
        assert!(rt.find("ytdlp-cookies-select-trigger").is_some());

        // Home auto-detects YouTube Music links (shows only Audio formats) and YouTube links
        rt.update(|s, _| {
            s.route = Route::Home;
            s.home_query = rune::TextEdit::new("https://music.youtube.com/watch?v=abc123");
        });
        rt.frame(0.0);
        assert!(rt.find("home-mode-seg").is_none());
        assert!(rt.find("home-yt-controls").is_some());
        assert!(rt.find("home-yt-afmt-mp3").is_some());
        assert!(rt.find("home-yt-video").is_none());

        rt.update(|s, _| {
            s.home_query = rune::TextEdit::new("https://www.youtube.com/watch?v=abc123");
        });
        rt.frame(0.0);
        assert!(rt.find("home-yt-audio").is_some());
        assert!(rt.find("home-yt-video").is_some());

        // Right-click pin context menu stays open when toggling checkbox items
        rt.update(|s, _| s.pin_ctx_menu = Some((None, rune::PointerPress { x: 80.0, y: 80.0 })));
        rt.frame(0.0);
        let was_pinned = rt.state.config.is_tab_pinned(crate::config::PinnedTab::Notes);
        let (nx, ny) = rt.find("pin-ctx-notes").unwrap();
        rt.pointer_down(nx, ny);
        rt.pointer_up(nx, ny);
        rt.frame(0.0);
        assert_eq!(rt.state.config.is_tab_pinned(crate::config::PinnedTab::Notes), !was_pinned);
        assert!(rt.state.pin_ctx_menu.is_some());
    }

    #[test]
    fn preferences_spree_tools_browser_and_api_keys_work() {
        let mut rt = Runtime::new(
            AppState::for_headless_test(),
            view,
            (620.0, 900.0),
            Env::new(true, 1.0),
        );
        // API key providers default to off
        assert!(!rt.state.config.is_provider_enabled("pexels"));
        assert!(!rt.state.config.is_provider_enabled("pixabay"));
        assert!(!rt.state.config.is_provider_enabled("unsplash"));

        // Disabled API key providers hide their input box in Settings -> Sources
        rt.update(|s, _| s.route = Route::Settings(SettingsTab::Sources));
        rt.frame(0.0);
        assert!(rt.find("src-api-row-pexels").is_some());
        assert!(rt.find("src-key-pexels").is_none());

        // Enabling Pexels reveals its API key input
        rt.update(|s, _| {
            s.config.enabled_providers.insert("pexels".into(), true);
        });
        rt.frame(0.0);
        assert!(rt.find("src-key-pexels").is_some());

        // Browser options are rendered in Settings -> Browser
        rt.update(|s, _| s.route = Route::Settings(SettingsTab::Browser));
        rt.frame(0.0);
        assert!(rt.find("br-popups-row").is_some());
        assert!(rt.find("br-bookmarks-row").is_some());
        assert!(rt.find("br-mute-row").is_some());
        assert!(rt.find("br-zoom-select-trigger").is_some());
        assert!(rt.find("br-search-engine-select-trigger").is_some());
        assert!(rt.find("br-home-url-input").is_some());
        assert!(rt.find("br-clear-data-btn").is_some());

        // Tools settings tab exposes inbuilt tool rows, moved font format selector, and defaults
        rt.update(|s, _| s.route = Route::Settings(SettingsTab::Tools));
        rt.frame(0.0);
        assert!(rt.find("tool-row-ytdlp").is_some());
        assert!(rt.find("tool-row-ffmpeg").is_some());
        assert!(rt.find("tools-font-fmt-select-trigger").is_some());
        assert!(rt.find("tools-yt-afmt-select-trigger").is_some());
        assert!(rt.find("tools-vc-fmt-select-trigger").is_some());
        assert!(rt.find("tools-rmbg-engine-select-trigger").is_some());
        assert!(rt.find("tools-sfx-cache-row").is_some());

        // Update dialog renders cleanly when active
        rt.update(|s, _| {
            s.tool_update_dialog = Some(crate::state::ToolUpdateDialog {
                tool_id: crate::tools::updater::ToolId::YtDlp,
                busy: false,
                progress: 1.0,
                status: "Done".into(),
                error: None,
                done_msg: Some("yt-dlp updated".into()),
            });
        });
        rt.frame(0.0);
        assert!(rt.find("tool-update-card").is_some());
        assert!(rt.find("tool-upd-close-btn").is_some());

        // Fonts view no longer shows inline TTF/WOFF2 segmented control
        rt.update(|s, _| {
            s.tool_update_dialog = None;
            s.route = Route::Fonts;
        });
        rt.frame(0.0);
        assert!(rt.find("fonts-fmt-seg").is_none());

        // Music view never flashes missing bar before tool probe finishes
        rt.update(|s, _| {
            s.tools_probe_done = false;
            s.yt_bin = None;
            s.route = Route::Music;
        });
        rt.frame(0.0);
        assert!(rt.find("yt-missing-bar").is_none());
    }
}
