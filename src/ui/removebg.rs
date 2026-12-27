use crate::state::AppState;
use crate::tools::removebg::{BgEngine, BgFill};
use crate::ui::components::{Paint, format_bytes, icon_glyph, solid_btn, tile_icon_btn};
use crate::ui::icons as ic;
use rune::{Color, Cursor, DragItem, El, SurfaceFit, col, el, row, text};
use rune_kit::{SegmentedControl, Slider, Spinner, Switch};
use std::sync::OnceLock;

fn checker_texture() -> &'static rune::Pixels {
    static TEX: OnceLock<rune::Pixels> = OnceLock::new();
    TEX.get_or_init(|| {
        let size = 384u32;
        let cell = 12u32;
        let mut rgba = vec![0u8; (size * size * 4) as usize];
        for y in 0..size {
            for x in 0..size {
                let dark = ((x / cell) + (y / cell)) % 2 == 0;
                let v = if dark { 42u8 } else { 58u8 };
                let i = ((y * size + x) * 4) as usize;
                rgba[i] = v;
                rgba[i + 1] = v;
                rgba[i + 2] = v + 2;
                rgba[i + 3] = 255;
            }
        }
        rune::Pixels::from_rgba(size, size, rgba)
    })
}

fn mini_checker_texture() -> &'static rune::Pixels {
    static TEX: OnceLock<rune::Pixels> = OnceLock::new();
    TEX.get_or_init(|| {
        let size = 16u32;
        let cell = 4u32;
        let mut rgba = vec![0u8; (size * size * 4) as usize];
        for y in 0..size {
            for x in 0..size {
                let dark = ((x / cell) + (y / cell)) % 2 == 0;
                let v = if dark { 110u8 } else { 190u8 };
                let i = ((y * size + x) * 4) as usize;
                rgba[i] = v;
                rgba[i + 1] = v;
                rgba[i + 2] = v;
                rgba[i + 3] = 255;
            }
        }
        rune::Pixels::from_rgba(size, size, rgba)
    })
}

