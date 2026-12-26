use crate::state::AppState;
use crate::tools::video_convert::{
    VideoCodec, VideoFormat, VideoFps, VideoQuality, VideoResolution,
};
use crate::ui::components::{Paint, format_bytes, icon_glyph, solid_btn, tile_icon_btn};
use crate::ui::icons as ic;
use rune::{Color, Cursor, DragItem, El, ScrollSpec, col, el, row, text};
use rune_kit::{Progress, SegmentedControl, Select, SelectAppearance};

pub fn view(s: &AppState, p: Paint, _avail_w: f32, overlays: &mut Vec<El>) -> El {
    let k = p.k;

    let header = row()
        .w_full()
        .justify_between()
        .center_y()
        .gap(8.0)
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(solid_btn(
                    p,
                    "vc-add-btn",
                    Some(&ic::UPLOAD),
                    "Add Files",
                    false,
                    s.vc_busy,
                    28.0,
                    |s: &mut AppState| s.pick_vc_files(),
                ))
                .children(s.vc_ffmpeg.is_none().then(|| {
                    text("FFmpeg missing")
                        .font(p.caption())
                        .color(k.c.danger.icon)
                })),
        )
        .child(
            row()
                .gap(4.0)
                .center_y()
                .children((!s.vc_files.is_empty() && !s.vc_busy).then(|| {
                    tile_icon_btn(
                        p,
                        "vc-clear-btn",
                        "Clear",
                        &ic::TRASH_2,
                        28.0,
                        false,
                        false,
                        |s: &mut AppState| s.clear_vc_files(),
                    )
                })),
        );

    // Format bar (solid fills, tight padding, zero bright borders).
    let mut fmt_bar = row()
        .key("vc-formats")
        .w_full()
        .gap(4.0)
        .center_y()
        .scroll_x()
        .scroll_x_wheel(true);
    for fmt in VideoFormat::ALL {
        let active = s.vc_format == fmt;
        let (bg, hover_bg, fg) = if active {
            (
                k.c.bg_contrast,
                k.on(k.c.contrast_hover, k.c.bg_contrast),
                k.c.text_contrast,
            )
        } else {
            (k.c.layer_02, k.c.layer_03, k.c.text_muted)
        };
        fmt_bar = fmt_bar.child(
            row()
                .key(format!("vc-fmt-{}", fmt.ext()))
                .role("tab")
                .label(fmt.label())
                .checked(active)
                .focusable(true)
                .cursor(Cursor::Pointer)
                .h(26.0)
                .px(8.0)
                .center_y()
                .radius(k.radius.sm)
                .fill(bg)
                .hover(hover_bg)
                .press(k.c.pressed)
                .on_press(move |s: &mut AppState| s.vc_format = fmt)
                .child(text(fmt.label()).font(p.micro()).color(fg).a11y_hidden()),
        );
    }

    // Compact options bar (zero prose!)
    let codec_labels: Vec<&str> = VideoCodec::ALL.iter().map(|c| c.label()).collect();
    let res_labels: Vec<&str> = VideoResolution::ALL.iter().map(|r| r.label()).collect();
    let fps_labels: Vec<&str> = VideoFps::ALL.iter().map(|f| f.label()).collect();

    let codec_sel = Select::new("vc-codec", &codec_labels)
        .label("Codec")
        .appearance(SelectAppearance::Inline)
        .current(Some(s.vc_codec.label()))
        .open(s.is_overlay_open("vc-codec"))
        .on_toggle(|s: &mut AppState| s.toggle_overlay("vc-codec"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .on_choose(|s: &mut AppState, v, _| {
            s.vc_codec = VideoCodec::from_label(v);
            s.open_overlay = None;
        })
        .build(k, overlays);

    let res_sel = Select::new("vc-res", &res_labels)
        .label("Size")
        .appearance(SelectAppearance::Inline)
        .current(Some(s.vc_resolution.label()))
        .open(s.is_overlay_open("vc-res"))
        .on_toggle(|s: &mut AppState| s.toggle_overlay("vc-res"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .on_choose(|s: &mut AppState, v, _| {
            s.vc_resolution = VideoResolution::from_label(v);
            s.open_overlay = None;
        })
        .build(k, overlays);

    let fps_sel = Select::new("vc-fps", &fps_labels)
        .label("FPS")
        .appearance(SelectAppearance::Inline)
        .current(Some(s.vc_fps.label()))
        .open(s.is_overlay_open("vc-fps"))
        .on_toggle(|s: &mut AppState| s.toggle_overlay("vc-fps"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .on_choose(|s: &mut AppState, v, _| {
            s.vc_fps = VideoFps::from_label(v);
            s.open_overlay = None;
        })
        .build(k, overlays);

    let qual_seg = SegmentedControl::new(
        &["High", "Balanced", "Small"],
        Some(match s.vc_quality {
            VideoQuality::High => 0,
            VideoQuality::Balanced => 1,
            VideoQuality::Small => 2,
        }),
    )
    .key("vc-qual-seg")
    .label("Quality")
    .fit()
    .flat()
    .on_pick(|s: &mut AppState, i, _| {
        s.vc_quality = match i {
            0 => VideoQuality::High,
            2 => VideoQuality::Small,
            _ => VideoQuality::Balanced,
        };
    })
    .build(k);

    let mute_btn = (!s.vc_format.is_audio_only() && s.vc_format != VideoFormat::Gif).then(|| {
        tile_icon_btn(
            p,
            "vc-mute-btn",
            if s.vc_mute { "Unmute" } else { "Mute" },
            if s.vc_mute { &ic::VOLUME_X } else { &ic::VOLUME_2 },
            26.0,
            s.vc_mute,
            false,
            |s: &mut AppState| s.vc_mute = !s.vc_mute,
        )
    });

    let mut selectors = row().gap(8.0).center_y().scroll_x();
    if s.vc_format.is_video_container() && s.vc_format != VideoFormat::Webm {
        selectors = selectors.child(codec_sel);
    }
    if !s.vc_format.is_audio_only() {
        selectors = selectors.child(res_sel).child(fps_sel);
    }
    let options_card = col()
        .w_full()
        .padding(10.0)
        .gap(8.0)
        .radius(k.radius.md)
        .fill(k.c.layer_01)
        .border(p.hair, k.c.border_muted)
        .child(fmt_bar)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .gap(8.0)
                .child(qual_seg)
                .child(row().gap(4.0).center_y().child(selectors).children(mute_btn)),
        );

    // Queue list or empty drop zone
    let mut queue_col = col()
        .key("vc-queue")
        .w_full()
        .grow(1.0)
        .min_h(120.0)
        .scroll(ScrollSpec::default())
        .scroll_edge_fade(16.0)
        .gap(6.0);

    if s.vc_files.is_empty() {
        queue_col = queue_col.child(
            col()
                .key("vc-empty")
                .w_full()
                .grow(1.0)
                .min_h(160.0)
                .role("button")
                .label("Add files")
                .focusable(true)
                .cursor(Cursor::Pointer)
                .radius(k.radius.lg)
                .fill(k.c.layer_01)
                .border(p.hair, k.c.border_muted)
                .hover(k.c.hover)
                .center()
                .gap(10.0)
                .on_press(|s: &mut AppState| s.pick_vc_files())
                .child(
                    el().w(48.0)
                        .h(48.0)
                        .radius(24.0)
                        .fill(k.c.layer_02)
                        .center()
                        .child(icon_glyph(&ic::ARROW_LEFT_RIGHT, 22.0, k.c.icon_base)),
                )
                .child(text("MP4 · MOV · WebM · MKV · GIF · MP3 · WAV").font(p.caption()).color(k.c.text_muted)),
        );
    } else {
        for (idx, item) in s.vc_files.iter().enumerate() {
            let name = item
                .path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("video")
                .to_string();
            let is_active = s.vc_busy && s.vc_active_idx == idx;

            // Plain monospace metadata line (zero badges).
            let mut meta_parts = Vec::new();
            if item.probe.width > 0 && item.probe.height > 0 {
                meta_parts.push(format!("{}×{}", item.probe.width, item.probe.height));
            }
            if item.probe.fps > 1.0 {
                meta_parts.push(format!("{:.0}fps", item.probe.fps));
            }
            if item.probe.duration_secs > 0.5 {
                meta_parts.push(item.probe.duration_label());
            }
            if let Some(out_sz) = item.output_size {
                meta_parts.push(format!("{} → {}", format_bytes(item.probe.byte_size), format_bytes(out_sz)));
            } else {
                meta_parts.push(format_bytes(item.probe.byte_size));
            }
            let meta_line = meta_parts.join("  ·  ");

            let mut right_actions = row().gap(4.0).center_y();
            if let Some(out_p) = item.output_path.clone() {
                let p_str = out_p.to_string_lossy().to_string();
                right_actions = right_actions.child(tile_icon_btn(
                    p,
                    format!("vc-rev-{idx}"),
                    "Reveal",
                    &ic::FOLDER,
                    26.0,
                    false,
                    false,
                    move |s: &mut AppState| s.reveal_item_file(&p_str),
                ));
            } else if !s.vc_busy {
                right_actions = right_actions.child(tile_icon_btn(
                    p,
                    format!("vc-del-{idx}"),
                    "Remove",
                    &ic::X,
                    26.0,
                    false,
                    false,
                    move |s: &mut AppState| s.remove_vc_file(idx),
                ));
            }

            let mut card = row()
                .key(format!("vc-item-{idx}"))
                .w_full()
                .padding(10.0)
                .gap(10.0)
                .center_y()
                .justify_between()
                .radius(k.radius.md)
                .fill(if is_active { k.c.layer_02 } else { k.c.layer_01 })
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(4.0)
                        .child(
                            row()
                                .gap(6.0)
                                .center_y()
                                .child(icon_glyph(
                                    if item.done { &ic::CHECK_CIRCLE_2 } else { &ic::FILM },
                                    14.0,
                                    if item.done { k.c.success.icon } else { k.c.icon_muted },
                                ))
                                .child(text(name).font(p.label()).color(k.c.text_base).clip_x()),
                        )
                        .child(
                            text(meta_line)
                                .font(k.ty.mono)
                                .color(k.c.text_faint)
                                .clip_x(),
                        )
                        .children(item.error.as_ref().map(|err| {
                            text(err.clone())
                                .font(p.micro())
                                .color(k.c.danger.icon)
                                .clip_x()
                        })),
                )
                .child(right_actions);

            // Allow dragging completed converted output directly onto Premiere Pro timeline!
            if let Some(out_p) = item.output_path.clone() {
                card = card.cursor(Cursor::Grab).drag_out(move |_: &AppState| {
                    if out_p.exists() {
                        Some(DragItem::new().file(&out_p))
                    } else {
                        None
                    }
                });
            }

            queue_col = queue_col.child(card);
        }
    }

    let progress_bar = (s.vc_busy || s.vc_progress > 0.0).then(|| {
        let pct = (s.vc_progress * 100.0).round() as i32;
        col()
            .w_full()
            .gap(4.0)
            .child(
                Progress::new(Some(s.vc_progress))
                    .label("Converting")
                    .height(5.0)
                    .color(if !s.vc_busy && s.vc_progress >= 0.99 {
                        k.c.success.icon
                    } else {
                        Color::srgba_u8(255, 255, 255, 220)
                    })
                    .build(k),
            )
            .child(
                row()
                    .justify_between()
                    .child(text(format!("{pct}%")).font(p.micro()).color(k.c.text_muted))
                    .children(s.vc_speed.as_ref().map(|sp| {
                        text(sp.clone()).font(p.micro()).color(k.c.text_muted)
                    })),
            )
    });

    let footer = row()
        .w_full()
        .justify_between()
        .center_y()
        .gap(8.0)
        .child(
            el().grow(1.0).min_w(0.0).children(s.vc_error.as_ref().map(|e| {
                text(e.clone())
                    .font(p.caption())
                    .color(k.c.danger.icon)
                    .clip_x()
            })),
        )
        .child(
            row()
                .gap(6.0)
                .center_y()
                .children(s.vc_busy.then(|| {
                    solid_btn(
                        p,
                        "vc-cancel-btn",
                        Some(&ic::X),
                        "Cancel",
                        false,
                        false,
                        32.0,
                        |s: &mut AppState| s.cancel_vc_convert(),
                    )
                }))
                .child(solid_btn(
                    p,
                    "vc-run-btn",
                    Some(&ic::ARROW_LEFT_RIGHT),
                    format!("Convert → {}", s.vc_format.label()),
                    true,
                    s.vc_busy || s.vc_files.is_empty() || s.vc_ffmpeg.is_none(),
                    32.0,
                    |s: &mut AppState| s.start_vc_convert(),
                )),
        );

    col()
        .key("convert-view")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(k.c.surface_base)
        .padding(12.0)
        .gap(10.0)
        .child(header)
        .child(options_card)
        .child(queue_col)
        .children(progress_bar)
        .child(footer)
}
