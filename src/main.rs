#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod browser;
mod cache;
mod config;
mod favorites;
mod notes;
mod platform;
mod providers;
mod state;
mod tools;
mod ui;

use crate::platform::docking::{
    EDGE_OVERHANG, MAX_EXPANDED_HEIGHT, MAX_EXPANDED_WIDTH, MIN_EXPANDED_HEIGHT,
    MIN_EXPANDED_WIDTH, SlideAnimator, compute_dock_rect_4edge, update_hover_collapse,
};
use crate::platform::tray::{self, TrayAction};
use crate::platform::win32;
use crate::state::{AppState, Route, SettingsTab, SharedRuntime, u8_to_dock};
use rune::{App, AppHandle, AppSpec, CloseResponse, ColorScheme, FontSmoothing, Titlebar, Tx, WindowOptions};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

fn start_dock_watcher(shared: Arc<SharedRuntime>, handle: AppHandle<AppState>) {
    const APP_ICON_ICO: &[u8] = include_bytes!("../assets/icon.ico");
    shared.watcher_active.store(true, Ordering::Relaxed);
    std::thread::spawn(move || {
        let mut seen_premiere = false;
        let mut last_focus_tick = Instant::now() - Duration::from_secs(1);
        let mut cached_ppro_hwnd: Option<*mut std::ffi::c_void> = None;
        let mut last_ppro_scan = Instant::now() - Duration::from_secs(2);
        let mut cached_self_hwnd: Option<*mut std::ffi::c_void> = None;
        let mut styled_for: Option<*mut std::ffi::c_void> = None;
        let mut animator = SlideAnimator::new(shared.collapsed.load(Ordering::Relaxed));
        let mut persisted_width = shared.expanded_width.load(Ordering::Relaxed);
        let mut persisted_height = shared.expanded_height.load(Ordering::Relaxed);
        let mut pending_width: Option<(i32, Instant)> = None;
        let mut pending_height: Option<(i32, Instant)> = None;
        let mut was_auto_docked = false;

        loop {
            let sleep_ms = if animator.is_animating() { 10 } else { 55 };
            std::thread::sleep(Duration::from_millis(sleep_ms));
            if shared.exiting.load(Ordering::Relaxed) {
                break;
            }

            if !cached_self_hwnd
                .map(win32::is_valid_window)
                .unwrap_or(false)
            {
                cached_self_hwnd = win32::find_self_window();
            }
            let Some(self_hwnd) = cached_self_hwnd else {
                continue;
            };

            if styled_for != Some(self_hwnd) {
                win32::set_corner_preference_round(self_hwnd);
                win32::set_window_icon_from_ico(self_hwnd, APP_ICON_ICO);
                styled_for = Some(self_hwnd);
            }

            // Dynamically monitor all user-configured Target Apps.
            let ppro_valid = cached_ppro_hwnd
                .map(win32::is_valid_visible_window)
                .unwrap_or(false);
            let targets_snapshot = shared
                .target_apps
                .lock()
                .map(|g| g.clone())
                .unwrap_or_default();
            if !ppro_valid || last_ppro_scan.elapsed() >= Duration::from_secs(1) {
                let found = win32::find_target_window(&targets_snapshot);
                cached_ppro_hwnd = found.as_ref().map(|m| m.hwnd);
                let next_label = found
                    .map(|m| m.name)
                    .unwrap_or_else(|| "Desktop".to_string());
                if let Ok(mut g) = shared.host_label.lock() {
                    if *g != next_label {
                        *g = next_label;
                        handle.wake();
                    }
                }
                last_ppro_scan = Instant::now();
            }
            let is_target_open = cached_ppro_hwnd.is_some();
            if shared.premiere_open.swap(is_target_open, Ordering::Relaxed) != is_target_open {
                handle.wake();
            }

            // Auto-enter docked sidebar mode when a configured Target App opens.
            let auto_dock = shared.auto_dock_target_apps.load(Ordering::Relaxed);
            let dock_pinned = shared.dock_pinned.load(Ordering::Relaxed);
            let mut mode = u8_to_dock(shared.dock_mode.load(Ordering::Relaxed));
            if auto_dock && is_target_open && mode == config::DockMode::Off && !was_auto_docked {
                let pref = u8_to_dock(shared.dock_position.load(Ordering::Relaxed));
                let edge = if pref == config::DockMode::Off {
                    config::DockMode::Right
                } else {
                    pref
                };
                was_auto_docked = true;
                shared
                    .dock_mode
                    .store(crate::state::dock_to_u8(edge), Ordering::Relaxed);
                mode = edge;
                handle.update(move |s: &mut AppState, _| {
                    s.config.dock_mode = edge;
                    s.sync_webview(s.route == Route::Browser);
                });
            } else if !is_target_open && was_auto_docked {
                was_auto_docked = false;
                if !dock_pinned && mode != config::DockMode::Off {
                    shared
                        .dock_mode
                        .store(crate::state::dock_to_u8(config::DockMode::Off), Ordering::Relaxed);
                    mode = config::DockMode::Off;
                    handle.update(move |s: &mut AppState, _| {
                        s.config.dock_mode = config::DockMode::Off;
                        s.dock_attached = false;
                        s.has_edge_overhang = false;
                        s.set_collapsed(false);
                    });
                }
            }

            // 1) Auto-show / auto-hide following configured Target App focus
            if shared.auto_hide_premiere.load(Ordering::Relaxed)
                && last_focus_tick.elapsed() >= Duration::from_millis(320)
            {
                last_focus_tick = Instant::now();
                if let Some(exe) = win32::foreground_exe_name() {
                    let is_target = targets_snapshot
                        .iter()
                        .any(|t| t.enabled && t.matches_exe(&exe));
                    let is_self = exe.contains("ppsidecar");
                    if is_target {
                        seen_premiere = true;
                        shared.manual_override.store(false, Ordering::Relaxed);
                        if !win32::is_window_visible(self_hwnd) {
                            win32::set_window_visible(self_hwnd, true);
                        }
                    } else if !is_self
                        && seen_premiere
                        && !shared.manual_override.load(Ordering::Relaxed)
                        && win32::is_window_visible(self_hwnd)
                    {
                        win32::set_window_visible(self_hwnd, false);
                    }
                }
            }

            // 2) Dock to target app OR standalone monitor work-area edge (when pinned/toggled ON)
            if mode == config::DockMode::Off {
                if shared.dock_attached.swap(false, Ordering::Relaxed) {
                    shared.collapsed.store(false, Ordering::Relaxed);
                    shared.has_edge_overhang.store(false, Ordering::Relaxed);
                    handle.wake();
                }
                animator.reset_expanded();
                continue;
            }

            let target_hwnd = cached_ppro_hwnd;
            let has_target_app = target_hwnd.is_some();
            if !shared.dock_attached.swap(true, Ordering::Relaxed) {
                handle.wake();
            }

            if let Some(t_hwnd) = target_hwnd {
                if win32::is_minimized(t_hwnd) && !dock_pinned {
                    if win32::is_window_visible(self_hwnd) {
                        win32::set_window_visible(self_hwnd, false);
                        if let Ok(mut g) = shared.dock_rt.lock() {
                            g.self_hidden_by_ppro_min = true;
                        }
                    }
                    continue;
                } else if let Ok(mut g) = shared.dock_rt.lock() {
                    if g.self_hidden_by_ppro_min {
                        g.self_hidden_by_ppro_min = false;
                        win32::set_window_visible(self_hwnd, true);
                    }
                }
            }

            if !win32::is_window_visible(self_hwnd) {
                continue;
            }

            // Track user-initiated width or height resize while expanded
            let is_collapsed_now = shared.collapsed.load(Ordering::Relaxed);
            if !is_collapsed_now && !animator.is_animating() && animator.cur >= 0.999 {
                let recent_set = shared
                    .dock_rt
                    .lock()
                    .ok()
                    .and_then(|g| g.last_set_at)
                    .map(|ts| ts.elapsed() < Duration::from_millis(250))
                    .unwrap_or(false);
                if !recent_set {
                    if let Some((sl, st, sr, sb)) = win32::window_rect(self_hwnd) {
                        let scale = win32::window_dpi_scale(self_hwnd);
                        if mode.is_horizontal() {
                            let cur_h_logical = (((sb - st) as f64) / scale).round() as i32;
                            if (MIN_EXPANDED_HEIGHT..=MAX_EXPANDED_HEIGHT).contains(&cur_h_logical) {
                                let prev = shared.expanded_height.swap(cur_h_logical, Ordering::Relaxed);
                                if prev != cur_h_logical {
                                    pending_height = Some((cur_h_logical, Instant::now()));
                                }
                            }
                        } else {
                            let oh = if shared.has_edge_overhang.load(Ordering::Relaxed) {
                                EDGE_OVERHANG
                            } else {
                                0
                            };
                            let cur_w_logical = (((sr - sl) as f64) / scale).round() as i32 - oh;
                            if (MIN_EXPANDED_WIDTH..=MAX_EXPANDED_WIDTH).contains(&cur_w_logical) {
                                let prev = shared.expanded_width.swap(cur_w_logical, Ordering::Relaxed);
                                if prev != cur_w_logical {
                                    pending_width = Some((cur_w_logical, Instant::now()));
                                }
                            }
                        }
                    }
                }
            }

            // Debounced persistence of user-resized docked panel width/height.
            if let Some((w, at)) = pending_width {
                if w != persisted_width && at.elapsed() >= Duration::from_millis(450) {
                    persisted_width = w;
                    pending_width = None;
                    handle.update(move |s: &mut AppState, _| {
                        if s.config.expanded_width != w {
                            s.config.expanded_width = w;
                            s.save_config();
                        }
                    });
                } else if w == persisted_width {
                    pending_width = None;
                }
            }
            if let Some((h, at)) = pending_height {
                if h != persisted_height && at.elapsed() >= Duration::from_millis(450) {
                    persisted_height = h;
                    pending_height = None;
                    handle.update(move |s: &mut AppState, _| {
                        if s.config.expanded_height != h {
                            s.config.expanded_height = h;
                            s.save_config();
                        }
                    });
                } else if h == persisted_height {
                    pending_height = None;
                }
            }

            // Hover-to-expand / leave-to-collapse hysteresis
            if shared.auto_collapse.load(Ordering::Relaxed) {
                let hit_rect = shared
                    .dock_rt
                    .lock()
                    .ok()
                    .and_then(|g| g.last_vis_rect)
                    .or_else(|| win32::window_rect(self_hwnd));
                if let (Some((cx, cy)), Some((vl, vt, vr, vb))) = (win32::cursor_pos(), hit_rect) {
                    let inside = cx >= vl && cx <= vr && cy >= vt && cy <= vb;
                    let busy = shared.dragging.load(Ordering::Relaxed)
                        || (!is_collapsed_now
                            && !inside
                            && shared.panel_busy.load(Ordering::Relaxed)
                            && win32::foreground_exe_name()
                                .map(|exe| exe.contains("ppsidecar"))
                                .unwrap_or(false));

                    if let Ok(mut g) = shared.dock_rt.lock() {
                        if let Some(next_collapsed) =
                            update_hover_collapse(&mut g, is_collapsed_now, inside, busy)
                        {
                            shared.collapsed.store(next_collapsed, Ordering::Relaxed);
                            handle.wake();
                        }
                    }
                }
            }

            let anim_cur = animator.step(shared.collapsed.load(Ordering::Relaxed));
            let exp_w = shared.expanded_width.load(Ordering::Relaxed);
            let exp_h = shared.expanded_height.load(Ordering::Relaxed);
            let (host_rect_opt, scale, mon_rect, using_app_rect) = if let Some(t_hwnd) = target_hwnd
            {
                if win32::is_minimized(t_hwnd) {
                    (
                        win32::monitor_rect(self_hwnd),
                        win32::window_dpi_scale(self_hwnd),
                        win32::monitor_rect(self_hwnd),
                        false,
                    )
                } else {
                    (
                        win32::extended_window_rect(t_hwnd),
                        win32::window_dpi_scale(t_hwnd),
                        win32::monitor_rect(t_hwnd),
                        true,
                    )
                }
            } else {
                let m = win32::monitor_rect(self_hwnd);
                (m, win32::window_dpi_scale(self_hwnd), m, false)
            };

            if let Some(host_rect) = host_rect_opt {
                if let Some((rect, vis_rect, edge_flush)) = compute_dock_rect_4edge(
                    host_rect,
                    mon_rect,
                    scale,
                    mode,
                    exp_w,
                    exp_h,
                    anim_cur,
                    using_app_rect && has_target_app,
                ) {
                    if shared.has_edge_overhang.swap(edge_flush, Ordering::Relaxed) != edge_flush {
                        handle.wake();
                    }
                    let needs_move = shared
                        .dock_rt
                        .lock()
                        .ok()
                        .map(|g| g.last_rect != Some(rect))
                        .unwrap_or(true);
                    if needs_move {
                        win32::set_window_rect(self_hwnd, rect.0, rect.1, rect.2, rect.3);
                        if let Ok(mut g) = shared.dock_rt.lock() {
                            g.last_rect = Some(rect);
                            g.last_vis_rect = Some(vis_rect);
                            g.last_set_at = Some(Instant::now());
                        }
                    }
                }
            }
        }
    });
}

