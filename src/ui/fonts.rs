use crate::cache;
use crate::state::AppState;
use crate::tools::fonts::{self, FontCategory};
use crate::ui::components::{Paint, icon_glyph, modal_backdrop};
use crate::ui::icons as ic;
use rune::{Color, Cursor, El, ScrollSpec, SurfaceFit, col, el, row, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Spinner, TextInput,
};

fn ease_out_cubic(elapsed_secs: f32, dur_secs: f32) -> f32 {
    let t = (elapsed_secs / dur_secs).clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn preview_image_el(
    img: rune::Image,
    px_w: u32,
    px_h: u32,
    target_h: f32,
    max_w: f32,
    opacity: f32,
) -> El {
    let aspect = (px_w.max(1) as f32) / (px_h.max(1) as f32);
    let mut h = target_h;
    let mut w = h * aspect;
    if w > max_w && max_w > 10.0 {
        w = max_w;
        h = (w / aspect).max(10.0);
    }
    el().w(w)
        .h(h)
        .opacity(opacity)
        .pixels_fit(img.pixels(), SurfaceFit::Fit)
        .a11y_hidden()
}

pub fn view(s: &AppState, p: Paint, avail_w: f32, overlays: &mut Vec<El>) -> El {
    let k = p.k;
    let content_w = (avail_w - 28.0).max(200.0);

    // Top search bar (TTF/WOFF2 format selector lives in Settings -> Tools)
    let search = TextInput::new(&s.font_search)
        .width(None)
        .height(36.0)
        .leading_icon(&ic::SEARCH)
        .leading_icon_size(14.0)
        .placeholder("Search typefaces…")
        .on_edit(|s: &mut AppState| &mut s.font_search)
        .build(k)
        .key("fonts-search");

    let morph_spacer = (s.search_morph_cur_w > 0.5 && s.search_morph_t() < 0.999)
        .then(|| el().w(s.search_morph_cur_w).h(36.0).a11y_hidden());
    let top_row = row()
        .w_full()
        .gap(0.0)
        .center_y()
        .child(el().grow(1.0).min_w(0.0).child(search))
        .children(morph_spacer);

    // Editorial underline category tabs (zero pills, zero boxes, zero badges)
    let mut cat_bar = row()
        .key("fonts-categories")
        .w_full()
        .gap(14.0)
        .center_y()
        .border_sides([0.0, 0.0, p.hair, 0.0], k.c.border_muted)
        .scroll_x()
        .scroll_x_wheel(true);
    for cat in FontCategory::ALL {
        let active = s.font_category == cat;
        cat_bar = cat_bar.child(
            col()
                .key(format!("font-cat-{}", cat.label().to_lowercase()))
                .role("tab")
                .label(cat.label())
                .checked(active)
                .focusable(true)
                .cursor(Cursor::Pointer)
                .pt(2.0)
                .gap(6.0)
                .items_center()
                .on_press(move |s: &mut AppState| {
                    s.font_category = cat;
                    s.ensure_visible_font_previews();
                })
                .child(
                    text(cat.label())
                        .font(p.label())
                        .color(if active { k.c.text_base } else { k.c.text_muted })
                        .a11y_hidden(),
                )
                .child(
                    el().w_full()
                        .h(1.5)
                        .radius(1.0)
                        .fill(if active { k.c.text_base } else { Color::TRANSPARENT })
                        .a11y_hidden(),
                ),
        );
    }

    // Featured specimen modal dialog for the clicked typeface
    if s.font_detail_open {
        let selected_fam = s
            .font_selected
            .as_deref()
            .and_then(|name| s.font_catalog.iter().find(|f| f.family == name));

        if let Some(fam) = selected_fam {
            let specimen_max_w = 432.0_f32.min((content_w - 32.0).max(240.0));

            // Large rendered font-name specimen
            let hero_name = if let Some((img, pw, ph)) = s.font_previews.get(&fam.family) {
                let op = s
                    .font_preview_loaded_at
                    .get(&fam.family)
                    .map(|at| ease_out_cubic(at.elapsed().as_secs_f32(), 0.24))
                    .unwrap_or(1.0);
                preview_image_el(img.clone(), *pw, *ph, 42.0, specimen_max_w * 0.88, op)
            } else {
                text(fam.family.clone())
                    .font(p.heading())
                    .color(k.c.text_base)
                    .clip_x()
            };

            // Live pangram specimen in the active preview weight & italic state
            let pangram_el = if let Some((_, img, pw, ph)) = &s.font_specimen {
                let op = s
                    .font_specimen_loaded_at
                    .map(|at| ease_out_cubic(at.elapsed().as_secs_f32(), 0.24))
                    .unwrap_or(1.0);
                preview_image_el(img.clone(), *pw, *ph, 24.0, specimen_max_w - 32.0, op * 0.94)
            } else {
                text("The quick brown fox jumps over the lazy dog")
                    .font(p.ui())
                    .color(k.c.text_faint)
                    .clip_x()
            };

            let preview_style_label = if s.font_specimen_italic && fam.has_italic {
                format!("{} Italic", fonts::weight_name(s.font_specimen_weight))
            } else {
                fonts::weight_name(s.font_specimen_weight).to_string()
            };
            let cat_meta = format!(
                "{}  ·  {}",
                fam.category,
                fonts::weight_range_words(&fam.weights),
            );

            // Clean grid of weight chips (4 per row, generous 8px gutters, 30px height)
            let mut weights_wrap = col().w_full().gap(8.0);
            for chunk in fam.weights.chunks(4) {
                let mut wr = row().w_full().gap(8.0);
                for &w in chunk {
                    let active = s.font_weights_selected.contains(&w);
                    let is_previewing = s.font_specimen_weight == w;
                    let w_label = fonts::weight_name(w);
                    wr = wr.child(
                        row()
                            .key(format!("font-w-{w}"))
                            .role("button")
                            .label(w_label)
                            .help(format!("{w_label}: toggle weight and preview specimen"))
                            .checked(active)
                            .focusable(true)
                            .cursor(Cursor::Pointer)
                            .grow(1.0)
                            .min_w(0.0)
                            .h(30.0)
                            .px(8.0)
                            .gap(5.0)
                            .center()
                            .radius(k.radius.sm)
                            .fill(if active { k.c.layer_03 } else { k.c.layer_01 })
                            .border(
                                p.hair,
                                if is_previewing {
                                    k.c.border_focus
                                } else if active {
                                    k.c.border_base
                                } else {
                                    k.c.border_muted
                                },
                            )
                            .hover(k.c.hover)
                            .on_press(move |s: &mut AppState| s.toggle_font_weight(w))
                            .children(active.then(|| {
                                icon_glyph(&ic::CHECK, 11.0, k.c.text_base)
                            }))
                            .child(
                                text(w_label)
                                    .font(p.caption())
                                    .color(if active { k.c.text_base } else { k.c.text_muted })
                                    .max_lines(1)
                                    .a11y_hidden(),
                            ),
                    );
                }
                for _ in chunk.len()..4 {
                    wr = wr.child(el().grow(1.0).min_w(0.0));
                }
                weights_wrap = weights_wrap.child(wr);
            }

            let italic_btn = fam.has_italic.then(|| {
                let inc = s.font_include_italic;
                row()
                    .key("font-italic-sw")
                    .role("button")
                    .label("Italic")
                    .help("Italic: include italic styles and preview italic specimen")
                    .checked(inc)
                    .focusable(true)
                    .cursor(Cursor::Pointer)
                    .h(26.0)
                    .px(10.0)
                    .gap(5.0)
                    .center_y()
                    .radius(k.radius.sm)
                    .fill(if inc { k.c.layer_03 } else { k.c.layer_01 })
                    .border(
                        p.hair,
                        if inc { k.c.border_focus } else { k.c.border_muted },
                    )
                    .hover(k.c.hover)
                    .on_press(|s: &mut AppState| {
                        s.font_include_italic = !s.font_include_italic;
                        s.font_specimen_italic = s.font_include_italic;
                        s.ensure_font_specimen();
                    })
                    .children(inc.then(|| icon_glyph(&ic::CHECK, 11.0, k.c.text_base)))
                    .child(
                        text("Italic")
                            .font(p.caption())
                            .color(if inc { k.c.text_base } else { k.c.text_muted })
                            .a11y_hidden(),
                    )
            });

            let status_text = if s.font_downloading {
                Some((s.font_progress_label.clone(), k.c.text_muted))
            } else if let Some(err) = &s.font_error {
                Some((err.clone(), k.c.danger.icon))
            } else if s.font_last_installed > 0 {
                Some((
                    format!("Installed {} styles", s.font_last_installed),
                    k.c.success.icon,
                ))
            } else if s.font_last_count > 0 {
                Some((
                    format!("Saved {} files", s.font_last_count),
                    k.c.success.icon,
                ))
            } else {
                None
            };

            let last_dir = s.font_last_dir.clone();
            let folder_btn = last_dir.map(|dir| {
                IconButton::new(&ic::FOLDER)
                    .label("Folder")
                    .help("Open folder: reveal downloaded font files")
                    .variant(IconButtonVariant::Ghost)
                    .control_size(ControlSize::Regular)
                    .on_press(move |s: &mut AppState| {
                        if let Err(e) = cache::open_folder_sync(&dir) {
                            s.show_toast(e, true);
                        }
                    })
                    .build(k)
                    .key("font-open-folder")
            });

            let actions = row()
                .w_full()
                .pt(4.0)
                .gap(8.0)
                .center_y()
                .children(folder_btn)
                .child(
                    el().grow(1.0).min_w(0.0).child(
                        Button::new(format!("Download {}", s.font_format.label()))
                            .variant(ButtonVariant::Neutral)
                            .icon(&ic::DOWNLOAD)
                            .control_size(ControlSize::Regular)
                            .help("Download font: save this font family to your Downloads folder")
                            .disabled(s.font_downloading)
                            .on_press(|s: &mut AppState| s.download_selected_font(false))
                            .build(k)
                            .w_full()
                            .key("font-download-btn"),
                    ),
                )
                .child(
                    el().grow(1.0).min_w(0.0).child(
                        Button::new("Install")
                            .variant(ButtonVariant::Contrast)
                            .icon(&ic::CHECK_CIRCLE_2)
                            .control_size(ControlSize::Regular)
                            .help("Install font: download and register this font in Windows")
                            .disabled(s.font_downloading)
                            .on_press(|s: &mut AppState| s.download_selected_font(true))
                            .build(k)
                            .w_full()
                            .key("font-install-btn"),
                    ),
                );

            let dl_bar = s.font_downloading.then(|| {
                el().w_full()
                    .h(2.0)
                    .radius(1.0)
                    .fill(k.c.layer_03)
                    .clip_x()
                    .child(
                        el().w((specimen_max_w * s.font_progress.clamp(0.0, 1.0)).max(8.0))
                            .h(2.0)
                            .radius(1.0)
                            .fill(k.c.border_focus)
                            .a11y_hidden(),
                    )
            });

            let close_btn = IconButton::new(&ic::X)
                .label("Close font preview")
                .help("Close: dismiss font preview dialog")
                .variant(IconButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .on_press(|s: &mut AppState| s.close_font_detail())
                .build(k)
                .key("font-detail-close");

            let specimen_stage = col()
                .w_full()
                .gap(12.0)
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .center_y()
                        .child(
                            text(cat_meta)
                                .font(p.caption())
                                .color(k.c.text_muted),
                        )
                        .child(close_btn),
                )
                .child(
                    el().w_full()
                        .min_h(44.0)
                        .center_y()
                        .clip_x()
                        .child(hero_name),
                )
                .child(
                    col()
                        .w_full()
                        .padding(16.0)
                        .gap(10.0)
                        .radius(k.radius.md)
                        .fill(k.c.layer_01)
                        .border(p.hair, k.c.border_muted)
                        .child(
                            row()
                                .w_full()
                                .justify_between()
                                .center_y()
                                .child(
                                    text("Specimen")
                                        .font(p.micro())
                                        .color(k.c.text_faint),
                                )
                                .child(
                                    text(preview_style_label)
                                        .font(p.micro())
                                        .color(k.c.text_muted),
                                ),
                        )
                        .child(
                            el().w_full()
                                .min_h(30.0)
                                .center_y()
                                .clip_x()
                                .child(pangram_el),
                        ),
                );

            let card = col()
                .key("fonts-detail")
                .w_full()
                .max_w(480.0)
                .padding(20.0)
                .gap(18.0)
                .radius(k.radius.lg)
                .clip_rounded(k.radius.lg)
                .fill(k.c.bg_deep)
                .border(p.hair, k.c.border_base)
                .hit()
                .on_press(|_: &mut AppState| {})
                .child(specimen_stage)
                .child(
                    col()
                        .w_full()
                        .gap(10.0)
                        .child(
                            row()
                                .w_full()
                                .justify_between()
                                .center_y()
                                .child(
                                    text(format!(
                                        "Weights ({} selected)",
                                        s.font_weights_selected.len()
                                    ))
                                    .font(p.label())
                                    .color(k.c.text_base),
                                )
                                .children(italic_btn),
                        )
                        .child(weights_wrap),
                )
                .children(status_text.map(|(msg, col)| {
                    text(msg).font(p.caption()).color(col).wrap()
                }))
                .children(dl_bar)
                .child(actions);

            overlays.push(modal_backdrop("fonts-detail", card, |s| s.close_font_detail()));
        }
    }

    // Editorial specimen list — generous breathing room, real rendered previews, zero badges!
    let fonts_list = s.filtered_fonts();
    let row_preview_max_w = (content_w - 36.0).max(140.0);
    let mut list_col = col()
        .key("fonts-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .scroll_edge_fade(20.0)
        .gap(6.0);

    if s.font_catalog_loading && fonts_list.is_empty() {
        list_col = list_col.child(
            el().w_full().py(32.0).center().child(Spinner::new().size(20.0).build(k)),
        );
    } else if fonts_list.is_empty() {
        list_col = list_col.child(
            col()
                .w_full()
                .py(36.0)
                .gap(8.0)
                .center()
                .child(icon_glyph(&ic::TYPE, 26.0, k.c.icon_muted))
                .child(text("No matching typefaces").font(p.caption()).color(k.c.text_muted)),
        );
    } else {
        for (idx, fam) in fonts_list.into_iter().enumerate() {
            let selected = s.font_selected.as_deref() == Some(fam.family.as_str());
            let name_click = fam.family.clone();
            let style_words = fonts::style_summary(&fam.weights, fam.has_italic);

            let specimen_title = if let Some((img, pw, ph)) = s.font_previews.get(&fam.family) {
                let op = s
                    .font_preview_loaded_at
                    .get(&fam.family)
                    .map(|at| ease_out_cubic(at.elapsed().as_secs_f32(), 0.24))
                    .unwrap_or(1.0);
                let tint_op = if selected { op } else { op * 0.88 };
                preview_image_el(img.clone(), *pw, *ph, 22.0, row_preview_max_w, tint_op)
            } else {
                text(fam.family.clone())
                    .font(k.ty.body_medium)
                    .color(if selected {
                        k.c.text_base
                    } else {
                        k.c.text_muted
                    })
                    .clip_x()
                    .a11y_hidden()
            };

            list_col = list_col.child(
                row()
                    .key(format!("font-row-{idx}"))
                    .role("option")
                    .label(fam.family.clone())
                    .checked(selected)
                    .focusable(true)
                    .cursor(Cursor::Pointer)
                    .w_full()
                    .h(68.0)
                    .px(14.0)
                    .py(12.0)
                    .center_y()
                    .clip_x()
                    .radius(k.radius.md)
                    .fill(if selected { k.c.layer_02 } else { k.c.layer_01 })
                    .border(
                        p.hair,
                        if selected { k.c.border_base } else { k.c.border_muted },
                    )
                    .hover(k.c.hover)
                    .on_press(move |s: &mut AppState| s.select_font(&name_click))
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(7.0)
                            .child(
                                el().w_full()
                                    .min_h(24.0)
                                    .center_y()
                                    .clip_x()
                                    .child(specimen_title),
                            )
                            .child(
                                row()
                                    .w_full()
                                    .justify_between()
                                    .center_y()
                                    .child(
                                        text(fam.category.clone())
                                            .font(p.micro())
                                            .color(k.c.text_faint)
                                            .a11y_hidden(),
                                    )
                                    .child(
                                        text(style_words)
                                            .font(p.micro())
                                            .color(k.c.text_faint)
                                            .a11y_hidden(),
                                    ),
                            ),
                    ),
            );
        }
    }

    let footer = row()
        .w_full()
        .justify_between()
        .center_y()
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(
                    text(format!("{} typefaces", s.font_catalog.len()))
                        .font(p.micro())
                        .color(k.c.text_faint),
                )
                .children(s.font_catalog_loading.then(|| Spinner::new().size(12.0).build(k))),
        )
        .child(
            IconButton::new(&ic::FOLDER)
                .label("Open Fonts folder")
                .help("Fonts folder: open the downloaded fonts directory in Explorer")
                .variant(IconButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .on_press(|s: &mut AppState| {
                    let dir = fonts::fonts_download_dir(s.config.override_root_opt(), "")
                        .parent()
                        .map(|p| p.to_path_buf())
                        .unwrap_or_else(|| cache::resolve_downloads_dir(s.config.override_root_opt()));
                    if let Err(e) = cache::open_folder_sync(&dir) {
                        s.show_toast(e, true);
                    }
                })
                .build(k)
                .key("fonts-folder-btn"),
        );

    col()
        .key("fonts-view")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(k.c.surface_base)
        .padding(12.0)
        .gap(10.0)
        .child(top_row)
        .child(cat_bar)
        .child(list_col)
        .child(footer)
}