pub fn view(s: &AppState, p: Paint, _avail_w: f32, overlays: &mut Vec<El>) -> El {
    let k = p.k;

    if let Some(dlg) = s.tool_update_dialog.as_ref() {
        overlays.push(crate::ui::settings::tool_update_dialog_overlay(p, dlg));
    }

    let engine_seg = SegmentedControl::new(
        &["Auto", "AI", "Fast"],
        Some(match s.rmbg_engine {
            BgEngine::Auto => 0,
            BgEngine::Ai => 1,
            BgEngine::Fast => 2,
        }),
    )
    .key("rmbg-engine-seg")
    .label("Engine")
    .fit()
    .flat()
    .on_pick(|s: &mut AppState, i, _| {
        s.rmbg_engine = match i {
            1 => BgEngine::Ai,
            2 => BgEngine::Fast,
            _ => BgEngine::Auto,
        };
    })
    .build(k);

    let header = row()
        .w_full()
        .justify_between()
        .center_y()
        .gap(8.0)
        .child(solid_btn(
            p,
            "rmbg-pick-btn",
            Some(&ic::UPLOAD),
            "Pick Image",
            false,
            false,
            28.0,
            |s: &mut AppState| s.pick_rmbg_image(),
        ))
        .child(engine_seg);

    // Interactive preview stage (checkerboard + Before/After toggle + drag-out cutout!)
    let active_image = if s.rmbg_show_after {
        s.rmbg_output_image.as_ref().or(s.rmbg_input_image.as_ref())
    } else {
        s.rmbg_input_image.as_ref()
    };

    let mut stage = col()
        .key("rmbg-stage")
        .w_full()
        .grow(1.0)
        .min_h(180.0)
        .radius(k.radius.lg)
        .clip_rounded(k.radius.lg)
        .border(p.hair, k.c.border_muted)
        .fill(k.c.layer_01)
        .center();

    if let Some(img) = active_image {
        let mut inner = el()
            .w_full()
            .h_full()
            .pixels_fit(checker_texture(), SurfaceFit::Fill)
            .center()
            .child(
                el().w_full()
                    .h_full()
                    .pixels_fit(img.pixels(), SurfaceFit::Fit),
            );

        if s.rmbg_show_after {
            if let Some(out_path) = s.rmbg_output_path.clone() {
                inner = inner.cursor(Cursor::Grab).drag_out(move |_: &AppState| {
                    if out_path.exists() {
                        Some(DragItem::new().file(&out_path))
                    } else {
                        None
                    }
                });
            }
        }

        if s.rmbg_output_image.is_some() {
            let toggle = el()
                .pin(None, Some(8.0), Some(8.0), None)
                .child(
                    SegmentedControl::new(
                        &["Before", "After"],
                        Some(if s.rmbg_show_after { 1 } else { 0 }),
                    )
                    .key("rmbg-compare-seg")
                    .label("Preview")
                    .fit()
                    .on_pick(|s: &mut AppState, i, _| s.rmbg_show_after = i == 1)
                    .build(k),
                );
            inner = inner.child(toggle);
        }

        if s.rmbg_busy {
            inner = inner.child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .fill(Color::srgba_u8(0, 0, 0, 145))
                    .center()
                    .child(Spinner::new().size(28.0).build(k)),
            );
        }

        stage = stage.child(inner);
    } else {
        stage = stage
            .role("button")
            .label("Pick image")
            .focusable(true)
            .cursor(Cursor::Pointer)
            .hover(k.c.hover)
            .gap(10.0)
            .on_press(|s: &mut AppState| s.pick_rmbg_image())
            .child(
                el().w(48.0)
                    .h(48.0)
                    .radius(24.0)
                    .fill(k.c.layer_02)
                    .center()
                    .child(icon_glyph(&ic::SCISSORS, 22.0, k.c.icon_base)),
            )
            .child(text("PNG · JPG · WebP").font(p.caption()).color(k.c.text_muted));
    }

    // Plain monospace metadata line (zero badges).
    let meta_row = s.rmbg_input_path.as_ref().map(|inp| {
        let name = inp
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("image")
            .to_string();
        let mut parts = vec![name];
        if let Some((w, h)) = if s.rmbg_show_after {
            s.rmbg_output_dims.or(s.rmbg_input_dims)
        } else {
            s.rmbg_input_dims
        } {
            if w > 0 && h > 0 {
                parts.push(format!("{w}×{h}"));
            }
        }
        if let Some(sz) = s.rmbg_output_size.filter(|_| s.rmbg_show_after) {
            parts.push(format_bytes(sz));
        }
        if let Some(eng) = s.rmbg_last_engine {
            parts.push(eng.to_string());
        }
        text(parts.join("  ·  "))
            .font(k.ty.mono)
            .color(k.c.text_faint)
            .clip_x()
    });

    // Background fill swatches (solid fills, tight padding, zero bright borders).
    let mut fill_row = row().gap(4.0).center_y();
    for f in BgFill::ALL {
        let active = s.rmbg_fill == f;
        let swatch_bg = match f.rgba() {
            Some([r, g, b]) => Color::srgba_u8(r, g, b, 255),
            None => Color::TRANSPARENT,
        };
        let mut sw = el().w(12.0).h(12.0).radius(6.0);
        sw = if f == BgFill::Transparent {
            sw.clip_rounded(6.0)
                .pixels_fit(mini_checker_texture(), SurfaceFit::Fill)
        } else {
            sw.fill(swatch_bg)
                .border(p.hair, Color::srgba_u8(255, 255, 255, 36))
        };

        let (bg, hover_bg, fg) = if active {
            (
                k.c.bg_contrast,
                k.on(k.c.contrast_hover, k.c.bg_contrast),
                k.c.text_contrast,
            )
        } else {
            (k.c.layer_02, k.c.layer_03, k.c.text_muted)
        };

        fill_row = fill_row.child(
            row()
                .key(format!("rmbg-fill-{}", f.label().to_lowercase()))
                .role("button")
                .label(f.label())
                .checked(active)
                .focusable(true)
                .cursor(Cursor::Pointer)
                .h(26.0)
                .px(7.0)
                .gap(5.0)
                .center_y()
                .radius(k.radius.sm)
                .fill(bg)
                .hover(hover_bg)
                .press(k.c.pressed)
                .on_press(move |s: &mut AppState| s.rmbg_fill = f)
                .child(sw)
                .child(text(f.label()).font(p.micro()).color(fg).a11y_hidden()),
        );
    }

    let trim_row = row()
        .gap(6.0)
        .center_y()
        .child(text("Trim").font(p.micro()).color(k.c.text_muted))
        .child(
            Switch::new(s.rmbg_trim)
                .web()
                .key("rmbg-trim-sw")
                .label("Trim")
                .hide_label()
                .on_toggle(|s: &mut AppState| s.rmbg_trim = !s.rmbg_trim)
                .build(k),
        );

    let fast_sliders = (s.rmbg_engine == BgEngine::Fast
        || (s.rmbg_engine == BgEngine::Auto && s.rmbg_python.is_none()))
    .then(|| {
        row()
            .w_full()
            .gap(12.0)
            .center_y()
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        row()
                            .justify_between()
                            .child(text("Tolerance").font(p.micro()).color(k.c.text_muted))
                            .child(
                                text(format!("{}%", (s.rmbg_threshold * 100.0).round() as i32))
                                    .font(p.micro())
                                    .color(k.c.text_faint),
                            ),
                    )
                    .child(
                        Slider::new("rmbg-thresh", s.rmbg_threshold)
                            .range(0.05..=0.55)
                            .step(0.01)
                            .label("Tolerance")
                            .hide_label()
                            .fill()
                            .on_change(|s: &mut AppState, v, _| s.rmbg_threshold = v)
                            .build(k),
                    ),
            )
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        row()
                            .justify_between()
                            .child(text("Feather").font(p.micro()).color(k.c.text_muted))
                            .child(
                                text(format!("{}%", (s.rmbg_feather * 100.0).round() as i32))
                                    .font(p.micro())
                                    .color(k.c.text_faint),
                            ),
                    )
                    .child(
                        Slider::new("rmbg-feather", s.rmbg_feather)
                            .range(0.0..=1.0)
                            .step(0.05)
                            .label("Feather")
                            .hide_label()
                            .fill()
                            .on_change(|s: &mut AppState, v, _| s.rmbg_feather = v)
                            .build(k),
                    ),
            )
    });

    let controls_card = col()
        .w_full()
        .padding(10.0)
        .gap(10.0)
        .radius(k.radius.md)
        .fill(k.c.layer_01)
        .border(p.hair, k.c.border_muted)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .gap(8.0)
                .child(fill_row)
                .child(trim_row),
        )
        .children(fast_sliders);

    let mut actions = row().w_full().justify_between().center_y().gap(8.0);
    let install_ai_banner = (s.tools_probe_done && s.rmbg_python.is_none()).then(|| {
        row()
            .key("rmbg-install-ai-bar")
            .w_full()
            .px(10.0)
            .py(8.0)
            .gap(8.0)
            .center_y()
            .justify_between()
            .radius(k.radius.md)
            .fill(k.c.layer_01)
            .border(p.hair, k.c.border_muted)
            .child(
                row()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(8.0)
                    .center_y()
                    .child(icon_glyph(&ic::SPARKLES, 14.0, k.c.icon_muted))
                    .child(
                        text("AI engine (Python + rembg) not set up")
                            .font(p.caption())
                            .color(k.c.text_base)
                            .max_lines(1),
                    ),
            )
            .child(solid_btn(
                p,
                "rmbg-install-ai-btn",
                Some(&ic::DOWNLOAD),
                "Install AI",
                true,
                s.tool_update_dialog.as_ref().is_some_and(|d| d.busy),
                26.0,
                |s: &mut AppState| s.start_tool_update(crate::tools::updater::ToolId::Rembg),
            ))
    });

    let err_text = s.rmbg_error.as_ref().map(|e| {
        text(e.clone())
            .font(p.caption())
            .color(k.c.danger.icon)
            .max_lines(2)
            .selectable(true)
    });
    let mut right_btns = row().gap(6.0).center_y();
    if let Some(out_p) = s.rmbg_output_path.clone() {
        let out_str = out_p.to_string_lossy().to_string();
        right_btns = right_btns.child(tile_icon_btn(
            p,
            "rmbg-reveal-btn",
            "Reveal",
            &ic::FOLDER,
            32.0,
            false,
            false,
            move |s: &mut AppState| s.reveal_item_file(&out_str),
        ));
    }
    right_btns = right_btns.child(solid_btn(
        p,
        "rmbg-run-btn",
        Some(&ic::SCISSORS),
        if s.rmbg_busy { "Processing…" } else { "Remove BG" },
        true,
        s.rmbg_busy || s.rmbg_input_path.is_none(),
        32.0,
        |s: &mut AppState| s.run_rmbg(),
    ));

    actions = actions
        .child(el().grow(1.0).min_w(0.0).children(err_text))
        .child(right_btns);

    col()
        .key("removebg-view")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(k.c.surface_base)
        .padding(12.0)
        .gap(10.0)
        .child(header)
        .children(install_ai_banner)
        .child(stage)
        .children(meta_row)
        .child(controls_card)
        .child(actions)
}
