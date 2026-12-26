use crate::cache;
use crate::config::{PinnedTab, SearchMode};
use crate::state::{AppState, Route, SettingsTab};
use crate::tools::ytdlp::{self, MediaLinkKind, YtAudioFormat, YtMode, YtVideoContainer, YtVideoQuality};
use crate::ui::components::{Paint, icon_glyph};
use crate::ui::icons as ic;
use rune::{Cursor, El, Icon, ScrollSpec, Tx, col, el, row, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Keybind, Placement,
    SegmentedControl, TextInput, popover,
};

pub fn view(s: &AppState, p: Paint, avail_w: f32, overlays: &mut Vec<El>) -> El {
    let k = p.k;
    let detected_link = ytdlp::detect_media_link_kind(&s.home_query.text);

    let search_input = TextInput::new(&s.home_query)
        .width(None)
        .height(36.0)
        .leading_icon(match detected_link {
            Some(MediaLinkKind::YouTubeMusic) => &ic::MUSIC,
            Some(MediaLinkKind::YouTube) => &ic::LINK,
            None => &ic::SEARCH,
        })
        .leading_icon_size(14.0)
        .placeholder(match detected_link {
            Some(MediaLinkKind::YouTubeMusic) => "YouTube Music link detected",
            Some(MediaLinkKind::YouTube) => "YouTube link detected",
            None => match s.search_mode {
                SearchMode::Gifs => "Search animated GIFs, reactions…",
                _ => "Search images, overlays, or paste a YouTube link…",
            },
        })
        .on_edit(|s: &mut AppState| &mut s.home_query)
        .on_focus_change(|s: &mut AppState, focused, _| {
            if focused {
                s.home_search_focused = true;
            } else if !s.ac_list_hovered {
                s.home_search_focused = false;
                s.hovered_ac_item = None;
            }
        })
        .on_submit(|s: &mut AppState, tx: &mut Tx| s.submit_home_search(tx))
        .build(k)
        .key("home-search-input");

    let morph_spacer = (s.search_morph_cur_w > 0.5 && s.search_morph_t() < 0.999)
        .then(|| el().w(s.search_morph_cur_w).h(36.0).a11y_hidden());
    let search_anchor = row()
        .key("home-search-anchor")
        .w_full()
        .gap(0.0)
        .center_y()
        .child(el().grow(1.0).min_w(0.0).child(search_input))
        .children(morph_spacer);

    let suggestions = if s.home_search_focused && detected_link.is_none() {
        s.recent_suggestions(&s.home_query.text)
    } else {
        Vec::new()
    };

    if !suggestions.is_empty() {
        let measured_w = rune::memo::layout_with("home-search-anchor", |r| {
            if r[2].is_finite() && r[2] > 0.0 { r[2].to_bits() } else { 0 }
        })
        .filter(|&b| b != 0)
        .map(f32::from_bits)
        .unwrap_or_else(|| (avail_w - 32.0).max(160.0));

        let mut list = col()
            .key("home-autocomplete")
            .w(measured_w)
            .max_h(220.0)
            .scroll(ScrollSpec::default())
            .scroll_edge_fade(14.0)
            .padding(4.0)
            .gap(1.0)
            .on_hover_change(|s: &mut AppState, hovered, _| {
                s.ac_list_hovered = hovered;
                if !hovered {
                    s.hovered_ac_item = None;
                }
            });

        for (idx, q) in suggestions.into_iter().enumerate() {
            let q_owned = q.clone();
            let q_hover = q.clone();
            let q_del = q.clone();
            let mode = s.search_mode;
            let is_row_hovered = s.hovered_ac_item.as_deref() == Some(q.as_str());
            let mut item_row = row()
                .key(format!("home-ac-{idx}"))
                .role("option")
                .label(q.clone())
                .focusable(true)
                .cursor(Cursor::Pointer)
                .w_full()
                .h(32.0)
                .pl(10.0)
                .pr(4.0)
                .gap(8.0)
                .center_y()
                .radius(k.radius.sm)
                .fill(if is_row_hovered { k.c.hover } else { rune::Color::TRANSPARENT })
                .hover(k.c.hover)
                .press(k.c.pressed)
                .on_hover_change(move |s: &mut AppState, hovered, _| {
                    if hovered {
                        s.ac_list_hovered = true;
                        s.hovered_ac_item = Some(q_hover.clone());
                    } else if s.hovered_ac_item.as_deref() == Some(q_hover.as_str()) {
                        s.hovered_ac_item = None;
                    }
                })
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    s.home_query = rune::TextEdit::new(q_owned.clone());
                    s.media_query = rune::TextEdit::new(q_owned.clone());
                    s.home_search_focused = false;
                    s.ac_list_hovered = false;
                    s.hovered_ac_item = None;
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
                );
            if is_row_hovered {
                item_row = item_row.child(
                    IconButton::new(&ic::X)
                        .label("Delete recent search")
                        .help("Remove from history")
                        .variant(IconButtonVariant::Ghost)
                        .control_size(ControlSize::Small)
                        .on_press(move |s: &mut AppState| {
                            s.remove_recent_query(&q_del);
                            s.hovered_ac_item = None;
                        })
                        .build(k)
                        .key(format!("home-ac-del-{idx}")),
                );
            }
            list = list.child(item_row);
        }
        let surface = popover::raised(k, list, k.radius.md);
        overlays.push(popover::anchored(
            k,
            surface,
            "home-search-anchor",
            Placement::BottomStart,
            4.0,
        ));
    }

    let mode_idx = match s.search_mode {
        SearchMode::Gifs => 1,
        _ => 0,
    };
    let mode_seg = el()
        .key("home-mode-drag")
        .cursor(Cursor::Pointer)
        .on_drag(|s: &mut AppState, drag, _| {
            if drag.cancelled {
                if let Some(orig) = s.home_mode_drag_origin.take() {
                    s.set_search_mode(orig);
                }
                return;
            }
            let origin = *s.home_mode_drag_origin.get_or_insert(s.search_mode);
            if drag.dx >= 18.0 {
                s.set_search_mode(SearchMode::Gifs);
            } else if drag.dx <= -18.0 {
                s.set_search_mode(SearchMode::Images);
            } else if drag.dx.abs() < 6.0 {
                s.set_search_mode(origin);
            }
            if drag.phase == rune::Phase::Up {
                s.home_mode_drag_origin = None;
            }
        })
        .child(
            SegmentedControl::new(&["Images", "GIFs"], Some(mode_idx))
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
                .build(k),
        );

    let left_controls = match detected_link {
        Some(kind) => {
            let effective_mode = if kind == MediaLinkKind::YouTubeMusic {
                YtMode::Audio
            } else {
                s.yt_mode
            };
            let mut controls = row().key("home-yt-controls").gap(4.0).center_y().scroll_x();
            if kind == MediaLinkKind::YouTube {
                controls = controls
                    .child(home_opt_btn(
                        p,
                        "home-yt-audio",
                        "Audio",
                        effective_mode == YtMode::Audio,
                        |s: &mut AppState| s.yt_mode = YtMode::Audio,
                    ))
                    .child(home_opt_btn(
                        p,
                        "home-yt-video",
                        "Video",
                        effective_mode == YtMode::Video,
                        |s: &mut AppState| s.yt_mode = YtMode::Video,
                    ))
                    .child(el().w(1.0).h(14.0).mx(2.0).fill(k.c.border_muted));
            }
            match effective_mode {
                YtMode::Audio => {
                    for fmt in YtAudioFormat::ALL {
                        let active = s.yt_audio_format == fmt;
                        controls = controls.child(home_opt_btn(
                            p,
                            format!("home-yt-afmt-{}", fmt.cli()),
                            fmt.label(),
                            active,
                            move |s: &mut AppState| s.yt_audio_format = fmt,
                        ));
                    }
                }
                YtMode::Video => {
                    for q in YtVideoQuality::ALL {
                        let active = s.yt_video_quality == q;
                        controls = controls.child(home_opt_btn(
                            p,
                            format!("home-yt-vq-{}", q.label().to_lowercase()),
                            q.label(),
                            active,
                            move |s: &mut AppState| s.yt_video_quality = q,
                        ));
                    }
                    controls = controls.child(el().w(1.0).h(14.0).mx(2.0).fill(k.c.border_muted));
                    for c in YtVideoContainer::ALL {
                        let active = s.yt_video_container == c;
                        controls = controls.child(home_opt_btn(
                            p,
                            format!("home-yt-vc-{}", c.cli()),
                            c.label(),
                            active,
                            move |s: &mut AppState| s.yt_video_container = c,
                        ));
                    }
                }
            }
            el().grow(1.0).min_w(0.0).child(controls)
        }
        None => mode_seg,
    };

    let submit_btn = IconButton::new(if detected_link.is_some() {
        &ic::DOWNLOAD
    } else {
        &ic::ARROW_UP
    })
    .label(if detected_link.is_some() { "Download" } else { "Search" })
    .help(if detected_link.is_some() {
        "Open in Music/Video and download"
    } else {
        "Search media"
    })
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
        .child(search_anchor)
        .child(
            row()
                .w_full()
                .justify_between()
                .gap(8.0)
                .center_y()
                .child(left_controls)
                .child(submit_btn),
        );

    // Tools as clean cards: larger logo + title only, right-click to pin/unpin.
    // Separate stub tools (Video, SFX, Music) are shown below, greyed out until implemented.
    let tool_cards = col()
        .key("home-tools")
        .w_full()
        .gap(8.0)
        .child(
            row()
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
                )),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(tool_card(
                    p,
                    "mod-fonts",
                    PinnedTab::Fonts,
                    &ic::TYPE,
                    "Fonts",
                    "Google Fonts Downloader",
                    |s, tx| s.navigate(Route::Fonts, tx),
                ))
                .child(tool_card(
                    p,
                    "mod-removebg",
                    PinnedTab::RemoveBg,
                    &ic::SCISSORS,
                    "Remove BG",
                    "Remove BG",
                    |s, tx| s.navigate(Route::RemoveBg, tx),
                ))
                .child(tool_card(
                    p,
                    "mod-convert",
                    PinnedTab::VideoConvert,
                    &ic::ARROW_LEFT_RIGHT,
                    "Convert",
                    "Video Converter",
                    |s, tx| s.navigate(Route::VideoConvert, tx),
                )),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(tool_card(
                    p,
                    "mod-sfx",
                    PinnedTab::Sfx,
                    &ic::VOLUME_2,
                    "SFX",
                    "Myinstants SFX Grabber",
                    |s, tx| s.navigate(Route::Sfx, tx),
                ))
                .child(tool_card(
                    p,
                    "mod-music",
                    PinnedTab::Music,
                    &ic::MUSIC,
                    "Music",
                    "Music Grabber (yt-dlp)",
                    |s, tx| s.navigate(Route::Music, tx),
                ))
                .child(tool_card(
                    p,
                    "mod-video",
                    PinnedTab::Video,
                    &ic::VIDEO,
                    "Video",
                    "Video Grabber (yt-dlp)",
                    |s, tx| s.navigate(Route::Video, tx),
                )),
        );

    let hotkey_owned = crate::config::hotkey_keys(&s.config.global_hotkey);
    let hotkey_refs: Vec<&str> = hotkey_owned.iter().map(|s| s.as_str()).collect();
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
                .child(Keybind::new(&hotkey_refs).build(k)),
        );

    col()
        .key("home-view")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .scroll_edge_fade(18.0)
        .fill(k.c.surface_base)
        .padding(12.0)
        .gap(10.0)
        .child(composer)
        .child(tool_cards)
        .child(el().grow(1.0))
        .child(footer_row)
}

fn home_opt_btn<F>(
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
        .h(26.0)
        .px(8.0)
        .center_y()
        .radius(k.radius.sm)
        .fill(bg)
        .hover(hover_bg)
        .press(k.c.pressed)
        .on_press(on_press)
        .child(text(label).font(p.micro()).color(fg).a11y_hidden())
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
        .h(88.0)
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
        .child(icon_glyph(ic_ref, 26.0, k.c.icon_base))
        .child(
            text(title)
                .font(p.label())
                .color(k.c.text_base)
                .a11y_hidden(),
        )
}