fn setup(s: &mut AppState, waker: rune::Waker) {
    s.waker = Some(waker.clone());
    s.webview.set_waker(waker);

    let headless = std::env::args().any(|a| {
        matches!(
            a.as_str(),
            "--snap"
                | "--trace"
                | "--tree"
                | "--frames"
                | "--strip"
                | "--first-pixels"
                | "--list-scenes"
                | "--list-windows"
        )
    });
    if headless {
        return;
    }

    if let Some(handle) = s.app_handle.clone() {
        let tray = tray::init_tray(
            s.config.dock_mode,
            s.config.auto_collapse,
            s.config.always_on_top,
            s.config.auto_hide_premiere,
            s.config.hide_to_tray,
            s.run_at_startup,
            move |act| {
                handle.update(move |s: &mut AppState, tx: &mut Tx| match act {
                    TrayAction::ToggleWindow => s.toggle_window_visibility(),
                    TrayAction::CycleDock => {
                        let next = s.config.dock_mode.next_cycle();
                        s.set_dock_mode(next);
                    }
                    TrayAction::ToggleAutoCollapse => {
                        s.set_auto_collapse(!s.config.auto_collapse);
                    }
                    TrayAction::TogglePin => {
                        s.set_pinned(!s.config.always_on_top);
                    }
                    TrayAction::ToggleAutoHidePremiere => {
                        s.set_auto_hide_premiere(!s.config.auto_hide_premiere);
                    }
                    TrayAction::ToggleHideToTray => {
                        s.set_hide_to_tray(!s.config.hide_to_tray);
                    }
                    TrayAction::ToggleStartup => {
                        s.toggle_run_at_startup();
                    }
                    TrayAction::Quit => {
                        s.shared.exiting.store(true, Ordering::Relaxed);
                        tx.quit();
                    }
                });
            },
        );
        s.tray = tray;
    }

    if let Some(handle) = s.app_handle.clone() {
        start_dock_watcher(s.shared.clone(), handle.clone());

        let hk_handle = handle;
        let mgr = crate::platform::hotkeys::HotkeyManager::start(
            s.config.global_shortcuts_map(),
            move |ev| match ev {
                crate::platform::hotkeys::HotkeyEvent::Triggered(action) => {
                    hk_handle.update(move |s: &mut AppState, tx: &mut Tx| {
                        s.trigger_shortcut_action(action, Some(tx));
                    });
                }
                crate::platform::hotkeys::HotkeyEvent::RegisterFailed { action, chord } => {
                    let msg = format!(
                        "Could not register {} for {}",
                        crate::config::hotkey_label(&chord),
                        action.label()
                    );
                    hk_handle.update(move |s: &mut AppState, _| {
                        s.show_toast(msg, true);
                    });
                }
            },
        );
        s.hotkey_manager = Some(Arc::new(mgr));
    }

    // Auto-update an already-installed Bridge if its version does not match PPSidecar.
    if let Some(res) = crate::platform::bridge::auto_update_bridge_if_needed() {
        match res {
            Ok(_) => {
                s.bridge_installed = true;
                s.bridge_version = crate::platform::bridge::installed_bridge_version();
                s.show_toast(
                    format!(
                        "Bridge auto-updated to v{} - restart host app",
                        crate::platform::bridge::BRIDGE_VERSION
                    ),
                    false,
                );
            }
            Err(e) => s.show_toast(format!("Bridge auto-update failed: {e}"), true),
        }
    }

    // Non-blocking GitHub Releases update check on startup.
    if s.config.auto_check_updates {
        s.check_for_updates(false);
    }
}

