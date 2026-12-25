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
