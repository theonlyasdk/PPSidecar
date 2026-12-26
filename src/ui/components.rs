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
    /// Page / view heading — 14 / 21, weight 500.
    #[inline]
    pub fn heading(self) -> TextStyle {
        self.k.ty.body_medium
    }

    /// Primary UI label (titles, rows, nav items, cards, active breadcrumb) — 13 / 20, weight 530.
    #[inline]
    pub fn label(self) -> TextStyle {
        self.k.ty.ui_medium
    }

    /// Regular UI copy (inactive breadcrumbs, hints, inputs) — 13 / 20, weight 440.
    #[inline]
    pub fn ui(self) -> TextStyle {
        self.k.ty.ui
    }

    /// Secondary metadata — 12 / 18, weight 400.
    #[inline]
    pub fn caption(self) -> TextStyle {
        self.k.ty.text_xsmall
    }

    /// Compact section header, badge, chip, or keybind hint — 11 / 12, weight 530.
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
    let mut b = el()
        .key(key.into())
        .role("button")
        .label(label.into())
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
    use rune::SurfaceFit;

    let k = p.k;
    let vp_w = rune::memo::layout_with("ppsidecar-root", |r| {
        if r[2].is_finite() && r[2] > 0.0 { r[2].to_bits() } else { 0 }
    })
    .filter(|&b| b != 0)
    .map(f32::from_bits)
    .unwrap_or(540.0);
    let vp_h = rune::memo::layout_with("ppsidecar-root", |r| {
        if r[3].is_finite() && r[3] > 0.0 { r[3].to_bits() } else { 0 }
    })
    .filter(|&b| b != 0)
    .map(f32::from_bits)
    .unwrap_or(720.0);

    let ease = if let Some(closing_at) = modal.closing_at {
        let t = (closing_at.elapsed().as_secs_f32() / 0.20).clamp(0.0, 1.0);
        (1.0 - t).powi(3)
    } else {
        let t = (modal.opened_at.elapsed().as_secs_f32() / 0.28).clamp(0.0, 1.0);
        1.0 - (1.0 - t).powi(3)
    };

    let target_w = (vp_w - 40.0).clamp(260.0, 420.0);
    let target_h = match &modal.kind {
        ItemInfoKind::Sfx(_) => 290.0_f32.min((vp_h - 48.0).max(220.0)),
        ItemInfoKind::YtDlp(_, _) => 320.0_f32.min((vp_h - 48.0).max(240.0)),
    };
    let target_x = (vp_w - target_w) * 0.5;
    let target_y = (vp_h - target_h) * 0.5;

    let (x, y, w, h) = if let Some([ox, oy, ow, oh]) = modal.origin_rect {
        let lerp = |a: f32, b: f32| a + (b - a) * ease;
        (
            lerp(ox, target_x),
            lerp(oy, target_y),
            lerp(ow.max(120.0), target_w),
            lerp(oh.max(40.0), target_h),
        )
    } else {
        let scale = 0.90 + 0.10 * ease;
        let sw = target_w * scale;
        let sh = target_h * scale;
        ((vp_w - sw) * 0.5, (vp_h - sh) * 0.5, sw, sh)
    };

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
                    .child(text(value).font(k.ty.mono).color(k.c.text_base)),
            )
            .children(copy_btn)
    };

    let (title, leading_art, body_rows, actions) = match &modal.kind {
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
                .unwrap_or_else(|| "—".into());
            let size = live_item
                .byte_size
                .map(format_bytes)
                .unwrap_or_else(|| "Not cached".into());
            let mut rows = vec![
                info_row("Duration", dur, None),
                info_row("Size", size, None),
            ];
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
                .w(44.0)
                .h(44.0)
                .radius(k.radius.sm)
                .fill(k.c.layer_02)
                .center()
                .child(icon_glyph(&crate::ui::icons::VOLUME_2, 20.0, k.c.icon_base));

            (live_item.title.clone(), art, rows, acts)
        }
        ItemInfoKind::YtDlp(item, cover_img) => {
            let is_playing = s.audio_snap.is_playing(&item.id);
            let dur = item
                .duration_secs
                .map(|d| sfx::format_duration_ms((d * 1000.0).round() as u64))
                .unwrap_or_else(|| "—".into());
            let mut rows = vec![
                info_row("Format", format!("{}  ·  {}", item.ext, format_bytes(item.byte_size)), None),
                info_row("Duration", dur, None),
            ];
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
            rows.push(info_row("File", ps.clone(), Some(("path", ps.clone()))));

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
            let acts = row()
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
                .children(play_btn);

            let art = if let Some(img) = cover_img {
                el().w(48.0)
                    .h(48.0)
                    .radius(k.radius.sm)
                    .clip_rounded(k.radius.sm)
                    .fill(k.c.layer_02)
                    .pixels_fit(img.pixels(), SurfaceFit::Fill)
            } else {
                el().w(48.0)
                    .h(48.0)
                    .radius(k.radius.sm)
                    .fill(k.c.layer_02)
                    .center()
                    .child(icon_glyph(
                        if item.is_audio {
                            &crate::ui::icons::MUSIC
                        } else {
                            &crate::ui::icons::FILM
                        },
                        20.0,
                        k.c.icon_muted,
                    ))
            };

            (item.title.clone(), art, rows, acts)
        }
    };

    let mut body = col().w_full().grow(1.0).min_h(0.0).gap(8.0).clip_y();
    for r in body_rows {
        body = body.child(r);
    }

    let card = col()
        .key("item-info-card")
        .pin(Some(x), Some(y), None, None)
        .w(w)
        .h(h)
        .padding(14.0)
        .gap(12.0)
        .opacity(ease.clamp(0.0, 1.0))
        .radius(k.radius.lg)
        .fill(k.c.bg_deep)
        .border(p.hair, k.c.border_base)
        .clip_rounded(k.radius.lg)
        .child(
            row()
                .w_full()
                .gap(10.0)
                .center_y()
                .justify_between()
                .child(
                    row()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(10.0)
                        .center_y()
                        .child(leading_art)
                        .child(
                            el().grow(1.0)
                                .min_w(0.0)
                                .child(text(title).font(p.label()).color(k.c.text_base).wrap()),
                        ),
                )
                .child(tile_icon_btn(
                    p,
                    "item-info-close",
                    "Close",
                    &crate::ui::icons::X,
                    26.0,
                    false,
                    false,
                    |s: &mut AppState| s.close_item_info(),
                )),
        )
        .child(el().w_full().h(p.hair).fill(k.c.border_muted).a11y_hidden())
        .child(body)
        .child(actions);

    el().key("item-info-backdrop")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .child(
            el().key("item-info-scrim")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .fill(Color::srgba_u8(0, 0, 0, (170.0 * ease).round() as u8))
                .on_press(|s: &mut AppState| s.close_item_info()),
        )
        .child(card)
}