fn poll(s: &mut AppState, _t: f64, tx: &mut Tx) -> bool {
    s.drain_runtime_events_with_tx(Some(tx))
}

fn main() {
    let is_headless = std::env::args().any(|a| {
        matches!(
            a.as_str(),
            "--snap"
                | "--trace"
                | "--tree"
                | "--frames"
                | "--strip"
                | "--first-pixels"
                | "--list-scenes"
                | "--list-windows"
        )
    });

    // Enforce single running desktop instance (brings existing window to front).
    let _instance_guard = if is_headless {
        None
    } else {
        match win32::acquire_single_instance_lock() {
            Some(g) => Some(g),
            None => return,
        }
    };

    let cfg = config::load();
    let shared = Arc::new(SharedRuntime::from_config(&cfg));
    // Cap GPU resident texture memory so heavy image/GIF browsing stays silky and never OOMs.
    rune::ImageCache::set_gpu_budget(Some(rune::GpuBudget {
        resident: 192 * 1024 * 1024,
        volatile: 64 * 1024 * 1024,
    }));
    let http = reqwest::Client::builder()
        .pool_max_idle_per_host(8)
        .pool_idle_timeout(Duration::from_secs(30))
        .tcp_keepalive(Duration::from_secs(30))
        .connect_timeout(Duration::from_secs(8))
        .redirect(reqwest::redirect::Policy::limited(5))
        .build()
        .expect("reqwest HTTP client");
    let tokio_rt = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("tokio runtime"),
    );

    let start_hidden = std::env::args().any(|a| a == "--hidden");

    let mut win_opts = WindowOptions::default();
    win_opts.always_on_top = cfg.always_on_top;
    win_opts.visible = !start_hidden;
    win_opts.min_size = Some((MIN_EXPANDED_WIDTH as f32, 320.0));

    let initial_width = cfg
        .expanded_width
        .clamp(MIN_EXPANDED_WIDTH, MAX_EXPANDED_WIDTH) as f32;

    let spec = AppSpec {
        fonts: rune_theme_opencode::FONTS,
        families: rune_theme_opencode::FAMILIES,
        setup: Some(setup),
        poll: Some(poll),
        scenes: &[
            ("home", |s| {
                s.route = Route::Home;
                s.home_search_focused = true;
            }),
            ("home-ac", |s| {
                s.route = Route::Home;
                s.config.recent_images = vec!["christmas".into(), "film grain overlay".into(), "arrow png".into()];
                s.home_search_focused = true;
            }),
            ("media", |s| {
                s.route = Route::Media;
                s.search_mode = config::SearchMode::Images;
            }),
            ("media-shimmer", |s| {
                s.route = Route::Media;
                s.searching = true;
            }),
            ("media-cards", |s| {
                use crate::providers::{CacheState, MediaItem, ProviderState, ProviderStatus};
                s.route = Route::Media;
                s.media_query = rune::TextEdit::new("christmas");
                s.statuses = vec![
                    ProviderStatus { id: "bing".into(), label: "Bing".into(), count: 2, state: ProviderState::Ok, message: None },
                    ProviderStatus { id: "openverse".into(), label: "Openverse".into(), count: 1, state: ProviderState::Ok, message: None },
                ];
                s.results = vec![
                    MediaItem {
                        id: "d1".into(),
                        title: "The 15 Best Christmas Markets in Germany — Very Long Title".into(),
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
                        quality_score: 90,
                        cache_state: CacheState::Downloading,
                        cached_path: None,
                        cache_error: None,
                    },
                    MediaItem {
                        id: "d2".into(),
                        title: "Desktop Wallpapers Christmas - Wallpaper Cave Extra Long Name".into(),
                        source: "openverse".into(),
                        source_label: "Openverse".into(),
                        source_page_url: "https://example.com/2".into(),
                        thumb_url: "https://example.com/2t.jpg".into(),
                        full_url: "https://example.com/2.jpg".into(),
                        width: 1280,
                        height: 720,
                        extension: "jpg".into(),
                        has_alpha_hint: false,
                        license_hint: None,
                        quality_score: 80,
                        cache_state: CacheState::Cached,
                        cached_path: Some("C:\\tmp\\d2.jpg".into()),
                        cache_error: None,
                    },
                ];
                s.selected_id = Some("d2".into());
            }),
            ("media-lightbox", |s| {
                use crate::providers::{CacheState, MediaItem};
                s.route = Route::Media;
                s.results = vec![MediaItem {
                    id: "lb1".into(),
                    title: "Cozy Christmas Fireplace 4K".into(),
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
                    quality_score: 90,
                    cache_state: CacheState::Cached,
                    cached_path: Some("C:\\tmp\\lb1.jpg".into()),
                    cache_error: None,
                }];
                s.lightbox_id = Some("lb1".into());
            }),
            ("media-gifs", |s| {
                s.route = Route::Media;
                s.search_mode = config::SearchMode::Gifs;
            }),
            ("media-saved", |s| {
                s.route = Route::Media;
                s.show_saved = true;
            }),
            ("media-video-stub", |s| {
                s.route = Route::Media;
                s.search_mode = config::SearchMode::Video;
            }),
            ("notes", |s| {
                s.route = Route::Notes;
            }),
            ("notes-tabs", |s| {
                s.route = Route::Notes;
                for i in 2..=7 {
                    let id = s.notes.create_note();
                    s.notes.active_mut().title = format!("Note {i}");
                    s.notes.active_id = id;
                }
                if let Some(n) = s.notes.active() {
                    s.note_title_edit = rune::TextEdit::new(n.title.clone());
                    s.note_body_edit = rune::TextEdit::new("- 1sdsd");
                }
            }),
            ("notes-del-dialog", |s| {
                s.route = Route::Notes;
                s.request_delete_note(&s.notes.active_id.clone());
            }),
            ("notes-md", |s| {
                s.route = Route::Notes;
                s.notes.create_note();
                s.note_title_edit = rune::TextEdit::new("Edit Checklist");
                s.note_body_edit = rune::TextEdit::new("# Video Plan\n\n**Hook:** Open with reaction GIF\n\n- [x] Cut A-roll\n- [ ] Add *overlays* & `LUT`\n- [ ] Export 4K\n\n> Keep intro under 5 seconds\n");
                s.autosave_active_note();
                s.note_view_mode = crate::state::NoteViewMode::Split;
            }),
            ("notes-preview", |s| {
                s.route = Route::Notes;
                s.note_title_edit = rune::TextEdit::new("Edit Checklist");
                s.note_body_edit = rune::TextEdit::new("# Video Plan\n\n**Hook:** Open with reaction GIF\n\n- [x] Cut A-roll\n- [ ] Add *overlays* & `LUT`\n- [ ] Export 4K\n\n> Keep intro under 5 seconds\n");
                s.note_view_mode = crate::state::NoteViewMode::Preview;
            }),
            ("collapsed-strip", |s| {
                s.premiere_open = true;
                s.dock_attached = true;
                s.config.dock_mode = config::DockMode::Right;
                s.collapsed_ui = true;
                s.shared.collapsed.store(true, std::sync::atomic::Ordering::Relaxed);
            }),
            ("palette", |s| {
                s.route = Route::Home;
                s.palette_open = true;
            }),
            ("browser", |s| s.route = Route::Browser),
            ("browser-error", |s| {
                s.route = Route::Browser;
                s.browser_error = Some(crate::browser::BrowserErrorInfo::new(
                    "Tab crashed",
                    "This page ran out of resources or crashed.",
                    false,
                ));
            }),
            ("fonts", |s| s.route = Route::Fonts),
            ("removebg", |s| s.route = Route::RemoveBg),
            ("convert", |s| s.route = Route::VideoConvert),
            ("sfx", |s| s.route = Route::Sfx),
            ("sfx-playing", |s| {
                s.route = Route::Sfx;
                s.sfx_results = vec![
                    crate::tools::sfx::SfxItem {
                        id: "d1".into(),
                        title: "Vine Boom Sound".into(),
                        mp3_url: "https://www.myinstants.com/media/sounds/vine-boom.mp3".into(),
                        page_url: "https://www.myinstants.com/en/instant/vine-boom/".into(),
                        accent_hex: Some([255, 0, 0]),
                        cached_path: None,
                        saved_path: None,
                        duration_ms: Some(2100),
                        byte_size: None,
                        sha256: None,
                    },
                    crate::tools::sfx::SfxItem {
                        id: "d2".into(),
                        title: "Bruh Sound Effect".into(),
                        mp3_url: "https://www.myinstants.com/media/sounds/bruh.mp3".into(),
                        page_url: "https://www.myinstants.com/en/instant/bruh/".into(),
                        accent_hex: Some([0, 180, 255]),
                        cached_path: None,
                        saved_path: None,
                        duration_ms: Some(1400),
                        byte_size: None,
                        sha256: None,
                    },
                ];
                s.audio_snap = crate::tools::audio_player::PlaybackSnapshot {
                    active_id: Some("d1".into()),
                    status: crate::tools::audio_player::PlaybackStatus::Playing,
                    position_ms: 950,
                    duration_ms: 2100,
                    updated_at: std::time::Instant::now(),
                    error: None,
                    ended_naturally: false,
                };
            }),
            ("music", |s| {
                s.route = Route::Music;
                s.yt_mode = crate::tools::ytdlp::YtMode::Audio;
            }),
            ("video", |s| {
                s.route = Route::Video;
                s.yt_mode = crate::tools::ytdlp::YtMode::Video;
            }),
            ("yt-log", |s| {
                s.route = Route::Music;
                s.yt_busy = true;
                s.yt_phase = "Downloading".into();
                s.yt_title = "Sample Track (Official Audio)".into();
                s.yt_progress_target = 0.62;
                s.yt_progress_display = 0.62;
                s.yt_speed = Some("4.2MiB/s".into());
                s.yt_eta = Some("00:08".into());
                s.yt_log_open = true;
                s.yt_log = vec![
                    "$ yt-dlp -x --audio-format mp3 --embed-thumbnail ...".into(),
                    "[download] 62.0% of 5.20MiB at 4.2MiB/s ETA 00:08".into(),
                ];
            }),
            ("settings", |s| {
                s.premiere_open = true;
                s.route = Route::Settings(SettingsTab::General);
            }),
            ("settings-sources", |s| {
                s.route = Route::Settings(SettingsTab::Sources);
                s.provider_health.insert(
                    "google".into(),
                    crate::providers::guard::ProviderHealth {
                        state: crate::providers::guard::HealthState::Throttled,
                        last_count: 0,
                        cooldown_until_unix: crate::providers::guard::now_unix() + 1800,
                        consecutive_throttles: 1,
                        last_ok_unix: 0,
                        message: Some("Bot/verification challenge detected — paused".into()),
                    },
                );
                s.provider_health.insert(
                    "bing".into(),
                    crate::providers::guard::ProviderHealth {
                        state: crate::providers::guard::HealthState::Ok,
                        last_count: 42,
                        cooldown_until_unix: 0,
                        consecutive_throttles: 0,
                        last_ok_unix: crate::providers::guard::now_unix(),
                        message: None,
                    },
                );
                s.config.custom_pages.push(crate::config::CustomPageSource {
                    id: "demo1".into(),
                    label: "Texture Archive".into(),
                    url: "https://example.com/free-textures".into(),
                    enabled: true,
                    match_all: false,
                });
            }),
            ("settings-browser", |s| {
                s.route = Route::Settings(SettingsTab::Browser);
            }),
            ("settings-storage", |s| {
                s.bridge_installed = false;
                s.route = Route::Settings(SettingsTab::Storage);
            }),
            ("settings-about", |s| {
                s.route = Route::Settings(SettingsTab::About);
            }),
            ("settings-dock", |s| {
                s.premiere_open = true;
                s.route = Route::Settings(SettingsTab::General);
                s.open_overlay = Some("dock-select".into());
            }),
            ("home-warn", |s| {
                s.premiere_installed = false;
                s.dismiss_ppro_warning = false;
                s.route = Route::Home;
            }),
            ("home-bridge", |s| {
                s.premiere_installed = true;
                s.bridge_installed = false;
                s.dismiss_bridge_offer = false;
                s.route = Route::Home;
            }),
            ("home-ppro-open", |s| {
                s.premiere_installed = true;
                s.premiere_open = true;
                s.route = Route::Home;
            }),
            ("sidebar", |s| {
                s.sidebar_open = true;
                s.route = Route::Settings(SettingsTab::General);
            }),
            ("zoom", |s| {
                s.config.ui_scale = 1.25;
                s.route = Route::Home;
            }),
        ],
        ..AppSpec::new("PPSidecar", (initial_width, 760.0), || unreachable!(), ui::view)
    };

    let app = App::new(spec)
        .window_options(win_opts)
        .titlebar(Titlebar::new(38.0))
        .font_smoothing(FontSmoothing::WindfoilChromium)
        .color_scheme(ColorScheme::Dark)
        .keep_running()
        .on_close_request(|s: &mut AppState, tx: &mut Tx| {
            if !s.shared.exiting.load(Ordering::Relaxed) && s.config.hide_to_tray {
                s.sync_webview(false);
                if let Some(h) = &s.app_handle {
                    h.hide();
                }
                CloseResponse::Defer
            } else {
                s.shared.exiting.store(true, Ordering::Relaxed);
                tx.quit();
                CloseResponse::Close
            }
        });

    let handle = app.handle();
    let mut state = AppState::new(cfg, shared, http, tokio_rt);
    state.persist_config = !is_headless;
    state.app_handle = Some(handle);

    app.with_state(state).run();
}
