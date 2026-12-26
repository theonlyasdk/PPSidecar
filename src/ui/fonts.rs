use crate::cache;
use crate::state::AppState;
use crate::tools::fonts::{self, FontCategory};
use crate::ui::components::{Paint, icon_glyph};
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

pub fn view(s: &AppState, p: Paint, avail_w: f32, _overlays: &mut Vec<El>) -> El {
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

    // Featured specimen stage for the selected typeface
    let selected_fam = s
        .font_selected
        .as_deref()
        .and_then(|name| s.font_catalog.iter().find(|f| f.family == name));

    let detail_panel = selected_fam.map(|fam| {
        let specimen_max_w = (content_w - 32.0).max(160.0);

        // Large rendered font-name specimen
        let hero_name = if let Some((img, pw, ph)) = s.font_previews.get(&fam.family) {
            let op = s
                .font_preview_loaded_at
                .get(&fam.family)
                .map(|at| ease_out_cubic(at.elapsed().as_secs_f32(), 0.24))
                .unwrap_or(1.0);
            preview_image_el(img.clone(), *pw, *ph, 30.0, specimen_max_w * 0.78, op)
        } else {
            text(fam.family.clone())
                .font(k.ty.body_medium)
                .color(k.c.text_base)
                .clip_x()
        };

        // Live pangram specimen in the active preview weight & italic state
        let pangram_el = if let Some((_, img, pw, ph)) = &s.font_specimen {
            let op = s
                .font_specimen_loaded_at
                .map(|at| ease_out_cubic(at.elapsed().as_secs_f32(), 0.24))
                .unwrap_or(1.0);
            el().w_full()
                .min_h(26.0)
                .center_y()
                .clip_x()
                .child(preview_image_el(
                    img.clone(),
                    *pw,
                    *ph,
                    18.0,
                    specimen_max_w,
                    op * 0.82,
                ))
        } else {
            el().w_full()
                .min_h(26.0)
                .center_y()
                .child(
                    text("The quick brown fox jumps over the lazy dog")
                        .font(p.caption())
                        .color(k.c.text_faint)
                        .clip_x(),
                )
        };

        // Quiet editorial metadata line (plain words — never cryptic numbers or badges)
        let meta_line = format!(
            "{}  ·  {}  ·  {}",
            fam.category,
            fonts::weight_range_words(&fam.weights),
            fonts::weight_name(s.font_specimen_weight),
        );

        // Weight selector using human-readable names & subtle dot indicator (zero badges!)
        let mut weights_row = row()
            .w_full()
            .gap(10.0)
            .center_y()
            .scroll_x()
            .scroll_x_wheel(true);

        for &w in &fam.weights {
            let active = s.font_weights_selected.contains(&w);
            let is_previewing = s.font_specimen_weight == w;
            let w_label = fonts::weight_name(w);
            weights_row = weights_row.child(
                col()
                    .key(format!("font-w-{w}"))
                    .role("button")
                    .label(w_label)
                    .checked(active)
                    .focusable(true)
                    .cursor(Cursor::Pointer)
                    .py(3.0)
                    .px(2.0)
                    .gap(3.0)
                    .items_center()
                    .on_press(move |s: &mut AppState| s.toggle_font_weight(w))
                    .child(
                        text(w_label)
                            .font(if active { p.label() } else { p.caption() })
                            .color(if active {
                                k.c.text_base
                            } else {
                                k.c.text_faint
                            })
                            .a11y_hidden(),
                    )
                    .child(
                        el().w(if is_previewing { 12.0 } else if active { 4.0 } else { 0.0 })
                            .h(2.0)
                            .radius(1.0)
                            .fill(if is_previewing {
                                k.c.border_focus
                            } else if active {
                                k.c.text_muted
                            } else {
                                Color::TRANSPARENT
                            })
                            .a11y_hidden(),
                    ),
            );
        }

        let italic_btn = fam.has_italic.then(|| {
            let inc = s.font_include_italic;
            row()
                .key("font-italic-sw")
                .role("button")
                .label("Italic")
                .checked(inc)
                .focusable(true)
                .cursor(Cursor::Pointer)
                .h(26.0)
                .px(8.0)
                .gap(5.0)
                .center_y()
                .radius(k.radius.sm)
                .hover(k.c.hover)
                .on_press(|s: &mut AppState| {
                    s.font_include_italic = !s.font_include_italic;
                    s.font_specimen_italic = s.font_include_italic;
                    s.ensure_font_specimen();
                })
                .child(
                    el().w(6.0)
                        .h(6.0)
                        .radius(3.0)
                        .fill(if inc { k.c.border_focus } else { k.c.border_base })
                        .a11y_hidden(),
                )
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
        let mut actions = row().gap(6.0).center_y();
        if let Some(dir) = last_dir {
            actions = actions.child(
                IconButton::new(&ic::FOLDER)
                    .label("Folder")
                    .help("Open folder")
                    .variant(IconButtonVariant::Ghost)
                    .control_size(ControlSize::Small)
                    .on_press(move |s: &mut AppState| {
                        if let Err(e) = cache::open_folder_sync(&dir) {
                            s.show_toast(e, true);
                        }
                    })
                    .build(k)
                    .key("font-open-folder"),
            );
        }
        actions = actions
            .child(
                Button::new(format!("Download {}", s.font_format.label()))
                    .variant(ButtonVariant::Neutral)
                    .icon(&ic::DOWNLOAD)
                    .control_size(ControlSize::Small)
                    .disabled(s.font_downloading)
                    .on_press(|s: &mut AppState| s.download_selected_font(false))
                    .build(k)
                    .key("font-download-btn"),
            )
            .child(
                Button::new("Install")
                    .variant(ButtonVariant::Contrast)
                    .icon(&ic::CHECK_CIRCLE_2)
                    .control_size(ControlSize::Small)
                    .disabled(s.font_downloading)
                    .on_press(|s: &mut AppState| s.download_selected_font(true))
                    .build(k)
                    .key("font-install-btn"),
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

        col()
            .key("fonts-detail")
            .w_full()
            .padding(16.0)
            .gap(12.0)
            .radius(k.radius.lg)
            .fill(k.c.layer_01)
            .border(p.hair, k.c.border_base)
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .center_y()
                    .gap(10.0)
                    .child(el().grow(1.0).min_w(0.0).min_h(32.0).center_y().clip_x().child(hero_name))
                    .children(italic_btn),
            )
            .child(pangram_el)
            .child(
                text(meta_line)
                    .font(p.micro())
                    .color(k.c.text_faint),
            )
            .child(
                el().w_full()
                    .h(p.hair)
                    .fill(k.c.border_muted)
                    .a11y_hidden(),
            )
            .child(weights_row)
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .center_y()
                    .gap(8.0)
                    .child(
                        el().grow(1.0).min_w(0.0).children(
                            status_text.map(|(msg, col)| {
                                text(msg).font(p.caption()).color(col).clip_x()
                            }),
                        ),
                    )
                    .child(actions),
            )
            .children(dl_bar)
    });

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
                    .pr(14.0)
                    .gap(0.0)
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
                        el().w(2.5)
                            .h_full()
                            .fill(if selected {
                                k.c.border_focus
                            } else {
                                Color::TRANSPARENT
                            })
                            .a11y_hidden(),
                    )
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .pl(12.0)
                            .py(12.0)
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
            Button::new("Fonts Folder")
                .variant(ButtonVariant::GhostMuted)
                .icon(&ic::FOLDER)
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
        .children(detail_panel)
        .child(list_col)
        .child(footer)
}
