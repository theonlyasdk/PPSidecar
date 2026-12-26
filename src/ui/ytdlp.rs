use crate::cache;
use crate::state::AppState;
use crate::tools::sfx;
use crate::tools::ytdlp::{
    self, MediaLinkKind, YtAudioFormat, YtFinishedItem, YtMode, YtVideoContainer, YtVideoQuality,
};
use crate::ui::components::{Paint, format_bytes, icon_glyph, solid_btn, tile_icon_btn};
use crate::ui::icons as ic;
use rune::{Color, Cursor, DragItem, El, ScrollSpec, SurfaceFit, col, el, row, text};
use rune_kit::{Spinner, TextInput};

const WAVE_BAR_W: f32 = 4.0;
const WAVE_BAR_GAP: f32 = 4.0;

pub fn view(s: &AppState, p: Paint, _avail_w: f32, overlays: &mut Vec<El>) -> El {
    let k = p.k;

    if s.yt_log_open {
        overlays.push(log_popup_overlay(s, p));
    }
    if let Some(existing) = s.yt_confirm_redl.as_ref() {
        overlays.push(confirm_redownload_overlay(p, existing));
    }
    if let Some(modal) = s.item_info_dialog.as_ref() {
        overlays.push(crate::ui::components::item_info_overlay(s, p, modal));
    }

    let link_kind = ytdlp::detect_media_link_kind(&s.yt_url.text);
    let effective_mode = if link_kind == Some(MediaLinkKind::YouTubeMusic) {
        YtMode::Audio
    } else {
        s.yt_mode
    };

    let url_input = TextInput::new(&s.yt_url)
        .width(None)
        .height(36.0)
        .leading_icon(&ic::LINK)
        .leading_icon_size(14.0)
        .placeholder("Paste link…")
        .on_edit(|s: &mut AppState| &mut s.yt_url)
        .on_submit(|s: &mut AppState, _| s.start_yt_download())
        .build(k)
        .key("yt-url-input");

    let paste_btn = tile_icon_btn(
        p,
        "yt-paste-btn",
        "Paste link",
        &ic::CLIPBOARD_PASTE,
        36.0,
        false,
        s.yt_busy,
        |s: &mut AppState| s.paste_yt_url(),
    );

    let main_action_btn = if s.yt_busy {
        solid_btn(
            p,
            "yt-cancel-btn",
            Some(&ic::X),
            "Cancel",
            false,
            false,
            36.0,
            |s: &mut AppState| s.cancel_yt_download(),
        )
    } else {
        solid_btn(
            p,
            "yt-dl-btn",
            Some(&ic::DOWNLOAD),
            "Download",
            true,
            s.yt_installing,
            36.0,
            |s: &mut AppState| s.start_yt_download(),
        )
    };

    let morph_t = s.search_morph_t();
    let composer = row()
        .key("yt-composer")
        .w_full()
        .gap(6.0)
        .center_y()
        .child(el().grow(1.0).min_w(0.0).child(url_input))
        .child(
            row()
                .gap(6.0)
                .center_y()
                .opacity(morph_t)
                .child(paste_btn)
                .child(main_action_btn),
        );

    // Compact mode & format controls — auto-hides Video options for YouTube Music links.
    let show_mode_toggle = link_kind != Some(MediaLinkKind::YouTubeMusic);
    let mode_toggle = row()
        .gap(3.0)
        .center_y()
        .child(option_btn(
            p,
            "yt-mode-audio",
            "Audio",
            effective_mode == YtMode::Audio,
            |s: &mut AppState| s.yt_mode = YtMode::Audio,
        ))
        .child(option_btn(
            p,
            "yt-mode-video",
            "Video",
            effective_mode == YtMode::Video,
            |s: &mut AppState| s.yt_mode = YtMode::Video,
        ));

    let mut fmt_row = row().gap(3.0).center_y().scroll_x().scroll_x_wheel(true);
    match effective_mode {
        YtMode::Audio => {
            for fmt in YtAudioFormat::ALL {
                let active = s.yt_audio_format == fmt;
                fmt_row = fmt_row.child(option_btn(
                    p,
                    format!("yt-afmt-{}", fmt.cli()),
                    fmt.label(),
                    active,
                    move |s: &mut AppState| s.yt_audio_format = fmt,
                ));
            }
        }
        YtMode::Video => {
            for q in YtVideoQuality::ALL {
                let active = s.yt_video_quality == q;
                fmt_row = fmt_row.child(option_btn(
                    p,
                    format!("yt-vq-{}", q.label().to_lowercase()),
                    q.label(),
                    active,
                    move |s: &mut AppState| s.yt_video_quality = q,
                ));
            }
            fmt_row = fmt_row.child(el().w(1.0).h(14.0).mx(3.0).fill(k.c.border_muted));
            for c in YtVideoContainer::ALL {
                let active = s.yt_video_container == c;
                fmt_row = fmt_row.child(option_btn(
                    p,
                    format!("yt-vc-{}", c.cli()),
                    c.label(),
                    active,
                    move |s: &mut AppState| s.yt_video_container = c,
                ));
            }
        }
    }

    let log_btn = solid_btn(
        p,
        "yt-log-btn",
        Some(&ic::TERMINAL),
        "Log",
        false,
        false,
        28.0,
        |s: &mut AppState| {
            s.yt_log_open = !s.yt_log_open;
            s.sync_webview(false);
        },
    );

    let mut left_group = row().grow(1.0).min_w(0.0).gap(6.0).center_y();
    if show_mode_toggle {
        left_group = left_group
            .child(mode_toggle)
            .child(el().w(1.0).h(14.0).fill(k.c.border_muted));
    }
    left_group = left_group.child(el().grow(1.0).min_w(0.0).child(fmt_row));

    let controls_bar = row()
        .key("yt-controls")
        .w_full()
        .gap(6.0)
        .center_y()
        .justify_between()
        .child(left_group)
        .child(log_btn);

    // Inline yt-dlp setup prompt only when confirmed missing (never flashes during startup probe).
    let missing_bar = (s.tools_probe_done && s.yt_bin.is_none() && !s.yt_installing).then(|| {
        row()
            .key("yt-missing-bar")
            .w_full()
            .px(10.0)
            .py(8.0)
            .gap(8.0)
            .center_y()
            .justify_between()
            .radius(k.radius.md)
            .fill(k.c.layer_01)
            .child(
                row()
                    .gap(8.0)
                    .center_y()
                    .child(icon_glyph(&ic::ALERT_TRIANGLE, 14.0, k.c.warning.icon))
                    .child(text("yt-dlp not installed").font(p.caption()).color(k.c.text_base)),
            )
            .child(solid_btn(
                p,
                "yt-install-btn",
                Some(&ic::DOWNLOAD),
                "Install yt-dlp",
                true,
                false,
                26.0,
                |s: &mut AppState| s.install_ytdlp(),
            ))
    });

    // Creative animated waveform download progress visualizer.
    let show_progress = s.yt_busy
        || s.yt_installing
        || s.yt_progress_display > 0.005
        || s.yt_error.is_some();

    let progress_stage = show_progress.then(|| waveform_progress_panel(s, p, _avail_w));

    // Finished files list (drag-and-drop ready, cover art / thumbnail or fallback icon).
    let mut files_col = col()
        .key("yt-finished-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(6.0)
        .scroll(ScrollSpec::default())
        .scroll_edge_fade(14.0);

    if s.yt_finished.is_empty() && !show_progress {
        files_col = files_col.child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(160.0)
                .gap(8.0)
                .center()
                .child(icon_glyph(
                    if s.yt_mode == YtMode::Audio {
                        &ic::MUSIC
                    } else {
                        &ic::VIDEO
                    },
                    30.0,
                    k.c.icon_muted,
                ))
                .child(
                    text(if s.yt_mode == YtMode::Audio {
                        "Paste link to grab audio"
                    } else {
                        "Paste link to grab video"
                    })
                    .font(p.caption())
                    .color(k.c.text_muted),
                ),
        );
    } else {
        files_col = files_col.child(
            text("Recent")
                .font(p.micro())
                .color(k.c.text_faint),
        );
        let measured_w = rune::memo::layout_with("yt-finished-list", |r| {
            if r[2].is_finite() && r[2] > 0.0 { r[2].to_bits() } else { 0 }
        })
        .filter(|&b| b != 0)
        .map(f32::from_bits)
        .unwrap_or((_avail_w - 24.0).max(160.0));

        for (idx, (item, cover_img)) in s.yt_finished.iter().enumerate() {
            let is_playing = s.audio_snap.is_playing(&item.id);
            let is_active = s.audio_snap.is_active(&item.id);
            let (prog, prog_alpha) = s.sfx_display_progress(&item.id);
            let show_prog = prog_alpha > 0.005 && prog > 0.001;

            let thumb_el = if let Some(img) = cover_img {
                el().w(50.0)
                    .h(50.0)
                    .radius(k.radius.sm)
                    .clip_rounded(k.radius.sm)
                    .fill(k.c.layer_02)
                    .pixels_fit(img.pixels(), SurfaceFit::Fill)
                    .a11y_hidden()
            } else {
                el().w(50.0)
                    .h(50.0)
                    .radius(k.radius.sm)
                    .fill(k.c.layer_02)
                    .center()
                    .child(icon_glyph(
                        if item.is_audio { &ic::MUSIC } else { &ic::FILM },
                        20.0,
                        k.c.icon_muted,
                    ))
                    .a11y_hidden()
            };

            let mut meta_parts = vec![item.ext.clone(), format_bytes(item.byte_size)];
            if is_active && s.audio_snap.duration_ms > 0 {
                meta_parts.push(format!(
                    "{} / {}",
                    sfx::format_duration_ms(s.audio_snap.display_position_ms()),
                    sfx::format_duration_ms(s.audio_snap.duration_ms),
                ));
            } else if let Some(dur) = item.duration_secs {
                meta_parts.push(sfx::format_duration_ms((dur * 1000.0).round() as u64));
            }
            let meta_line = meta_parts.join("  ·  ");

            let play_btn = item.is_audio.then(|| {
                let id_p = item.id.clone();
                tile_icon_btn(
                    p,
                    format!("yt-play-{idx}"),
                    if is_playing { "Pause" } else { "Play" },
                    if is_playing {
                        &ic::PAUSE_FILLED
                    } else {
                        &ic::PLAY_FILLED
                    },
                    26.0,
                    is_active,
                    false,
                    move |s: &mut AppState| s.toggle_yt_preview_play(&id_p),
                )
            });

            let rev_path = item.path.to_string_lossy().to_string();
            let rev_btn = tile_icon_btn(
                p,
                format!("yt-rev-{idx}"),
                "Reveal file",
                &ic::FOLDER,
                26.0,
                false,
                false,
                move |s: &mut AppState| s.reveal_item_file(&rev_path),
            );

            let del_btn = tile_icon_btn(
                p,
                format!("yt-rm-{idx}"),
                "Remove",
                &ic::X,
                26.0,
                false,
                false,
                move |s: &mut AppState| s.remove_yt_finished(idx),
            );

            let bg_progress = show_prog.then(|| {
                let fill_w = (measured_w * prog).clamp(2.0, measured_w);
                el().key(format!("yt-prog-{idx}"))
                    .pin(Some(0.0), Some(0.0), None, Some(0.0))
                    .w(fill_w)
                    .opacity(prog_alpha)
                    .fill(Color::srgba_u8(255, 255, 255, if is_playing { 28 } else { 16 }))
                    .a11y_hidden()
                    .children((prog < 0.998).then(|| {
                        el().pin(None, Some(0.0), Some(0.0), Some(0.0))
                            .w(1.5)
                            .fill(Color::srgba_u8(255, 255, 255, if is_playing { 140 } else { 72 }))
                            .a11y_hidden()
                    }))
            });

            let drag_path = item.path.clone();
            let row_key = format!("yt-item-{idx}");
            let dbl_item = item.clone();
            let dbl_cover = cover_img.clone();
            let card = el()
                .key(row_key.clone())
                .w_full()
                .radius(k.radius.md)
                .clip_rounded(k.radius.md)
                .fill(k.c.layer_01)
                .hover(k.c.layer_02)
                .cursor(Cursor::Grab)
                .on_double_press(move |s: &mut AppState| {
                    s.open_yt_info(dbl_item.clone(), dbl_cover.clone(), &row_key);
                })
                .drag_out(move |_: &AppState| {
                    if drag_path.exists() {
                        Some(DragItem::new().file(&drag_path))
                    } else {
                        None
                    }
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
                        .padding(8.0)
                        .gap(10.0)
                        .center_y()
                        .child(thumb_el)
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(4.0)
                                .child(
                                    text(item.title.clone())
                                        .font(p.label())
                                        .color(k.c.text_base)
                                        .clip_x()
                                        .a11y_hidden(),
                                )
                                .child(
                                    text(meta_line)
                                        .font(k.ty.mono)
                                        .color(k.c.text_faint)
                                        .a11y_hidden(),
                                ),
                        )
                        .child(
                            row()
                                .gap(4.0)
                                .center_y()
                                .children(play_btn)
                                .child(rev_btn)
                                .child(del_btn),
                        ),
                );

            files_col = files_col.child(card);
        }
    }

    let footer = row()
        .w_full()
        .justify_between()
        .center_y()
        .child(
            text(if s.yt_bin.is_some() {
                "yt-dlp ready"
            } else {
                "yt-dlp missing"
            })
            .font(p.micro())
            .color(k.c.text_faint),
        )
        .child(solid_btn(
            p,
            "yt-folder-btn",
            Some(&ic::FOLDER),
            "Folder",
            false,
            false,
            26.0,
            |s: &mut AppState| {
                let dir = ytdlp::ytdlp_output_dir(s.yt_mode, s.config.override_root_opt());
                if let Err(e) = cache::open_folder_sync(&dir) {
                    s.show_toast(e, true);
                }
            },
        ));

    col()
        .key("ytdlp-view")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(k.c.surface_base)
        .padding(12.0)
        .gap(10.0)
        .child(composer)
        .child(controls_bar)
        .children(missing_bar)
        .children(progress_stage)
        .child(files_col)
        .child(footer)
}

