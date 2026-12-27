use crate::state::AppState;
use rune::{Color, El, Icon, TextStyle, col, el, icon, row, text};
use rune_kit::{Kit, Switch};

/// Strict OpenCode typography scale derived solely from `rune_theme_opencode::kit(true).ty`.
#[derive(Clone, Copy)]
pub struct Paint {
    pub k: &'static Kit,
    pub hair: f32,
}

impl Paint {
    /// Page / view heading - 14 / 21, weight 500.
    #[inline]
    pub fn heading(self) -> TextStyle {
        self.k.ty.body_medium
    }

    /// Primary UI label (titles, rows, nav items, cards, active breadcrumb) - 13 / 20, weight 530.
    #[inline]
    pub fn label(self) -> TextStyle {
        self.k.ty.ui_medium
    }

    /// Regular UI copy (inactive breadcrumbs, hints, inputs) - 13 / 20, weight 440.
    #[inline]
    pub fn ui(self) -> TextStyle {
        self.k.ty.ui
    }

    /// Secondary metadata - 12 / 18, weight 400.
    #[inline]
    pub fn caption(self) -> TextStyle {
        self.k.ty.text_xsmall
    }

    /// Compact section header, badge, chip, or keybind hint - 11 / 12, weight 530.
    #[inline]
    pub fn micro(self) -> TextStyle {
        self.k.ty.small_medium
    }
}

