use crate::config::SearchMode;
use crate::providers::{CacheState, MediaItem, ProviderState};
use crate::state::{AppState, AspectFilter, SortMode};
use crate::ui::components::{Paint, icon_glyph};
use crate::ui::icons as ic;
use rune::{
    Color, Cursor, DragItem, El, Key, ScrollSpec, SurfaceFit, Transition, Tx, col, el, row, text,
};
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, SegmentedControl, Select,
    SelectAppearance, TextInput,
};
use std::path::PathBuf;

pub fn view(s: &AppState, p: Paint, avail_w: f32, overlays: &mut Vec<El>) -> El {
    let k = p.k;

    let seg_active = if s.show_saved {
        Some(2)
    } else {
        match s.search_mode {
            SearchMode::Images => Some(0),
            SearchMode::Gifs => Some(1),
            SearchMode::Video | SearchMode::Sfx | SearchMode::Music => None,
        }
    };
    let mode_seg = SegmentedControl::new(&["Images", "GIFs", "Saved"], seg_active)
        .key("media-mode-seg")
        .label("Media type")
        .icon(0, &ic::IMAGE)
        .icon(1, &ic::FILM)
        .icon(2, &ic::STAR)
        .help(0, "Search images (Bing, Openverse, Wikimedia)")
        .help(1, "Search GIFs (Tenor, Giphy, Bing)")
        .help(2, "Saved favorites and custom packs")
        .fit()
        .flat()
        .on_pick(|s: &mut AppState, i, _| {
            if i == 2 {
                s.show_saved = true;
            } else {
                s.show_saved = false;
                let next = if i == 1 {
                    SearchMode::Gifs
                } else {
                    SearchMode::Images
                };
                s.set_search_mode(next);
            }
        })
        .build(k);

    let stub_tabs = row()
        .key("media-stub-tabs")
        .gap(4.0)
        .center_y()
        .child(stub_chip(s, p, "tab-video", &ic::VIDEO, "Video", SearchMode::Video))
        .child(stub_chip(s, p, "tab-sfx", &ic::VOLUME_2, "SFX", SearchMode::Sfx))
        .child(stub_chip(s, p, "tab-music", &ic::MUSIC, "Music", SearchMode::Music));

    let search_input = TextInput::new(&s.media_query)
        .width(None)
        .leading_icon(&ic::SEARCH)
        .leading_icon_size(14.0)
        .placeholder(match s.search_mode {
            SearchMode::Gifs => "Search GIFs…",
            SearchMode::Video => "Stock video (coming soon)…",
            SearchMode::Sfx => "Sound effects (coming soon)…",
            SearchMode::Music => "Music tracks (coming soon)…",
            SearchMode::Images => "Search images…",
        })
        .on_edit(|s: &mut AppState| &mut s.media_query)
        .on_focus_change(|s: &mut AppState, focused, _| {
            s.media_search_focused = focused;
        })
        .on_submit(|s: &mut AppState, _| s.start_search())
        .build(k)
        .key("media-search-input");

    let search_btn = IconButton::new(if s.searching { &ic::X } else { &ic::ARROW_RIGHT })
        .label("Search")
        .help(if s.searching {
            "Restart search"
        } else {
            "Search media"
        })
        .variant(IconButtonVariant::Neutral)
        .control_size(ControlSize::Large)
        .on_press(|s: &mut AppState| s.start_search())
        .build(k)
        .key("media-search-btn");

    let search_bar = row()
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .center_y()
        .child(el().grow(1.0).min_w(0.0).child(search_input))
        .child(search_btn);

    let suggestions = if s.media_search_focused {
        s.recent_suggestions(&s.media_query.text)
    } else {
        Vec::new()
    };

    let autocomplete = (!suggestions.is_empty()).then(|| {
        let mut list = col()
            .key("media-autocomplete")
            .w_full()
            .padding(4.0)
            .gap(1.0)
            .radius(k.radius.md)
            .fill(k.c.layer_01)
            .border(p.hair, k.c.border_base);

        for (idx, q) in suggestions.into_iter().enumerate() {
            let q_owned = q.clone();
            list = list.child(
                row()
                    .key(format!("media-ac-{idx}"))
                    .role("option")
                    .label(q.clone())
                    .focusable(true)
                    .cursor(Cursor::Pointer)
                    .w_full()
                    .h(28.0)
                    .px(8.0)
                    .gap(8.0)
                    .center_y()
                    .radius(k.radius.sm)
                    .hover(k.c.hover)
                    .press(k.c.pressed)
                    .on_press(move |s: &mut AppState| {
                        s.media_query = rune::TextEdit::new(q_owned.clone());
                        s.media_search_focused = false;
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

    let sort_options = [
        SortMode::Smart.label(),
        SortMode::Resolution.label(),
        SortMode::Source.label(),
    ];
    let sort_select = Select::new("sort-select", &sort_options)
        .label("Sort results")
        .appearance(SelectAppearance::Inline)
        .current(Some(s.sort_mode.label()))
        .open(s.is_overlay_open("sort-select"))
        .on_toggle(|s: &mut AppState| s.toggle_overlay("sort-select"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .on_choose(|s: &mut AppState, v, _| {
            s.sort_mode = match v {
                "Resolution" => SortMode::Resolution,
                "Source" => SortMode::Source,
                _ => SortMode::Smart,
            };
            s.open_overlay = None;
        })
        .build(k, overlays);

    let aspect_options = [
        AspectFilter::Any.label(),
        AspectFilter::Ratio16x9.label(),
        AspectFilter::Ratio9x16.label(),
        AspectFilter::Ratio1x1.label(),
    ];
    let aspect_select = Select::new("aspect-select", &aspect_options)
        .label("Aspect ratio filter")
        .appearance(SelectAppearance::Inline)
        .current(Some(s.aspect_filter.label()))
        .open(s.is_overlay_open("aspect-select"))
        .on_toggle(|s: &mut AppState| s.toggle_overlay("aspect-select"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .on_choose(|s: &mut AppState, v, _| {
            s.aspect_filter = match v {
                "16:9" => AspectFilter::Ratio16x9,
                "9:16" => AspectFilter::Ratio9x16,
                "1:1" => AspectFilter::Ratio1x1,
                _ => AspectFilter::Any,
            };
            s.open_overlay = None;
        })
        .build(k, overlays);

    let alpha_btn = Button::new("Alpha")
        .variant(if s.alpha_only {
            ButtonVariant::Neutral
        } else {
            ButtonVariant::GhostMuted
        })
        .icon(&ic::LAYERS)
        .control_size(ControlSize::Small)
        .pressed(s.alpha_only)
        .help("Filter to transparent / PNG assets")
        .on_press(|s: &mut AppState| s.alpha_only = !s.alpha_only)
        .build(k)
        .key("filter-alpha");

    let filter_bar = row()
        .w_full()
        .min_w(0.0)
        .clip_x()
        .gap(6.0)
        .center_y()
        .justify_between()
        .child(mode_seg)
        .child(
            row()
                .min_w(0.0)
                .gap(2.0)
                .center_y()
                .child(sort_select)
                .child(aspect_select)
                .child(alpha_btn),
        );

    let mut status_row = row().w_full().min_w(0.0).clip_x().gap(4.0).center_y();
    if !s.statuses.is_empty() {
        let visible_count = s.results.iter().filter(|it| !s.thumb_failed.contains(&it.id)).count();
        let all_active = s.active_source_filter.is_none();
        status_row = status_row.child(
            Button::new(format!("All ({visible_count})"))
                .variant(if all_active {
                    ButtonVariant::Neutral
                } else {
                    ButtonVariant::GhostMuted
                })
                .control_size(ControlSize::Small)
                .pressed(all_active)
                .help("Show results from all providers")
                .on_press(|s: &mut AppState| s.active_source_filter = None)
                .build(k)
                .key("src-all"),
        );
        for st in &s.statuses {
            let src_id = st.id.clone();
            let active = s.active_source_filter.as_deref() == Some(src_id.as_str());
            let valid_n = s
                .results
                .iter()
                .filter(|it| it.source == st.id && !s.thumb_failed.contains(&it.id))
                .count();
            let label = match st.state {
                ProviderState::Ok => format!("{} ({valid_n})", st.label),
                ProviderState::Empty => format!("{} (0)", st.label),
                ProviderState::Throttled => {
                    format!("{} ({})", st.label, st.message.as_deref().unwrap_or("limit"))
                }
                ProviderState::Error => {
                    format!("{} ({})", st.label, st.message.as_deref().unwrap_or("err"))
                }
            };
            let st_ic = match st.state {
                ProviderState::Ok => Some(&ic::CHECK_CIRCLE_2),
                ProviderState::Throttled => Some(&ic::ALERT_TRIANGLE),
                ProviderState::Error => Some(&ic::ALERT_CIRCLE),
                ProviderState::Empty => None,
            };
            let mut b = Button::new(label)
                .variant(if active {
                    ButtonVariant::Neutral
                } else {
                    ButtonVariant::GhostMuted
                })
                .control_size(ControlSize::Small)
                .pressed(active)
                .help(format!("Filter to {}", st.label))
                .on_press(move |s: &mut AppState| {
                    if s.active_source_filter.as_deref() == Some(src_id.as_str()) {
                        s.active_source_filter = None;
                    } else {
                        s.active_source_filter = Some(src_id.clone());
                    }
                });
            if let Some(icon_ref) = st_ic {
                b = b.icon(icon_ref);
            }
            status_row = status_row.child(b.build(k).key(format!("src-{}", st.id)));
        }
    }

    let saved_items: Vec<MediaItem> = if s.show_saved {
        s.favorites.all_items(s.active_pack_filter.as_deref())
    } else {
        Vec::new()
    };
    let items: Vec<&MediaItem> = if s.show_saved {
        saved_items.iter().collect()
    } else {
        s.filtered_results()
    };
    let cols: usize = if avail_w >= 720.0 { 3 } else { 2 };

    let saved_pack_bar = s.show_saved.then(|| {
        let mut pack_row = row()
            .key("saved-pack-bar")
            .w_full()
            .min_w(0.0)
            .gap(4.0)
            .center_y()
            .scroll(ScrollSpec::default());
        let all_active = s.active_pack_filter.is_none();
        pack_row = pack_row.child(
            Button::new(format!("All ({})", s.favorites.total_count()))
                .variant(if all_active { ButtonVariant::Neutral } else { ButtonVariant::GhostMuted })
                .control_size(ControlSize::Small)
                .pressed(all_active)
                .on_press(|s: &mut AppState| s.active_pack_filter = None)
                .build(k)
                .key("pack-all"),
        );
        for pack in &s.favorites.packs {
            let pid = pack.id.clone();
            let pid_del = pack.id.clone();
            let active = s.active_pack_filter.as_deref() == Some(pid.as_str());
            pack_row = pack_row.child(
                Button::new(format!("{} ({})", pack.name, pack.items.len()))
                    .variant(if active { ButtonVariant::Neutral } else { ButtonVariant::GhostMuted })
                    .control_size(ControlSize::Small)
                    .pressed(active)
                    .help(if pid == "saved" { "Show Saved pack" } else { "Click to filter · Delete via ×" })
                    .on_press(move |s: &mut AppState| {
                        s.active_pack_filter = Some(pid.clone());
                    })
                    .build(k)
                    .key(format!("pack-{}", pack.id)),
            );
            if active && pid_del != "saved" {
                pack_row = pack_row.child(
                    IconButton::new(&ic::TRASH_2)
                        .label("Delete pack")
                        .help("Delete selected pack")
                        .variant(IconButtonVariant::Ghost)
                        .control_size(ControlSize::Small)
                        .on_press(move |s: &mut AppState| s.delete_favorite_pack(&pid_del))
                        .build(k)
                        .key("pack-delete-btn"),
                );
            }
        }
        let new_pack_input = TextInput::new(&s.new_pack_name)
            .width(Some(130.0))
            .placeholder("New pack…")
            .on_edit(|s: &mut AppState| &mut s.new_pack_name)
            .on_submit(|s: &mut AppState, _| s.create_favorite_pack())
            .build(k)
            .key("new-pack-input");
        col()
            .w_full()
            .gap(6.0)
            .child(pack_row)
            .child(
                row()
                    .gap(6.0)
                    .center_y()
                    .child(new_pack_input)
                    .child(
                        IconButton::new(&ic::PLUS)
                            .label("Create pack")
                            .help("Create a new favorites pack")
                            .variant(IconButtonVariant::Neutral)
                            .control_size(ControlSize::Small)
                            .on_press(|s: &mut AppState| s.create_favorite_pack())
                            .build(k)
                            .key("new-pack-btn"),
                    ),
            )
    });

    let mut grid_col = col()
        .key("media-grid-scroll")
        .w_full()
        .min_w(0.0)
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .gap(10.0);

    if !s.show_saved && s.search_mode.is_stub() {
        let (st_ic, title, desc) = match s.search_mode {
            SearchMode::Video => (&ic::VIDEO, "Stock Video — Coming soon", "Free B-roll search from Pexels & Pixabay is planned for a future update."),
            SearchMode::Sfx => (&ic::VOLUME_2, "Sound Effects — Coming soon", "Quick SFX previews from Freesound & Pixabay Audio are planned next."),
            _ => (&ic::MUSIC, "Music — Coming soon", "Royalty-free background tracks for Premiere Pro are planned next."),
        };
        grid_col = grid_col.child(
            col()
                .key("media-stub-card")
                .w_full()
                .min_w(0.0)
                .padding(24.0)
                .gap(8.0)
                .center()
                .radius(k.radius.md)
                .fill(k.c.layer_01)
                .border(p.hair, k.c.border_muted)
                .child(icon_glyph(st_ic, 24.0, k.c.icon_muted))
                .child(text(title).font(p.heading()).color(k.c.text_base))
                .child(
                    text(desc)
                        .font(p.caption())
                        .color(k.c.text_muted)
                        .wrap(),
                ),
        );
    } else if !s.show_saved && s.searching {
        // Clean shimmer skeleton grid while searching.
        for r_idx in 0..3 {
            let mut r = row().w_full().min_w(0.0).gap(10.0);
            for c_idx in 0..cols {
                r = r.child(shimmer_skeleton_card(p, r_idx * cols + c_idx, s.shimmer_phase));
            }
            grid_col = grid_col.child(r);
        }
    } else if items.is_empty() {
        let msg = if s.show_saved {
            "No saved items yet. Click the star on any image or GIF to save it here."
        } else if s.last_searched_query.is_empty() {
            "Search images or GIFs above, click any item to cache it, double-click to enlarge, or drag onto Premiere Pro."
        } else {
            "No valid images found. Try adjusting filters or search terms."
        };
        let empty_ic = if s.show_saved {
            &ic::STAR
        } else {
            match s.search_mode {
                SearchMode::Gifs => &ic::FILM,
                SearchMode::Video => &ic::VIDEO,
                SearchMode::Sfx => &ic::VOLUME_2,
                SearchMode::Music => &ic::MUSIC,
                SearchMode::Images => &ic::IMAGE,
            }
        };
        grid_col = grid_col.child(
            row()
                .w_full()
                .min_w(0.0)
                .padding(16.0)
                .gap(10.0)
                .center_y()
                .radius(k.radius.md)
                .fill(k.c.layer_01)
                .border(p.hair, k.c.border_muted)
                .child(icon_glyph(empty_ic, 16.0, k.c.icon_muted))
                .child(
                    text(msg)
                        .grow(1.0)
                        .min_w(0.0)
                        .font(p.caption())
                        .color(k.c.text_muted)
                        .wrap(),
                ),
        );
    } else {
        for chunk in items.chunks(cols) {
            let mut r = row().w_full().min_w(0.0).gap(10.0);
            for item in chunk {
                r = r.child(media_card(s, p, item));
            }
            for _ in chunk.len()..cols {
                r = r.child(el().grow(1.0).min_w(0.0));
            }
            grid_col = grid_col.child(r);
        }
        if s.has_more && !s.searching {
            grid_col = grid_col.child(
                row()
                    .w_full()
                    .pt(6.0)
                    .pb(4.0)
                    .center()
                    .child(
                        Button::new(if s.loading_more { "Loading…" } else { "Load more" })
                            .variant(ButtonVariant::Neutral)
                            .control_size(ControlSize::Small)
                            .disabled(s.loading_more)
                            .help("Fetch the next page of results")
                            .on_press(|s: &mut AppState| s.load_more_results())
                            .build(k)
                            .key("media-load-more"),
                    ),
            );
        }
    }

    let selected_bar = s
        .selected_id
        .as_ref()
        .and_then(|id| s.results.iter().find(|it| &it.id == id))
        .filter(|it| !s.thumb_failed.contains(&it.id))
        .map(|it| inspector_bar(p, it));

    // Hero Lightbox overlay (double-click any image or GIF)
    if let Some(lb_id) = &s.lightbox_id {
        if let Some(item) = s.results.iter().find(|it| &it.id == lb_id) {
            overlays.push(lightbox_overlay(s, p, item));
        }
    }

    col()
        .key("media-view")
        .w_full()
        .min_w(0.0)
        .grow(1.0)
        .min_h(0.0)
        .clip_x()
        .fill(k.c.surface_base)
        .padding(12.0)
        .gap(10.0)
        .child(search_bar)
        .children(autocomplete)
        .child(filter_bar)
        .child(stub_tabs)
        .children(saved_pack_bar)
        .children((!s.show_saved && !s.search_mode.is_stub() && !s.statuses.is_empty()).then_some(status_row))
        .child(grid_col)
        .children(selected_bar)
}

fn stub_chip(
    s: &AppState,
    p: Paint,
    key: &'static str,
    ic_ref: &'static rune::Icon,
    label: &'static str,
    mode: SearchMode,
) -> El {
    let k = p.k;
    let active = !s.show_saved && s.search_mode == mode;
    Button::new(label)
        .variant(if active {
            ButtonVariant::Neutral
        } else {
            ButtonVariant::GhostMuted
        })
        .icon(ic_ref)
        .control_size(ControlSize::Small)
        .pressed(active)
        .help(format!("{label} (coming soon)"))
        .on_press(move |s: &mut AppState| {
            s.show_saved = false;
            s.set_search_mode(mode);
        })
        .build(k)
        .key(key)
}

fn shimmer_overlay(phase: f32) -> El {
    // Soft feathered multi-band sweep across the thumbnail/skeleton container.
    let x = (phase.clamp(0.0, 1.0) * 1.6 - 0.3) * 260.0;
    row()
        .pin(Some(x - 64.0), Some(0.0), None, Some(0.0))
        .w(128.0)
        .a11y_hidden()
        .child(el().w(24.0).h_full().fill(Color::srgba_u8(255, 255, 255, 5)))
        .child(el().w(22.0).h_full().fill(Color::srgba_u8(255, 255, 255, 11)))
        .child(el().w(36.0).h_full().fill(Color::srgba_u8(255, 255, 255, 16)))
        .child(el().w(22.0).h_full().fill(Color::srgba_u8(255, 255, 255, 11)))
        .child(el().w(24.0).h_full().fill(Color::srgba_u8(255, 255, 255, 5)))
}

fn shimmer_skeleton_card(p: Paint, idx: usize, phase: f32) -> El {
    let k = p.k;
    let phase_off = (phase + (idx as f32 * 0.17)) % 1.0;
    col()
        .key(format!("skel-{idx}"))
        .grow(1.0)
        .min_w(0.0)
        .clip_x()
        .padding(8.0)
        .gap(6.0)
        .radius(k.radius.md)
        .fill(k.c.layer_01)
        .border(p.hair, k.c.border_muted)
        .child(
            el().w_full()
                .h(124.0)
                .radius(k.radius.sm)
                .clip_rounded(k.radius.sm)
                .fill(k.c.layer_02)
                .child(shimmer_overlay(phase_off)),
        )
        .child(
            el().w(110.0)
                .h(12.0)
                .radius(k.radius.sm)
                .fill(k.c.layer_02),
        )
        .child(
            el().w(72.0)
                .h(10.0)
                .radius(k.radius.sm)
                .fill(k.c.layer_02),
        )
}

fn media_card(s: &AppState, p: Paint, item: &MediaItem) -> El {
    let k = p.k;
    let selected = s.selected_id.as_deref() == Some(item.id.as_str());
    let id_for_press = item.id.clone();
    let id_for_dbl = item.id.clone();
    let id_for_hover = item.id.clone();
    let is_caching = item.cache_state == CacheState::Downloading;
    let has_thumb = s.thumbs.contains_key(&item.id);
    let show_shimmer = !has_thumb || is_caching;

    let mut thumb_box = el()
        .key(format!("thumb-{}", item.id))
        .w_full()
        .min_w(0.0)
        .h(124.0)
        .radius(k.radius.sm)
        .clip_rounded(k.radius.sm)
        .fill(k.c.layer_02)
        .center();

    if let Some(img) = s.thumbs.get(&item.id) {
        if let Some(ctrl) = s.thumb_anims.get(&item.id) {
            thumb_box = thumb_box.pixels_fit(&img.controlled(ctrl), SurfaceFit::Fit);
        } else {
            thumb_box = thumb_box.pixels_fit(img.pixels(), SurfaceFit::Fit);
        }
    }

    if show_shimmer {
        thumb_box = thumb_box.child(shimmer_overlay(s.shimmer_phase));
    }

    let dims = if item.width > 0 && item.height > 0 {
        format!("{}×{}", item.width, item.height)
    } else {
        item.extension.to_uppercase()
    };

    let is_fav = s.favorites.contains(&item.id);
    let fav_item = item.clone();
    let meta_row = row()
        .w_full()
        .min_w(0.0)
        .clip_x()
        .gap(4.0)
        .justify_between()
        .center_y()
        .child(
            el().grow(1.0)
                .min_w(0.0)
                .clip_x()
                .child(
                    text(format!("{} · {dims}", item.source_label))
                        .font(p.caption())
                        .color(k.c.text_muted),
                ),
        )
        .child(
            IconButton::new(&ic::STAR)
                .label(if is_fav { "Unstar" } else { "Save" })
                .help(if is_fav { "Remove from favorites" } else { "Save to favorites pack" })
                .variant(IconButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .pressed(is_fav)
                .on_press(move |s: &mut AppState| s.toggle_favorite(&fav_item))
                .build(k)
                .key(format!("fav-{}", item.id)),
        );

    let mut card = col()
        .key(format!("card-{}", item.id))
        .role("button")
        .label(item.title.clone())
        .help(if item.cached_path.is_some() {
            "Drag onto Premiere Pro Timeline · Double-click to enlarge"
        } else {
            "Click to cache · Double-click to enlarge"
        })
        .focusable(true)
        .grow(1.0)
        .min_w(0.0)
        .clip_x()
        .padding(8.0)
        .gap(6.0)
        .radius(k.radius.md)
        .fill(k.c.layer_01)
        .border(
            if selected { 1.5 } else { p.hair },
            if selected {
                k.c.border_focus
            } else {
                k.c.border_muted
            },
        )
        .hover(k.c.hover)
        .press(k.c.pressed)
        .cursor(if item.cached_path.is_some() {
            Cursor::Grab
        } else {
            Cursor::Pointer
        })
        .on_hover_change(move |s: &mut AppState, hovered, _| {
            s.set_card_hovered(&id_for_hover, hovered);
        })
        .on_press(move |s: &mut AppState| {
            s.selected_id = Some(id_for_press.clone());
            s.ensure_item_cached(&id_for_press);
        })
        .on_double_press(move |s: &mut AppState, tx: &mut Tx| {
            s.open_lightbox(&id_for_dbl, tx);
        })
        .child(thumb_box)
        .child(
            el().w_full()
                .min_w(0.0)
                .clip_x()
                .child(text(item.title.clone()).font(p.label()).color(k.c.text_base)),
        )
        .child(meta_row);

    if let Some(path_str) = &item.cached_path {
        let path_owned = PathBuf::from(path_str);
        card = card
            .drag_out(move |_: &AppState| {
                if path_owned.exists() {
                    Some(DragItem::new().file(&path_owned))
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
            });
    }

    card
}

fn inspector_bar(p: Paint, item: &MediaItem) -> El {
    let k = p.k;
    let page_url = item.source_page_url.clone();
    let mut actions = row().gap(6.0).center_y();
    if let Some(path) = &item.cached_path {
        let path_owned = path.clone();
        actions = actions.child(
            Button::new("Reveal")
                .variant(ButtonVariant::Ghost)
                .icon(&ic::FOLDER)
                .control_size(ControlSize::Small)
                .help("Show cached file in Explorer")
                .on_press(move |s: &mut AppState| s.reveal_item_file(&path_owned))
                .build(k)
                .key("insp-reveal"),
        );
    }
    actions = actions.child(
        Button::new("Source")
            .variant(ButtonVariant::Neutral)
            .icon(&ic::EXTERNAL_LINK)
            .control_size(ControlSize::Small)
            .help("Open source page in Browser")
            .on_press(move |s: &mut AppState, tx: &mut Tx| s.open_url_in_browser(&page_url, tx))
            .build(k)
            .key("insp-browser"),
    );

    let label_text = match &item.license_hint {
        Some(lic) => format!("{} ({lic})", item.title),
        None => item.title.clone(),
    };

    row()
        .key("inspector-bar")
        .w_full()
        .min_w(0.0)
        .h(38.0)
        .px(10.0)
        .gap(8.0)
        .center_y()
        .justify_between()
        .radius(k.radius.md)
        .fill(k.c.layer_01)
        .border(p.hair, k.c.border_muted)
        .child(
            el().grow(1.0)
                .min_w(0.0)
                .clip_x()
                .child(text(label_text).font(p.label()).color(k.c.text_base)),
        )
        .child(actions)
}

fn lightbox_overlay(s: &AppState, p: Paint, item: &MediaItem) -> El {
    let k = p.k;
    let page_url = item.source_page_url.clone();

    let mut img_box = el()
        .key("lightbox-img")
        .w_full()
        .grow(1.0)
        .min_h(160.0)
        .radius(k.radius.md)
        .clip_rounded(k.radius.md)
        .fill(k.c.bg_deep)
        .center();

    if let Some(img) = s.lightbox_image.as_ref().or_else(|| s.thumbs.get(&item.id)) {
        img_box = img_box.pixels_fit(img.pixels(), SurfaceFit::Fit);
    } else if s.lightbox_loading {
        img_box = img_box.child(shimmer_overlay(s.shimmer_phase));
    }

    let mut footer_actions = row().gap(6.0).center_y();
    if let Some(path) = &item.cached_path {
        let path_owned = path.clone();
        footer_actions = footer_actions.child(
            Button::new("Reveal")
                .variant(ButtonVariant::Ghost)
                .icon(&ic::FOLDER)
                .control_size(ControlSize::Small)
                .help("Show cached file in Explorer")
                .on_press(move |s: &mut AppState| s.reveal_item_file(&path_owned))
                .build(k)
                .key("lb-reveal"),
        );
    }
    footer_actions = footer_actions.child(
        Button::new("Source")
            .variant(ButtonVariant::Neutral)
            .icon(&ic::EXTERNAL_LINK)
            .control_size(ControlSize::Small)
            .help("Open source page in Browser")
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                s.close_lightbox(tx);
                s.open_url_in_browser(&page_url, tx);
            })
            .build(k)
            .key("lb-source"),
    );

    let dims = if item.width > 0 && item.height > 0 {
        format!("{} · {}×{}", item.source_label, item.width, item.height)
    } else {
        format!("{} · {}", item.source_label, item.extension.to_uppercase())
    };

    let dialog = col()
        .key("lightbox-card")
        .w_full()
        .h_full()
        .padding(12.0)
        .gap(10.0)
        .radius(k.radius.lg)
        .fill(k.c.layer_01)
        .border(p.hair, k.c.border_base)
        .transition(Transition::scale(0.9).combined(Transition::opacity()))
        .child(
            row()
                .w_full()
                .min_w(0.0)
                .gap(8.0)
                .center_y()
                .justify_between()
                .child(
                    el().grow(1.0)
                        .min_w(0.0)
                        .clip_x()
                        .child(text(item.title.clone()).font(p.heading()).color(k.c.text_base)),
                )
                .child(
                    IconButton::new(&ic::X)
                        .label("Close")
                        .help("Close preview (Esc)")
                        .variant(IconButtonVariant::Ghost)
                        .control_size(ControlSize::Regular)
                        .on_press(|s: &mut AppState, tx: &mut Tx| s.close_lightbox(tx))
                        .build(k)
                        .key("lb-close"),
                ),
        )
        .child(img_box)
        .child(
            row()
                .w_full()
                .min_w(0.0)
                .gap(8.0)
                .center_y()
                .justify_between()
                .child(text(dims).font(p.caption()).color(k.c.text_muted))
                .child(footer_actions),
        );

    el().key("lightbox-backdrop")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(Color::srgba_u8(0, 0, 0, 195))
        .padding(20.0)
        .center()
        .transition(Transition::opacity())
        .on_key(|s: &mut AppState, ev, tx: &mut Tx| {
            if ev.key == Key::Escape {
                s.close_lightbox(tx);
                return true;
            }
            false
        })
        .child(dialog)
}