fn option_btn<F>(
    p: Paint,
    key: impl Into<String>,
    label: &'static str,
    active: bool,
    on_press: F,
) -> El
where
    F: Fn(&mut AppState) + 'static,
{
    let k = p.k;
    let (bg, hover_bg, fg) = if active {
        (k.c.bg_contrast, k.on(k.c.contrast_hover, k.c.bg_contrast), k.c.text_contrast)
    } else {
        (k.c.layer_02, k.c.layer_03, k.c.text_muted)
    };
    row()
        .key(key.into())
        .role("tab")
        .label(label)
        .checked(active)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .h(28.0)
        .px(8.0)
        .center_y()
        .radius(k.radius.sm)
        .fill(bg)
        .hover(hover_bg)
        .press(k.c.pressed)
        .on_press(on_press)
        .child(text(label).font(p.micro()).color(fg).a11y_hidden())
}

fn waveform_progress_panel(s: &AppState, p: Paint, avail_w: f32) -> El {
    let k = p.k;
    let active = s.yt_busy || s.yt_installing;
    let failed = !active && s.yt_error.is_some();
    let prog = s.yt_progress_display.clamp(0.0, 1.0);
    let pct = (prog * 100.0).round() as i32;
    let t = s.yt_wave_epoch.elapsed().as_secs_f32();

    let mut readout = vec![format!("{pct}%")];
    if let Some(sp) = &s.yt_speed {
        readout.push(sp.clone());
    }
    if let Some(eta) = &s.yt_eta {
        readout.push(format!("ETA {eta}"));
    }
    let readout_str = readout.join("  ·  ");

    let phase_label = if !s.yt_phase.is_empty() {
        s.yt_phase.clone()
    } else if failed {
        "Failed".into()
    } else {
        "Idle".into()
    };

    // Fixed-width, evenly spaced harmonic equalizer bars (zero fractional sub-pixel drift).
    let fallback_w = (avail_w - 48.0).clamp(160.0, 560.0);
    let wave_w = rune::memo::layout_with("yt-wave-bars", |r| {
        if r[2].is_finite() && r[2] > 0.0 { r[2].to_bits() } else { 0 }
    })
    .filter(|&b| b != 0)
    .map(f32::from_bits)
    .unwrap_or(fallback_w);
    let pitch = WAVE_BAR_W + WAVE_BAR_GAP;
    let bar_count = (((wave_w + WAVE_BAR_GAP) / pitch).floor() as usize).clamp(16, 96);

    let mut bars = row()
        .key("yt-wave-bars")
        .w_full()
        .h(38.0)
        .gap(WAVE_BAR_GAP)
        .center();

    let frontier = (prog * bar_count as f32).floor() as usize;
    for i in 0..bar_count {
        let fi = i as f32;
        let norm = fi / bar_count.max(1) as f32;
        let base_shape = 0.24
            + 0.44 * ((fi * 0.46).sin().abs())
            + 0.24 * ((fi * 1.07 + 0.8).cos().abs());
        let wave_mod = if active {
            let ripple = ((fi * 0.42 - t * 5.0).sin() * 0.5 + 0.5) * 0.44
                + ((fi * 0.84 - t * 2.8).cos() * 0.5 + 0.5) * 0.24;
            (base_shape * 0.56 + ripple).clamp(0.18, 1.0)
        } else {
            base_shape.clamp(0.18, 0.86)
        };
        let is_done = norm < prog;
        let is_head = active && i == frontier.min(bar_count - 1);
        let h_px = if is_head {
            (wave_mod * 34.0 + 4.0).clamp(10.0, 38.0)
        } else {
            (wave_mod * 32.0).clamp(6.0, 34.0)
        }
        .round();
        let col = if failed {
            if is_done {
                k.c.danger.icon
            } else {
                Color::srgba_u8(255, 255, 255, 26)
            }
        } else if is_head {
            Color::srgba_u8(255, 255, 255, 255)
        } else if is_done {
            Color::srgba_u8(238, 238, 238, 215)
        } else {
            Color::srgba_u8(255, 255, 255, 34)
        };
        bars = bars.child(
            el().w(WAVE_BAR_W)
                .h(h_px)
                .radius(WAVE_BAR_W * 0.5)
                .fill(col)
                .a11y_hidden(),
        );
    }

    // Deterministic width bar using percentage via row split (avoids hard-coded pixels).
    let fill_flex = prog.clamp(0.0, 1.0);
    let rem_flex = (1.0 - fill_flex).max(0.0);
    let prog_line = row()
        .w_full()
        .h(2.0)
        .radius(1.0)
        .fill(Color::srgba_u8(255, 255, 255, 24))
        .child(
            el().grow(fill_flex)
                .h_full()
                .radius(1.0)
                .fill(if failed {
                    k.c.danger.icon
                } else {
                    Color::srgba_u8(250, 250, 250, 235)
                })
                .a11y_hidden(),
        )
        .child(el().grow(rem_flex).h_full().a11y_hidden());

    let err_row = failed.then(|| {
        let msg = s.yt_error.clone().unwrap_or_else(|| "Download failed".into());
        let err_copied = s.yt_err_copied_at.is_some();
        row()
            .key("yt-err-row")
            .w_full()
            .gap(8.0)
            .center_y()
            .justify_between()
            .child(
                el().grow(1.0)
                    .min_w(0.0)
                    .child(text(msg).font(p.caption()).color(k.c.danger.icon).wrap()),
            )
            .child(solid_btn(
                p,
                "yt-err-copy",
                Some(if err_copied { &ic::CHECK } else { &ic::COPY }),
                if err_copied { "Copied" } else { "Copy" },
                false,
                false,
                26.0,
                |s: &mut AppState| s.copy_yt_error(),
            ))
    });

    let title_line = (!failed && !s.yt_title.is_empty()).then(|| {
        text(s.yt_title.clone())
            .font(p.micro())
            .color(k.c.text_faint)
            .clip_x()
    });

    col()
        .key("yt-progress-stage")
        .w_full()
        .padding(12.0)
        .gap(8.0)
        .radius(k.radius.md)
        .fill(k.c.layer_01)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .gap(8.0)
                .child(
                    row()
                        .gap(6.0)
                        .center_y()
                        .children(active.then(|| Spinner::new().size(12.0).build(k)))
                        .child(
                            text(phase_label)
                                .font(p.caption())
                                .color(if failed { k.c.danger.icon } else { k.c.text_base }),
                        ),
                )
                .child(text(readout_str).font(k.ty.mono).color(k.c.text_muted)),
        )
        .child(bars)
        .child(prog_line)
        .children(title_line)
        .children(err_row)
}

