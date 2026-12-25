use crate::cache;
use crate::state::AppState;
use crate::ui::components::{Paint, icon_glyph};
use crate::ui::icons as ic;
use rune::{El, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, TextInput};

pub const TOOLBAR_H: f32 = 42.0;
pub const DOWNLOADS_BAR_H: f32 = 34.0;

pub fn view(s: &AppState, p: Paint) -> El {
    let k = p.k;

    let url_input = TextInput::new(&s.browser_url)
        .width(None)
        .placeholder("Enter URL or search…")
        .on_edit(|s: &mut AppState| &mut s.browser_url)
        .on_submit(|s: &mut AppState, _| s.navigate_browser())
        .build(k)
        .key("browser-url-input");

    let toolbar = row()
        .key("browser-toolbar")
        .w_full()
        .h(TOOLBAR_H)
        .px(8.0)
        .gap(4.0)
        .center_y()
        .fill(k.c.bg_base)
        .border_sides([0.0, 0.0, p.hair, 0.0], k.c.border_muted)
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
        .child(el().grow(1.0).min_w(60.0).pl(4.0).pr(2.0).child(url_input))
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
            IconButton::new(&ic::LOCK)
                .label("Import cookies")
                .help("Import cookies from a browser")
                .variant(IconButtonVariant::Ghost)
                .control_size(ControlSize::Large)
                .on_press(|s: &mut AppState, tx: &mut Tx| {
                    s.navigate(crate::state::Route::Settings(crate::state::SettingsTab::Browser), tx);
                })
                .build(k)
                .key("br-cookies"),
        )
        .child(
            IconButton::new(&ic::FOLDER)
                .label("Downloads")
                .help("Open Downloads folder in Explorer")
                .variant(IconButtonVariant::Ghost)
                .control_size(ControlSize::Large)
                .on_press(|s: &mut AppState| {
                    let dir = cache::resolve_downloads_dir(s.config.override_root_opt());
                    if let Err(e) = cache::open_folder_sync(&dir) {
                        s.show_toast(e, true);
                    }
                })
                .build(k)
                .key("br-folder"),
        );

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
            let vis = s.route == crate::state::Route::Browser && !s.collapsed_ui;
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

    let downloads_bar = (!s.browser_downloads.is_empty()).then(|| {
        let latest = &s.browser_downloads[0];
        let pth = latest.local_path.clone();
        row()
            .key("browser-downloads-bar")
            .w_full()
            .h(DOWNLOADS_BAR_H)
            .px(12.0)
            .center_y()
            .justify_between()
            .fill(k.c.bg_base)
            .border_sides([p.hair, 0.0, 0.0, 0.0], k.c.border_muted)
            .child(
                row()
                    .gap(6.0)
                    .center_y()
                    .child(icon_glyph(&ic::DOWNLOAD, 13.0, k.c.success.icon))
                    .child(
                        text(format!("Downloaded: {}", latest.file_name))
                            .font(p.caption())
                            .color(k.c.text_base),
                    ),
            )
            .child(
                Button::new("Reveal")
                    .variant(ButtonVariant::Ghost)
                    .icon(&ic::FOLDER)
                    .control_size(ControlSize::Small)
                    .help("Show downloaded file in Explorer")
                    .on_press(move |s: &mut AppState| s.reveal_item_file(&pth))
                    .build(k)
                    .key("br-reveal-latest"),
            )
    });

    col()
        .key("browser-view")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(toolbar)
        .child(viewport_placeholder)
        .children(downloads_bar)
}
