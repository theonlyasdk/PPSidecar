use crate::cache;
use crate::config::{PinnedTab, SearchMode};
use crate::state::{AppState, Route, SettingsTab};
use crate::ui::components::{Paint, icon_glyph};
use crate::ui::icons as ic;
use rune::{Cursor, El, Icon, ScrollSpec, Tx, col, el, row, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Keybind, SegmentedControl,
    TextInput,
};

pub fn view(s: &AppState, p: Paint) -> El {
    let k = p.k;

    let search_input = TextInput::new(&s.home_query)
        .width(None)
        .height(40.0)
        .text_style(p.heading())
        .leading_icon(&ic::SEARCH)
        .leading_icon_size(16.0)
        .placeholder(match s.search_mode {
            SearchMode::Gifs => "Search animated GIFs, reactions…",
            _ => "Search images, overlays, textures…",
        })
        .on_edit(|s: &mut AppState| &mut s.home_query)
        .on_focus_change(|s: &mut AppState, focused, _| {
            s.home_search_focused = focused;
        })
        .on_submit(|s: &mut AppState, tx: &mut Tx| s.submit_home_search(tx))
        .build(k)
        .key("home-search-input");

    let suggestions = if s.home_search_focused {
        s.recent_suggestions(&s.home_query.text)
    } else {
        Vec::new()
    };

    let autocomplete = (!suggestions.is_empty()).then(|| {
        let mut list = col()
            .key("home-autocomplete")
            .w_full()
            .padding(4.0)
            .gap(1.0)
            .radius(k.radius.md)
            .fill(k.c.layer_01)
            .border(p.hair, k.c.border_base);

        for (idx, q) in suggestions.into_iter().enumerate() {
            let q_owned = q.clone();
            let mode = s.search_mode;
            list = list.child(
                row()
                    .key(format!("home-ac-{idx}"))
                    .role("option")
                    .label(q.clone())
                    .focusable(true)
                    .cursor(Cursor::Pointer)
                    .w_full()
                    .h(30.0)
                    .px(8.0)
                    .gap(8.0)
                    .center_y()
                    .radius(k.radius.sm)
                    .hover(k.c.hover)
                    .press(k.c.pressed)
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        s.home_query = rune::TextEdit::new(q_owned.clone());
                        s.media_query = rune::TextEdit::new(q_owned.clone());
                        s.home_search_focused = false;
                        s.search_mode = mode;
                        s.navigate(Route::Media, tx);
                        s.start_search();
                    })
                    .child(icon_glyph(&ic::HISTORY, 13.0, k.c.icon_muted))
                    .child(
                        text(q)
                            .font(p.ui())
                            .color(k.c.text_base)
                            .grow(1.0)
                            .min_w(0.0)
                            .clip_x()
                            .a11y_hidden(),
                    ),
            );
        }
        list
    });

    let mode_idx = match s.search_mode {
        SearchMode::Gifs => 1,
        _ => 0,
    };
    let mode_seg = SegmentedControl::new(&["Images", "GIFs"], Some(mode_idx))
        .key("home-mode-seg")
        .label("Search mode")
        .icon(0, &ic::IMAGE)
        .icon(1, &ic::FILM)
        .help(0, "Search static images and PNG overlays")
        .help(1, "Search animated GIFs")
        .fit()
        .flat()
        .on_pick(|s: &mut AppState, i, _| {
            let next = if i == 1 {
                SearchMode::Gifs
            } else {
                SearchMode::Images
            };
            s.set_search_mode(next);
        })
        .build(k);

    let submit_btn = IconButton::new(&ic::ARROW_UP)
        .label("Search")
        .help("Search media")
        .variant(IconButtonVariant::Submit)
        .control_size(ControlSize::Regular)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.submit_home_search(tx))
        .build(k)
        .key("home-search-go");

    // Clean, borderless composer directly on surface_base (no outer card wrapper).
    let composer = col()
        .key("home-composer")
        .w_full()
        .gap(8.0)
        .child(search_input)
        .children(autocomplete)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(mode_seg)
                .child(submit_btn),
        );

    // Tools as clean cards: logo + title only, right-click to pin/unpin.
    let tool_cards = row()
        .key("home-tools")
        .w_full()
        .gap(8.0)
        .child(tool_card(
            p,
            "mod-media",
            PinnedTab::Media,
            &ic::LAYOUT_GRID,
            "Media",
            "Search images and GIFs",
            |s, tx| s.navigate(Route::Media, tx),
        ))
        .child(tool_card(
            p,
            "mod-notes",
            PinnedTab::Notes,
            &ic::NOTEBOOK_PEN,
            "Notes",
            "Open Notepad",
            |s, tx| s.navigate(Route::Notes, tx),
        ))
        .child(tool_card(
            p,
            "mod-browser",
            PinnedTab::Browser,
            &ic::GLOBE,
            "Browser",
            "Open web browser",
            |s, tx| s.navigate(Route::Browser, tx),
        ))
        .child(tool_card(
            p,
            "mod-settings",
            PinnedTab::Settings,
            &ic::SETTINGS,
            "Settings",
            "Open preferences",
            |s, tx| s.navigate(Route::Settings(SettingsTab::General), tx),
        ));

    let hotkey_keys = crate::config::hotkey_keys(&s.config.global_hotkey);
    let footer_row = row()
        .w_full()
        .justify_between()
        .center_y()
        .child(
            Button::new("Downloads")
                .variant(ButtonVariant::GhostMuted)
                .icon(&ic::FOLDER)
                .control_size(ControlSize::Small)
                .help("Open Downloads folder in Explorer")
                .on_press(|s: &mut AppState| {
                    let dir = cache::resolve_downloads_dir(s.config.override_root_opt());
                    if let Err(e) = cache::open_folder_sync(&dir) {
                        s.show_toast(e, true);
                    }
                })
                .build(k)
                .key("home-open-dl"),
        )
        .child(
            row()
                .gap(6.0)
                .center_y()
                .child(text("Toggle").font(p.caption()).color(k.c.text_muted))
                .child(Keybind::new(&hotkey_keys).build(k)),
        );

    col()
        .key("home-view")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .fill(k.c.surface_base)
        .padding(16.0)
        .gap(18.0)
        .child(composer)
        .child(
            col()
                .w_full()
                .gap(8.0)
                .child(text("Tools").font(p.micro()).color(k.c.text_muted))
                .child(tool_cards),
        )
        .child(el().grow(1.0))
        .child(footer_row)
}

fn tool_card(
    p: Paint,
    key: &'static str,
    pin_tab: PinnedTab,
    ic_ref: &'static Icon,
    title: &'static str,
    tooltip: &'static str,
    action: fn(&mut AppState, &mut Tx),
) -> El {
    let k = p.k;
    col()
        .key(key)
        .role("button")
        .label(title)
        .help(tooltip)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .grow(1.0)
        .min_w(0.0)
        .h(84.0)
        .padding(12.0)
        .gap(10.0)
        .center()
        .radius(k.radius.md)
        .fill(k.c.layer_01)
        .border(p.hair, k.c.border_muted)
        .hover(k.c.hover)
        .press(k.c.pressed)
        .on_press(action)
        .on_secondary_press(move |s: &mut AppState, pt, _| {
            s.open_overlay = None;
            s.pin_ctx_menu = Some((Some(pin_tab), pt));
        })
        .child(icon_glyph(ic_ref, 20.0, k.c.icon_base))
        .child(
            text(title)
                .font(p.label())
                .color(k.c.text_base)
                .a11y_hidden(),
        )
}