fn confirm_redownload_overlay(p: Paint, existing: &YtFinishedItem) -> El {
    let k = p.k;
    let rev_path = existing.path.to_string_lossy().to_string();
    let card = col()
        .key("yt-redl-card")
        .w_full()
        .max_w(380.0)
        .padding(16.0)
        .gap(12.0)
        .radius(k.radius.lg)
        .fill(k.c.bg_deep)
        .border(p.hair, k.c.border_base)
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(icon_glyph(&ic::ALERT_CIRCLE, 16.0, k.c.warning.icon))
                .child(text("Already downloaded").font(p.label()).color(k.c.text_base)),
        )
        .child(
            text(format!("{} ({})", existing.title, existing.ext))
                .font(p.caption())
                .color(k.c.text_muted)
                .wrap(),
        )
        .child(
            row()
                .w_full()
                .gap(6.0)
                .justify_end()
                .center_y()
                .child(solid_btn(
                    p,
                    "yt-redl-cancel",
                    None,
                    "Cancel",
                    false,
                    false,
                    28.0,
                    |s: &mut AppState| s.yt_confirm_redl = None,
                ))
                .child(solid_btn(
                    p,
                    "yt-redl-open",
                    Some(&ic::FOLDER),
                    "Reveal",
                    false,
                    false,
                    28.0,
                    move |s: &mut AppState| {
                        s.yt_confirm_redl = None;
                        s.reveal_item_file(&rev_path);
                    },
                ))
                .child(solid_btn(
                    p,
                    "yt-redl-go",
                    Some(&ic::DOWNLOAD),
                    "Download again",
                    true,
                    false,
                    28.0,
                    |s: &mut AppState| s.confirm_yt_redownload(),
                )),
        );

    el().key("yt-redl-backdrop")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .padding(20.0)
        .center()
        .child(
            el().key("yt-redl-scrim")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .fill(Color::srgba_u8(0, 0, 0, 175))
                .on_press(|s: &mut AppState| s.yt_confirm_redl = None),
        )
        .child(card)
}

