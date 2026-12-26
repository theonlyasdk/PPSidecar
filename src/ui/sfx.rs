use crate::cache;
use crate::state::AppState;
use crate::tools::sfx;
use crate::ui::components::{Paint, icon_glyph, solid_btn, tile_icon_btn};
use crate::ui::icons as ic;
use rune::{Color, Cursor, DragItem, El, ScrollSpec, col, el, row, text};
use rune_kit::{Spinner, TextInput};

const ROW_H: f32 = 42.0;

pub fn view(s: &AppState, p: Paint, avail_w: f32, overlays: &mut Vec<El>) -> El {
    let k = p.k;

    if let Some(modal) = s.item_info_dialog.as_ref() {
        overlays.push(crate::ui::components::item_info_overlay(s, p, modal));
    }

    let search_btn = el()
        .key("sfx-search-btn")
        .role("button")
        .label("Search")
        .help("Search Myinstants")
        .focusable(true)
        .cursor(Cursor::Pointer)
        .w(24.0)
        .h(24.0)
        .center()
        .radius(k.radius.sm)
        .fill(k.c.bg_contrast)
        .hover(k.on(k.c.contrast_hover, k.c.bg_contrast))
        .press(k.c.pressed)
        .on_press(|s: &mut AppState| s.start_sfx_search(false))
        .child(if s.sfx_loading {
            Spinner::new().size(12.0).build(k)
        } else {
            icon_glyph(&ic::SEARCH, 13.0, k.c.text_contrast)
        });

    let search_input = TextInput::new(&s.sfx_query)
        .width(None)
        .height(36.0)
        .leading_icon(&ic::SEARCH)
        .leading_icon_size(14.0)
        .trailing(search_btn)
        .placeholder("Search Myinstants…")
        .on_edit(|s: &mut AppState| &mut s.sfx_query)
        .on_submit(|s: &mut AppState, _| s.start_sfx_search(false))
        .build(k)
        .key("sfx-search-input");

    let folder_btn = tile_icon_btn(
        p,
        "sfx-folder-btn",
        "Open SFX folder",
        &ic::FOLDER,
        36.0,
        false,
        false,
        |s: &mut AppState| {
            let dir = sfx::sfx_downloads_dir(s.config.override_root_opt());
            if let Err(e) = cache::open_folder_sync(&dir) {
                s.show_toast(e, true);
            }
        },
    );

    let morph_t = s.search_morph_t();
    let top_bar = row()
        .key("sfx-topbar")
        .w_full()
        .px(12.0)
        .pt(12.0)
        .pb(10.0)
        .gap(6.0)
        .center_y()
        .border_sides([0.0, 0.0, p.hair, 0.0], k.c.border_muted)
        .child(el().grow(1.0).min_w(0.0).child(search_input))
        .child(
            el().opacity(morph_t)
                .child(folder_btn),
        );

    let measured_list_w = rune::memo::layout_with("sfx-list", |r| {
        if r[2].is_finite() && r[2] > 0.0 { r[2].to_bits() } else { 0 }
    })
    .filter(|&b| b != 0)
    .map(f32::from_bits)
    .unwrap_or_else(|| avail_w.max(120.0));

    // Full-width zebra list view — zero card background, zero row borders, edge-to-edge.
    let mut list_col = col()
        .key("sfx-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(0.0)
        .scroll(ScrollSpec::default())
        .scroll_edge_fade(14.0);

    if s.sfx_loading && s.sfx_results.is_empty() {
        list_col = list_col.child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(160.0)
                .center()
                .gap(8.0)
                .child(Spinner::new().size(20.0).build(k)),
        );
    } else if let Some(err) = s.sfx_error.as_ref().filter(|_| s.sfx_results.is_empty()) {
        list_col = list_col.child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(160.0)
                .px(16.0)
                .gap(10.0)
                .center()
                .child(icon_glyph(&ic::ALERT_CIRCLE, 26.0, k.c.danger.icon))
                .child(text(err.clone()).font(p.caption()).color(k.c.text_muted).wrap())
                .child(solid_btn(
                    p,
                    "sfx-retry-btn",
                    Some(&ic::REFRESH_CW),
                    "Retry",
                    false,
                    false,
                    28.0,
                    |s: &mut AppState| s.start_sfx_search(false),
                )),
        );
    } else if s.sfx_results.is_empty() {
        list_col = list_col.child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(160.0)
                .gap(8.0)
                .center()
                .child(icon_glyph(&ic::VOLUME_2, 28.0, k.c.icon_muted))
                .child(text("No sounds found").font(p.caption()).color(k.c.text_muted)),
        );
    } else {
        for (idx, item) in s.sfx_results.iter().enumerate() {
            let is_active = s.audio_snap.is_active(&item.id);
            let is_playing = s.audio_snap.is_playing(&item.id);
            let is_fetching = s.sfx_fetching_id.as_deref() == Some(item.id.as_str());
            let is_saving = s.sfx_saving_id.as_deref() == Some(item.id.as_str());
            let is_saved = item.saved_path.is_some();

            let (progress, prog_alpha) = s.sfx_display_progress(&item.id);
            let show_prog = prog_alpha > 0.005 && progress > 0.001;

            let zebra_bg = if idx % 2 == 1 {
                Color::srgba_u8(255, 255, 255, 8)
            } else {
                Color::TRANSPARENT
            };

            let (play_fill, playhead_col) = accent_progress_colors(item.accent_hex, is_playing);

            let id_play = item.id.clone();
            let id_save = item.id.clone();

            let play_btn_bg = if is_playing {
                k.c.bg_contrast
            } else if is_active {
                k.c.layer_03
            } else {
                k.c.layer_02
            };
            let play_btn_fg = if is_playing {
                k.c.text_contrast
            } else {
                k.c.text_base
            };

            let play_inner = if is_fetching {
                Spinner::new().size(12.0).build(k)
            } else {
                icon_glyph(
                    if is_playing {
                        &ic::PAUSE_FILLED
                    } else {
                        &ic::PLAY_FILLED
                    },
                    12.0,
                    play_btn_fg,
                )
            };

            let play_btn = el()
                .key(format!("sfx-play-{idx}"))
                .role("button")
                .label(if is_playing { "Pause" } else { "Play" })
                .focusable(true)
                .cursor(Cursor::Pointer)
                .w(28.0)
                .h(28.0)
                .center()
                .radius(k.radius.sm)
                .fill(play_btn_bg)
                .hover(if is_playing {
                    k.on(k.c.contrast_hover, k.c.bg_contrast)
                } else {
                    k.c.layer_03
                })
                .press(k.c.pressed)
                .on_press(move |s: &mut AppState| s.toggle_sfx_play(&id_play))
                .child(play_inner);

            let dur_label = if is_active && s.audio_snap.duration_ms > 0 {
                let cur = sfx::format_duration_ms(s.audio_snap.display_position_ms());
                let tot = sfx::format_duration_ms(s.audio_snap.duration_ms);
                Some(format!("{cur} / {tot}"))
            } else {
                item.duration_ms.map(sfx::format_duration_ms)
            };

            let save_inner = if is_saving {
                Spinner::new().size(12.0).build(k)
            } else {
                icon_glyph(
                    if is_saved { &ic::CHECK } else { &ic::DOWNLOAD },
                    13.0,
                    if is_saved { k.c.success.icon } else { k.c.text_base },
                )
            };

            let save_btn = el()
                .key(format!("sfx-save-{idx}"))
                .role("button")
                .label(if is_saved { "Saved" } else { "Save MP3" })
                .help("Save to Downloads/SFX")
                .focusable(true)
                .cursor(Cursor::Pointer)
                .w(26.0)
                .h(26.0)
                .center()
                .radius(k.radius.sm)
                .fill(k.c.layer_02)
                .hover(k.c.layer_03)
                .press(k.c.pressed)
                .on_press(move |s: &mut AppState| s.save_sfx_item(&id_save))
                .child(save_inner);

            let reveal_btn = item.saved_path.clone().map(|sp| {
                let sp_str = sp.to_string_lossy().to_string();
                tile_icon_btn(
                    p,
                    format!("sfx-rev-{idx}"),
                    "Reveal file",
                    &ic::FOLDER,
                    26.0,
                    false,
                    false,
                    move |s: &mut AppState| s.reveal_item_file(&sp_str),
                )
            });

            // Progress fill layer painted directly behind the row content (edge-to-edge, fades out on stop).
            let bg_progress = show_prog.then(|| {
                let fill_w = (measured_list_w * progress).clamp(2.0, measured_list_w);
                let head_visible = progress < 0.998;
                el().key(format!("sfx-prog-{idx}"))
                    .pin(Some(0.0), Some(0.0), None, Some(0.0))
                    .w(fill_w)
                    .opacity(prog_alpha)
                    .fill(play_fill)
                    .a11y_hidden()
                    .children(head_visible.then(|| {
                        el().pin(None, Some(0.0), Some(0.0), Some(0.0))
                            .w(1.5)
                            .fill(playhead_col)
                            .a11y_hidden()
                    }))
            });

            let drag_item = item.clone();
            let dbl_item = item.clone();
            let row_key = format!("sfx-row-{idx}");
            let r = el()
                .key(row_key.clone())
                .w_full()
                .h(ROW_H)
                .fill(zebra_bg)
                .hover(k.c.hover)
                .cursor(Cursor::Grab)
                .on_double_press(move |s: &mut AppState| {
                    s.open_sfx_info(dbl_item.clone(), &row_key);
                })
                .drag_out(move |s: &AppState| {
                    s.cache_sfx_for_drag_sync(&drag_item)
                        .map(|p| DragItem::new().file(&p))
                })
                .on_drag_start(|s: &mut AppState, _| {
                    s.shared
                        .dragging
                        .store(true, std::sync::atomic::Ordering::Relaxed);
                })
                .on_drag_end(|s: &mut AppState, _, _| {
                    s.shared
                        .dragging
                        .store(false, std::sync::atomic::Ordering::Relaxed);
                    if let Ok(mut g) = s.shared.dock_rt.lock() {
                        g.leave_since = Some(std::time::Instant::now());
                    }
                })
                .children(bg_progress)
                .child(
                    row()
                        .w_full()
                        .h_full()
                        .px(10.0)
                        .gap(10.0)
                        .center_y()
                        .child(play_btn)
                        .child(
                            el().grow(1.0)
                                .min_w(0.0)
                                .clip_x()
                                .child(
                                    text(item.title.clone())
                                        .font(p.label())
                                        .color(if is_active {
                                            k.c.text_base
                                        } else {
                                            k.c.text_muted
                                        })
                                        .a11y_hidden(),
                                ),
                        )
                        .children(dur_label.map(|dl| {
                            text(dl)
                                .font(k.ty.mono)
                                .color(if is_active {
                                    k.c.text_base
                                } else {
                                    k.c.text_faint
                                })
                                .a11y_hidden()
                        }))
                        .child(
                            row()
                                .gap(4.0)
                                .center_y()
                                .child(save_btn)
                                .children(reveal_btn),
                        ),
                );

            list_col = list_col.child(r);
        }

        if s.sfx_has_more {
            list_col = list_col.child(
                row()
                    .w_full()
                    .py(10.0)
                    .center()
                    .child(solid_btn(
                        p,
                        "sfx-load-more",
                        None,
                        if s.sfx_loading_more { "Loading…" } else { "Load more" },
                        false,
                        s.sfx_loading_more,
                        28.0,
                        |s: &mut AppState| s.start_sfx_search(true),
                    )),
            );
        }
    }

    col()
        .key("sfx-view")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(k.c.surface_base)
        .child(top_bar)
        .child(list_col)
}

fn accent_progress_colors(accent_hex: Option<[u8; 3]>, is_playing: bool) -> (Color, Color) {
    if let Some([r, g, b]) = accent_hex {
        // Blend dark button colors slightly toward white so progress stays legible on dark UI.
        let rr = ((r as u16 * 3 + 255) / 4) as u8;
        let gg = ((g as u16 * 3 + 255) / 4) as u8;
        let bb = ((b as u16 * 3 + 255) / 4) as u8;
        (
            Color::srgba_u8(rr, gg, bb, if is_playing { 42 } else { 26 }),
            Color::srgba_u8(rr, gg, bb, if is_playing { 165 } else { 95 }),
        )
    } else {
        (
            Color::srgba_u8(255, 255, 255, if is_playing { 30 } else { 18 }),
            Color::srgba_u8(255, 255, 255, if is_playing { 145 } else { 75 }),
        )
    }
}
