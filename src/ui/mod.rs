pub mod browser;
pub mod components;
pub mod home;
pub mod icons;
pub mod media_grid;
pub mod notes;
pub mod palette;
pub mod settings;
pub mod shell;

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
        return shell::collapsed_strip(s, p);
    }

    // Only reserve edge overhang when actively docked to Premiere Pro — eliminates the
    // blank right-edge gap in standalone mode.
    let active_dock = s.dock_attached && s.premiere_open;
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
        + (if s.config.bookmarks.is_empty() { 0.0 } else { browser::BOOKMARKS_BAR_H });
    let br_bottom_pad = if s.browser_downloads.is_empty() {
        0.0
    } else {
        browser::DOWNLOADS_BAR_H
    };
    let br_left_px = ((left_overhang + rail_w) * eff_scale).round() as i32;
    let br_top_px = (br_top_pt * eff_scale).round() as i32;
    let br_right_px = ((win_size.0 - right_overhang).max(left_overhang + rail_w + 80.0) * eff_scale)
        .round() as i32;
    let br_bottom_px = ((win_size.1 - br_bottom_pad).max(br_top_pt + 80.0) * eff_scale)
        .round() as i32;
    s.browser_rect_px
        .set((br_left_px, br_top_px, br_right_px, br_bottom_px));

    let mut overlays = Vec::new();
    let body = match s.route {
        Route::Home => home::view(s, p),
        Route::Media => media_grid::view(s, p, avail_w, &mut overlays),
        Route::Notes => notes::view(s, p),
        Route::Browser => browser::view(s, p),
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
            if ev.key == rune::Key::Escape {
                if s.palette_open {
                    s.close_palette();
                    return true;
                }
                if s.lightbox_id.is_some() {
                    s.close_lightbox(tx);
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
        let mut rt = Runtime::new(st, view, (520.0, 760.0), Env::new(true, 1.0));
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

        let mut rt = Runtime::new(st, view, (520.0, 760.0), Env::new(true, 1.0));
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
        let mut rt = Runtime::new(st, view, (520.0, 760.0), Env::new(true, 1.0));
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

        let mut rt = Runtime::new(st, view, (520.0, 760.0), Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(rt.find("card-valid1").is_some());
        assert!(rt.find("card-broken1").is_none());

        rt.update(|s, tx| s.open_lightbox("valid1", tx));
        rt.frame(0.0);
        assert!(rt.find("lightbox-backdrop").is_some());
        assert!(rt.find("lb-close").is_some());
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
        assert!(!st.webview_should_be_visible());
        st.toast = None;
        assert!(st.webview_should_be_visible());

        // Settings search for "zoom" should show only the Zoom row, not unrelated Window rows.
        st.route = Route::Settings(SettingsTab::General);
        st.settings_search = rune::TextEdit::new("zoom");
        let mut rt = Runtime::new(st, view, (540.0, 680.0), Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(rt.find("sr-zoom").is_some());
        assert!(rt.find("sr-win-startup").is_none());
    }
}