fn log_popup_overlay(s: &AppState, p: Paint) -> El {
    let k = p.k;
    let copied = s.yt_log_copied_at.is_some();

    let copy_btn = solid_btn(
        p,
        "yt-log-copy",
        Some(if copied { &ic::CHECK } else { &ic::COPY }),
        if copied { "Copied" } else { "Copy" },
        false,
        s.yt_log.is_empty(),
        26.0,
        |s: &mut AppState| s.copy_yt_log(),
    );

    let close_btn = tile_icon_btn(
        p,
        "yt-log-close",
        "Close log",
        &ic::X,
        26.0,
        false,
        false,
        |s: &mut AppState| {
            s.yt_log_open = false;
            s.sync_webview(false);
        },
    );

    let header = row()
        .w_full()
        .h(40.0)
        .px(12.0)
        .center_y()
        .justify_between()
        .border_sides([0.0, 0.0, p.hair, 0.0], k.c.border_muted)
        .child(
            row()
                .gap(7.0)
                .center_y()
                .child(icon_glyph(&ic::TERMINAL, 14.0, k.c.icon_muted))
                .child(text("yt-dlp log").font(p.label()).color(k.c.text_base)),
        )
        .child(
            row()
                .gap(6.0)
                .center_y()
                .child(copy_btn)
                .child(close_btn),
        );

    let mut body = col()
        .key("yt-log-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(10.0)
        .gap(2.0)
        .scroll(ScrollSpec::default())
        .scroll_edge_fade(12.0);

    if s.yt_log.is_empty() {
        body = body.child(
            text("No output yet")
                .font(k.ty.mono)
                .color(k.c.text_faint),
        );
    } else {
        // Show the latest 300 lines cleanly so rendering stays snappy on long logs.
        let skip = s.yt_log.len().saturating_sub(300);
        for line in s.yt_log.iter().skip(skip) {
            let color = if line.contains("ERROR:") {
                k.c.danger.icon
            } else if line.contains("WARNING:") {
                k.c.warning.icon
            } else if line.starts_with('[') || line.starts_with('$') {
                k.c.text_base
            } else {
                k.c.text_muted
            };
            body = body.child(text(line.clone()).font(k.ty.mono).color(color).wrap());
        }
    }

    let card = col()
        .key("yt-log-card")
        .w_full()
        .max_w(600.0)
        .h(380.0)
        .radius(k.radius.lg)
        .fill(k.c.bg_deep)
        .border(p.hair, k.c.border_base)
        .child(header)
        .child(body);

    el().key("yt-log-backdrop")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .padding(20.0)
        .center()
        .child(
            el().key("yt-log-scrim")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .fill(Color::srgba_u8(0, 0, 0, 175))
                .on_press(|s: &mut AppState| {
                    s.yt_log_open = false;
                    s.sync_webview(false);
                }),
        )
        .child(card)
}