pub fn format_bytes(b: u64) -> String {
    if b < 1024 {
        format!("{b} B")
    } else if b < 1024 * 1024 {
        format!("{:.1} KB", b as f64 / 1024.0)
    } else if b < 1024 * 1024 * 1024 {
        format!("{:.1} MB", b as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", b as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

pub fn icon_glyph(ic: &'static Icon, size: f32, color: Color) -> El {
    icon(ic, size).color(color).a11y_hidden()
}

/// Compact OpenCode settings group (section header + 1px hairline-separated rows).
pub fn settings_section(p: Paint, key: &str, title: &str, rows: impl IntoIterator<Item = El>) -> El {
    let k = p.k;
    let mut group = col()
        .key(format!("{key}-group"))
        .w_full()
        .radius(k.radius.md)
        .fill(k.c.layer_01)
        .border(p.hair, k.c.border_muted);

    for (count, r) in rows.into_iter().enumerate() {
        if count > 0 {
            group = group.child(
                el().key(format!("{key}-sep-{count}"))
                    .h(p.hair)
                    .w_full()
                    .fill(k.c.border_muted)
                    .a11y_hidden(),
            );
        }
        group = group.child(r);
    }

    col()
        .key(key)
        .w_full()
        .gap(6.0)
        .child(text(title).font(p.micro()).color(k.c.text_muted))
        .child(group)
}

/// Compact description-free OpenCode setting row.
pub fn setting_row(
    p: Paint,
    key: &str,
    leading_icon: Option<&'static Icon>,
    label: &str,
    control: El,
) -> El {
    let k = p.k;
    let mut r = row()
        .key(key)
        .w_full()
        .min_h(38.0)
        .px(12.0)
        .py(6.0)
        .gap(10.0)
        .center_y()
        .justify_between()
        .label(label);
    if let Some(ic) = leading_icon {
        r = r.child(icon_glyph(ic, 14.0, k.c.icon_muted));
    }
    r.child(
        text(label)
            .font(p.label())
            .color(k.c.text_base)
            .grow(1.0)
            .min_w(0.0)
            .a11y_hidden(),
    )
    .child(control)
}

pub fn switch_row(
    p: Paint,
    key: &'static str,
    leading_icon: Option<&'static Icon>,
    label: &str,
    checked: bool,
    on_toggle: fn(&mut AppState),
) -> El {
    let sw = Switch::new(checked)
        .web()
        .key(format!("{key}-sw"))
        .label(label)
        .hide_label()
        .on_toggle(on_toggle)
        .build(p.k);
    setting_row(p, key, leading_icon, label, sw)
}

pub fn switch_row_disabled(
    p: Paint,
    key: &'static str,
    leading_icon: Option<&'static Icon>,
    label: &str,
    checked: bool,
    disabled: bool,
    on_toggle: fn(&mut AppState),
) -> El {
    let sw = Switch::new(checked)
        .web()
        .key(format!("{key}-sw"))
        .label(label)
        .hide_label()
        .disabled(disabled)
        .on_toggle(on_toggle)
        .build(p.k);
    let r = setting_row(p, key, leading_icon, label, sw);
    if disabled { r.opacity(0.5) } else { r }
}

/// Compact filled button: real surface background, tight horizontal padding, no bright borders.
pub fn solid_btn<F>(
    p: Paint,
    key: impl Into<String>,
    ic_ref: Option<&'static Icon>,
    label: impl Into<String>,
    primary: bool,
    disabled: bool,
    height: f32,
    on_press: F,
) -> El
where
    F: Fn(&mut AppState) + 'static,
{
    let k = p.k;
    let lbl = label.into();
    let (bg, hover_bg, fg) = if primary {
        (k.c.bg_contrast, k.on(k.c.contrast_hover, k.c.bg_contrast), k.c.text_contrast)
    } else {
        (k.c.layer_02, k.c.layer_03, k.c.text_base)
    };
    let mut r = row()
        .key(key.into())
        .role("button")
        .label(lbl.clone())
        .help(lbl.clone())
        .focusable(!disabled)
        .disabled(disabled)
        .cursor(if disabled { rune::Cursor::Default } else { rune::Cursor::Pointer })
        .h(height)
        .px(if ic_ref.is_some() { 8.0 } else { 10.0 })
        .gap(5.0)
        .center_y()
        .radius(k.radius.sm)
        .fill(bg)
        .opacity(if disabled { 0.45 } else { 1.0 });
    if !disabled {
        r = r.hover(hover_bg).press(k.c.pressed).on_press(on_press);
    }
    if let Some(ic) = ic_ref {
        r = r.child(icon_glyph(ic, 13.0, fg));
    }
    r.child(text(lbl).font(p.caption()).color(fg).a11y_hidden())
}

/// Compact filled square icon button: real surface fill, no border, tight footprint.
pub fn tile_icon_btn<F>(
    p: Paint,
    key: impl Into<String>,
    label: impl Into<String>,
    ic_ref: &'static Icon,
    size: f32,
    active: bool,
    disabled: bool,
    on_press: F,
) -> El
where
    F: Fn(&mut AppState) + 'static,
{
    let k = p.k;
    let bg = if active { k.c.layer_03 } else { k.c.layer_02 };
    let fg = if active { k.c.text_base } else { k.c.icon_muted };
    let lbl = label.into();
    let mut b = el()
        .key(key.into())
        .role("button")
        .label(lbl.clone())
        .help(lbl)
        .focusable(!disabled)
        .disabled(disabled)
        .cursor(if disabled { rune::Cursor::Default } else { rune::Cursor::Pointer })
        .w(size)
        .h(size)
        .center()
        .radius(k.radius.sm)
        .fill(bg)
        .opacity(if disabled { 0.45 } else { 1.0 })
        .child(icon_glyph(ic_ref, (size * 0.48).round().max(12.0), fg));
    if !disabled {
        b = b.hover(k.c.layer_03).press(k.c.pressed).on_press(on_press);
    }
    b
}

/// Shared info modal with hero lerp animation (interpolates from the double-clicked row rect).
pub fn item_info_overlay(
    s: &AppState,
    p: Paint,
    modal: &crate::state::ItemInfoModal,
) -> El {
    use crate::state::ItemInfoKind;
    use crate::tools::sfx;
    use rune::{Curve, Easing, SurfaceFit, Transition};

    let k = p.k;
    let copied_key = modal.copied_field.as_ref().map(|(f, _)| *f);

    let info_row = |label: &'static str, value: String, copy_id: Option<(&'static str, String)>| {
        let is_copied = copy_id.as_ref().is_some_and(|(id, _)| copied_key == Some(*id));
        let copy_btn = copy_id.map(|(id, val)| {
            tile_icon_btn(
                p,
                format!("info-copy-{id}"),
                if is_copied { "Copied" } else { "Copy" },
                if is_copied { &crate::ui::icons::CHECK } else { &crate::ui::icons::COPY },
                24.0,
                is_copied,
                false,
                move |s: &mut AppState| s.copy_info_field(id, &val),
            )
        });
        row()
            .w_full()
            .gap(8.0)
            .center_y()
            .child(
                text(label)
                    .font(p.micro())
                    .color(k.c.text_faint)
                    .w(68.0)
                    .a11y_hidden(),
            )
            .child(
                el().grow(1.0)
                    .min_w(0.0)
                    .clip_x()
                    .child(
                        text(value)
                            .font(if matches!(label, "ID" | "Source" | "File" | "SHA-256") {
                                k.ty.mono
                            } else {
                                p.caption()
                            })
                            .color(k.c.text_base)
                            .selectable(true),
                    ),
            )
            .children(copy_btn)
    };

    let (title, subtitle, hero_bg, body_rows, actions) = match &modal.kind {
        ItemInfoKind::Sfx(item) => {
            let is_playing = s.audio_snap.is_playing(&item.id);
            let live_item = s
                .sfx_results
                .iter()
                .find(|x| x.id == item.id)
                .unwrap_or(item);
            let dur = live_item
                .duration_ms
                .map(sfx::format_duration_ms)
                .unwrap_or_else(|| "-".into());
            let size = live_item
                .byte_size
                .map(format_bytes)
                .unwrap_or_else(|| "Not cached".into());
            let mut rows = vec![info_row("Size", size, None)];
            if let Some(sha) = &live_item.sha256 {
                rows.push(info_row(
                    "SHA-256",
                    format!("{}…{}", &sha[..10], &sha[sha.len() - 6..]),
                    Some(("sha", sha.clone())),
                ));
            }
            rows.push(info_row(
                "Source",
                live_item.mp3_url.clone(),
                Some(("url", live_item.mp3_url.clone())),
            ));
            if let Some(path) = live_item.saved_path.as_ref().or(live_item.cached_path.as_ref()) {
                let ps = path.to_string_lossy().to_string();
                rows.push(info_row("File", ps.clone(), Some(("path", ps))));
            }

            let pid = live_item.id.clone();
            let sid = live_item.id.clone();
            let reveal_btn = live_item
                .saved_path
                .as_ref()
                .or(live_item.cached_path.as_ref())
                .cloned()
                .map(|path| {
                    let ps = path.to_string_lossy().to_string();
                    solid_btn(
                        p,
                        "info-reveal",
                        Some(&crate::ui::icons::FOLDER),
                        "Reveal",
                        false,
                        false,
                        28.0,
                        move |s: &mut AppState| s.reveal_item_file(&ps),
                    )
                });
            let acts = row()
                .w_full()
                .gap(6.0)
                .justify_end()
                .center_y()
                .children(reveal_btn)
                .child(solid_btn(
                    p,
                    "info-save",
                    Some(if live_item.saved_path.is_some() {
                        &crate::ui::icons::CHECK
                    } else {
                        &crate::ui::icons::DOWNLOAD
                    }),
                    if live_item.saved_path.is_some() { "Saved" } else { "Save" },
                    false,
                    false,
                    28.0,
                    move |s: &mut AppState| s.save_sfx_item(&sid),
                ))
                .child(solid_btn(
                    p,
                    "info-play",
                    Some(if is_playing {
                        &crate::ui::icons::PAUSE_FILLED
                    } else {
                        &crate::ui::icons::PLAY_FILLED
                    }),
                    if is_playing { "Pause" } else { "Play" },
                    true,
                    false,
                    28.0,
                    move |s: &mut AppState| s.toggle_sfx_play(&pid),
                ));

            let art = el()
                .w_full()
                .h_full()
                .fill(k.c.layer_02)
                .center()
                .child(icon_glyph(&crate::ui::icons::VOLUME_2, 28.0, k.c.icon_muted))
                .a11y_hidden();

            (live_item.title.clone(), format!("SFX · {dur}"), Some((art, false)), rows, acts)
        }
        ItemInfoKind::YtDlp(item, cover_img) => {
            let is_playing = s.audio_snap.is_playing(&item.id);
            let dur = item
                .duration_secs
                .map(|d| sfx::format_duration_ms((d * 1000.0).round() as u64))
                .unwrap_or_else(|| "-".into());
            let mut rows = Vec::new();
            if item.failed {
                rows.push(info_row("Status", format!("{} · Failed", item.ext), None));
            } else {
                for (k_lbl, v_str) in crate::tools::ytdlp::format_codec_and_quality_rows(item) {
                    rows.push(info_row(k_lbl, v_str, None));
                }
            }
            if let Some(err) = &item.error {
                let err_copy = err.clone();
                let is_copied = copied_key == Some("err");
                rows.push(
                    row()
                        .w_full()
                        .gap(8.0)
                        .child(
                            text("Error")
                                .font(p.micro())
                                .color(k.c.text_faint)
                                .w(68.0)
                                .a11y_hidden(),
                        )
                        .child(
                            el().grow(1.0)
                                .min_w(0.0)
                                .child(
                                    text(err.clone())
                                        .font(p.caption())
                                        .color(k.c.danger.icon)
                                        .wrap()
                                        .selectable(true),
                                ),
                        )
                        .child(tile_icon_btn(
                            p,
                            "info-copy-err",
                            if is_copied { "Copied" } else { "Copy error" },
                            if is_copied {
                                &crate::ui::icons::CHECK
                            } else {
                                &crate::ui::icons::COPY
                            },
                            24.0,
                            is_copied,
                            false,
                            move |s: &mut AppState| s.copy_info_field("err", &err_copy),
                        )),
                );
            }
            if !item.media_id.is_empty() {
                rows.push(info_row(
                    "ID",
                    item.media_id.clone(),
                    Some(("id", item.media_id.clone())),
                ));
            }
            if !item.source_url.is_empty() {
                rows.push(info_row(
                    "Source",
                    item.source_url.clone(),
                    Some(("url", item.source_url.clone())),
                ));
            }
            let ps = item.path.to_string_lossy().to_string();
            if !item.failed && !ps.is_empty() {
                rows.push(info_row("File", ps.clone(), Some(("path", ps.clone()))));
            }

            let finished_idx = s
                .yt_finished
                .iter()
                .position(|(it, _)| it.id == item.id);
            let acts = if item.failed {
                let log_btn = finished_idx.map(|i| {
                    solid_btn(
                        p,
                        "info-log",
                        Some(&crate::ui::icons::TERMINAL),
                        "Log",
                        false,
                        false,
                        28.0,
                        move |s: &mut AppState| {
                            s.close_item_info();
                            s.open_yt_item_log(i);
                        },
                    )
                });
                let retry_btn = finished_idx.map(|i| {
                    solid_btn(
                        p,
                        "info-retry",
                        Some(&crate::ui::icons::ROTATE_CW),
                        "Retry",
                        true,
                        false,
                        28.0,
                        move |s: &mut AppState| s.retry_yt_item(i),
                    )
                });
                row()
                    .w_full()
                    .gap(6.0)
                    .justify_end()
                    .center_y()
                    .children(log_btn)
                    .children(retry_btn)
            } else {
                let pid = item.id.clone();
                let play_btn = item.is_audio.then(|| {
                    solid_btn(
                        p,
                        "info-play",
                        Some(if is_playing {
                            &crate::ui::icons::PAUSE_FILLED
                        } else {
                            &crate::ui::icons::PLAY_FILLED
                        }),
                        if is_playing { "Pause" } else { "Play" },
                        true,
                        false,
                        28.0,
                        move |s: &mut AppState| s.toggle_yt_preview_play(&pid),
                    )
                });
                row()
                    .w_full()
                    .gap(6.0)
                    .justify_end()
                    .center_y()
                    .child(solid_btn(
                        p,
                        "info-reveal",
                        Some(&crate::ui::icons::FOLDER),
                        "Reveal",
                        false,
                        false,
                        28.0,
                        move |s: &mut AppState| s.reveal_item_file(&ps),
                    ))
                    .children(play_btn)
            };

            let hero = if item.failed {
                let art = el()
                    .w_full()
                    .h_full()
                    .fill(k.c.layer_02)
                    .center()
                    .child(icon_glyph(
                        &crate::ui::icons::ALERT_CIRCLE,
                        28.0,
                        k.c.danger.icon,
                    ))
                    .a11y_hidden();
                Some((art, false))
            } else if let Some(img) = cover_img {
                let art = el()
                    .w_full()
                    .h_full()
                    .fill(k.c.layer_02)
                    .pixels_fit(img.pixels(), SurfaceFit::Fill)
                    .a11y_hidden();
                Some((art, true))
            } else {
                let art = el()
                    .w_full()
                    .h_full()
                    .fill(k.c.layer_02)
                    .center()
                    .child(icon_glyph(
                        if item.is_audio {
                            &crate::ui::icons::MUSIC
                        } else {
                            &crate::ui::icons::FILM
                        },
                        28.0,
                        k.c.icon_muted,
                    ))
                    .a11y_hidden();
                Some((art, false))
            };

            let sub = if item.failed {
                format!("{} · Failed", item.ext)
            } else {
                format!("{} · {} · {}", item.ext, format_bytes(item.byte_size), dur)
            };

            (item.title.clone(), sub, hero, rows, acts)
        }
    };

    let has_cover = hero_bg.as_ref().is_some_and(|(_, has_art)| *has_art);
    let header_h = if has_cover { 176.0 } else { 96.0 };
    let hero_el = hero_bg.map(|(art, _)| art);
    let close_pill = el()
        .key("item-info-close")
        .role("button")
        .label("Close details")
        .help("Close: dismiss details dialog")
        .focusable(true)
        .cursor(rune::Cursor::Pointer)
        .pin(None, Some(10.0), Some(10.0), None)
        .w(28.0)
        .h(28.0)
        .radius(14.0)
        .fill(Color::srgba_u8(12, 12, 14, 150))
        .hover(Color::srgba_u8(32, 32, 38, 200))
        .center()
        .on_press(|s: &mut AppState| s.close_item_info())
        .child(icon_glyph(&crate::ui::icons::X, 14.0, k.c.text_base));

    let hero_header = el()
        .key("item-info-hero")
        .w_full()
        .h(header_h)
        .clip_x()
        .clip_y()
        .children(hero_el)
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .linear_gradient(
                    std::f32::consts::PI,
                    &[
                        (0.0, Color::srgba_u8(14, 14, 16, if has_cover { 28 } else { 10 })),
                        (0.42, Color::srgba_u8(14, 14, 16, if has_cover { 110 } else { 60 })),
                        (0.80, Color::srgba_u8(18, 18, 21, 228)),
                        (1.0, k.c.bg_deep),
                    ],
                )
                .a11y_hidden(),
        )
        .child(
            col()
                .pin(Some(14.0), None, Some(14.0), Some(10.0))
                .gap(2.0)
                .child(
                    text(title)
                        .font(p.heading())
                        .color(k.c.text_base)
                        .max_lines(2),
                )
                .child(
                    text(subtitle)
                        .font(p.caption())
                        .color(k.c.text_muted)
                        .max_lines(1),
                ),
        )
        .child(close_pill);

    let mut body = col().w_full().gap(8.0);
    for r in body_rows {
        body = body.child(r);
    }

    let card = col()
        .key("item-info-card")
        .w_full()
        .max_w(420.0)
        .radius(k.radius.lg)
        .fill(k.c.bg_deep)
        .border(p.hair, k.c.border_base)
        .clip_rounded(k.radius.lg)
        .selection_group(true)
        .hit()
        .on_press(|_: &mut AppState| {})
        .transition(Transition::scale(0.94).combined(Transition::opacity()))
        .transition_motion(
            Curve::tween(0.18, Easing::EASE_OUT),
            Curve::tween(0.12, Easing::EASE_IN),
        )
        .enter_in_instant()
        .child(hero_header)
        .child(
            col()
                .w_full()
                .px(14.0)
                .pb(14.0)
                .pt(4.0)
                .gap(12.0)
                .child(body)
                .child(actions),
        );

    modal_backdrop("item-info", card, |s| s.close_item_info())
}

/// Shared modal backdrop with dark scrim, centered card slot, and smooth opacity transition.
pub fn modal_backdrop<F>(prefix: &'static str, card: El, on_close: F) -> El
where
    F: Fn(&mut AppState) + 'static,
{
    use rune::{Curve, Easing, Transition};

    el().key(format!("{prefix}-backdrop"))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .padding(20.0)
        .center()
        .transition(Transition::opacity())
        .transition_motion(
            Curve::tween(0.16, Easing::EASE_OUT),
            Curve::tween(0.12, Easing::EASE_IN),
        )
        .enter_in_instant()
        .child(
            el().key(format!("{prefix}-scrim"))
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .fill(Color::srgba_u8(0, 0, 0, 175))
                .on_press(on_close),
        )
        .child(card)
}

/// Shared trailing right-arrow submit button (or spinner while loading) for search inputs.
pub fn search_submit_btn<F>(
    p: Paint,
    key: &'static str,
    loading: bool,
    help: &'static str,
    on_press: F,
) -> El
where
    F: Fn(&mut AppState) + 'static,
{
    use rune_kit::{ControlSize, IconButton, IconButtonVariant, Spinner};

    if loading {
        el().key(key)
            .w(24.0)
            .h(24.0)
            .center()
            .child(Spinner::new().size(13.0).build(p.k))
    } else {
        el().w(24.0)
            .h(24.0)
            .center()
            .child(
                IconButton::new(&crate::ui::icons::ARROW_RIGHT)
                    .label("Search")
                    .help(help)
                    .variant(IconButtonVariant::Ghost)
                    .control_size(ControlSize::Small)
                    .on_press(on_press)
                    .build(p.k)
                    .key(key),
            )
    }
}

/// Shared padded, outline-free segmented icon toggle with a smoothly gliding active pill.
pub fn pill_toggle<F>(
    p: Paint,
    group_key: &'static str,
    pill_key: &'static str,
    aria_label: &'static str,
    items: &[(&'static str, &'static str, &'static Icon, bool)],
    selected_idx: usize,
    on_pick: F,
) -> El
where
    F: Fn(&mut AppState, usize) + Copy + 'static,
{
    let k = p.k;
    let pad = 3.0;
    let inner_r = (k.radius.sm - 2.0).max(3.0);
    let outer_r = inner_r + pad;
    let mut r = row()
        .key(group_key)
        .role("radiogroup")
        .label(aria_label)
        .h(28.0)
        .padding(pad)
        .gap(2.0)
        .center_y()
        .radius(outer_r)
        .fill(k.c.layer_01)
        .border(p.hair, k.c.border_muted);

    for (idx, &(btn_key, tip, ic_ref, _)) in items.iter().enumerate() {
        let active = idx == selected_idx;
        let pill = active.then(|| {
            el().key(pill_key)
                .matched(pill_key)
                .matched_in_place()
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(inner_r)
                .fill(k.c.layer_03)
                .a11y_hidden()
        });
        r = r.child(
            el().key(btn_key)
                .role("radio")
                .label(tip)
                .help(tip)
                .checked(active)
                .focusable(true)
                .cursor(rune::Cursor::Pointer)
                .w(24.0)
                .h(22.0)
                .radius(inner_r)
                .hover(if active { k.c.layer_03 } else { k.c.layer_02 })
                .on_press(move |s: &mut AppState| on_pick(s, idx))
                .children(pill)
                .child(
                    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                        .center()
                        .child(icon_glyph(
                            ic_ref,
                            13.0,
                            if active { k.c.text_base } else { k.c.icon_muted },
                        ))
                        .a11y_hidden(),
                ),
        );
    }
    r
}
