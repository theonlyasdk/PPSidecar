use crate::config::{MediaViewMode, SearchMode};
use crate::providers::{CacheState, MediaItem, ProviderState};
use crate::state::{AppState, AspectFilter, Route, SettingsTab, SortMode};
use crate::ui::components::{Paint, icon_glyph};
use crate::ui::icons as ic;
use rune::{
    Color, Cursor, DragItem, El, Key, ScrollSpec, SurfaceFit, Transition, Tx, col, el, row, text,
};
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Placement,
    SegmentedControl, Select, SelectAppearance, TextInput, popover,
};
use std::path::PathBuf;

pub fn view(s: &AppState, p: Paint, avail_w: f32, overlays: &mut Vec<El>) -> El {
    let k = p.k;

    let seg_active = if s.show_saved {
        None
    } else {
        match s.search_mode {
            SearchMode::Images => Some(0),
            SearchMode::Gifs => Some(1),
            SearchMode::Video | SearchMode::Sfx | SearchMode::Music => None,
        }
    };
    let saved_tab_active = s.show_saved;
    let saved_icon_btn = row()
        .key("media-saved-btn")
        .role("button")
        .label("Saved")
        .help("Saved favorites and custom packs")
        .focusable(true)
        .cursor(Cursor::Pointer)
        .w(28.0)
        .h(28.0)
        .center()
        .radius(k.radius.sm)
        .hover(k.c.hover)
        .press(k.c.pressed)
        .on_press(|s: &mut AppState| {
            s.show_saved = !s.show_saved;
        })
        .child(icon_glyph(
            if saved_tab_active { &ic::STAR_FILLED } else { &ic::STAR },
            15.0,
            if saved_tab_active {
                Color::srgba_u8(250, 204, 21, 255)
            } else {
                k.c.icon_muted
            },
        ));

    let mode_seg = SegmentedControl::new(&["Images", "GIFs"], seg_active)
        .key("media-mode-seg")
        .label("Media type")
        .icon(0, &ic::IMAGE)
        .icon(1, &ic::FILM)
        .help(0, "Search images")
        .help(1, "Search GIFs")
        .fit()
        .flat()
        .on_pick(|s: &mut AppState, i, _| {
            s.show_saved = false;
            let next = if i == 1 {
                SearchMode::Gifs
            } else {
                SearchMode::Images
            };
            s.set_search_mode(next);
        })
        .build(k);

    let mode_group = row()
        .key("media-mode-group")
        .gap(4.0)
        .center_y()
        .child(mode_seg)
        .child(saved_icon_btn);

    let search_btn = IconButton::new(if s.searching { &ic::X } else { &ic::ARROW_RIGHT })
        .label("Search")
        .help(if s.searching {
            "Restart search"
        } else {
            "Search media"
        })
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .on_press(|s: &mut AppState| s.start_search())
        .build(k)
        .key("media-search-btn");

    let search_input = TextInput::new(&s.media_query)
        .width(None)
        .height(36.0)
        .leading_icon(&ic::SEARCH)
        .leading_icon_size(14.0)
        .trailing(
            el().h(24.0)
                .w(24.0)
                .opacity(s.search_morph_t())
                .center()
                .child(search_btn),
        )
        .placeholder(match (s.show_saved, s.search_mode) {
            (true, _) => "Search saved…",
            (_, SearchMode::Gifs) => "Search GIFs…",
            (_, SearchMode::Video) => "Stock video (coming soon)…",
            (_, SearchMode::Sfx) => "Sound effects (coming soon)…",
            (_, SearchMode::Music) => "Music tracks (coming soon)…",
            (_, SearchMode::Images) => "Search images or paste a public URL…",
        })
        .on_edit(|s: &mut AppState| &mut s.media_query)
        .on_focus_change(|s: &mut AppState, focused, _| {
            if focused {
                s.media_search_focused = true;
            } else if !s.ac_list_hovered {
                s.media_search_focused = false;
                s.hovered_ac_item = None;
            }
        })
        .on_submit(|s: &mut AppState, _| s.start_search())
        .build(k)
        .key("media-search-input");

    let morph_spacer = (s.search_morph_cur_w > 0.5 && s.search_morph_t() < 0.999)
        .then(|| el().w(s.search_morph_cur_w).h(36.0).a11y_hidden());
    let search_bar = row()
        .key("media-search-anchor")
        .w_full()
        .min_w(0.0)
        .gap(0.0)
        .center_y()
        .child(el().grow(1.0).min_w(0.0).child(search_input))
        .children(morph_spacer);

    let suggestions = if s.media_search_focused {
        s.recent_suggestions(&s.media_query.text)
    } else {
        Vec::new()
    };

    if !suggestions.is_empty() {
        let measured_w = rune::memo::layout_with("media-search-anchor", |r| {
            if r[2].is_finite() && r[2] > 0.0 { r[2].to_bits() } else { 0 }
        })
        .filter(|&b| b != 0)
        .map(f32::from_bits)
        .unwrap_or_else(|| (avail_w - 68.0).max(160.0));

        let mut list = col()
            .key("media-autocomplete")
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
            let is_row_hovered = s.hovered_ac_item.as_deref() == Some(q.as_str());
            let mut item_row = row()
                .key(format!("media-ac-{idx}"))
                .role("option")
                .label(q.clone())
                .focusable(true)
                .cursor(Cursor::Pointer)
                .w_full()
                .h(30.0)
                .pl(10.0)
                .pr(4.0)
                .gap(8.0)
                .center_y()
                .radius(k.radius.sm)
                .fill(if is_row_hovered { k.c.hover } else { Color::TRANSPARENT })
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
                .on_press(move |s: &mut AppState| {
                    s.media_query = rune::TextEdit::new(q_owned.clone());
                    s.media_search_focused = false;
                    s.ac_list_hovered = false;
                    s.hovered_ac_item = None;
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
                        .key(format!("media-ac-del-{idx}")),
                );
            }
            list = list.child(item_row);
        }
        let surface = popover::raised(k, list, k.radius.md);
        overlays.push(popover::anchored(
            k,
            surface,
            "media-search-anchor",
            Placement::BottomStart,
            4.0,
        ));
    }

    let sort_options = [
        SortMode::Smart.label(),
        SortMode::Resolution.label(),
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

    let alpha_btn = IconButton::new(&ic::LAYERS)
        .label("Transparent PNGs")
        .variant(if s.alpha_only {
            IconButtonVariant::Neutral
        } else {
            IconButtonVariant::Ghost
        })
        .control_size(ControlSize::Small)
        .pressed(s.alpha_only)
        .help("Smart transparent PNG search")
        .on_press(|s: &mut AppState| {
            s.alpha_only = !s.alpha_only;
            if !s.show_saved
                && s.search_mode == SearchMode::Images
                && !s.last_searched_query.trim().is_empty()
            {
                s.start_search();
            }
        })
        .build(k)
        .key("filter-alpha");

    let filter_bar = row()
        .w_full()
        .min_w(0.0)
        .clip_x()
        .gap(6.0)
        .center_y()
        .justify_between()
        .child(mode_group)
        .child(
            row()
                .min_w(0.0)
                .gap(2.0)
                .center_y()
                .child(sort_select)
                .child(aspect_select)
                .child(alpha_btn),
        );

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
    let is_bento = s.config.media_view_mode == MediaViewMode::Bento;
    let cols: usize = if is_bento {
        if avail_w >= 860.0 {
            4
        } else if avail_w >= 540.0 {
            3
        } else {
            2
        }
    } else if avail_w >= 720.0 {
        3
    } else {
        2
    };

    let saved_pack_bar = s.show_saved.then(|| {
        let mut pack_labels: Vec<String> = vec![format!("All ({})", s.favorites.total_count())];
        for pack in &s.favorites.packs {
            pack_labels.push(format!("{} ({})", pack.name, pack.items.len()));
        }
        let pack_label_refs: Vec<&str> = pack_labels.iter().map(|l| l.as_str()).collect();
        let current_pack_label = s
            .active_pack_filter
            .as_deref()
            .and_then(|pid| {
                s.favorites
                    .packs
                    .iter()
                    .find(|pk| pk.id == pid)
                    .map(|pk| format!("{} ({})", pk.name, pk.items.len()))
            })
            .unwrap_or_else(|| pack_labels[0].clone());

        let pack_select = Select::new("pack-select", &pack_label_refs)
            .label("Collection")
            .appearance(SelectAppearance::Inline)
            .current(Some(current_pack_label.as_str()))
            .open(s.is_overlay_open("pack-select"))
            .on_toggle(|s: &mut AppState| s.toggle_overlay("pack-select"))
            .on_close(|s: &mut AppState| s.open_overlay = None)
            .on_choose(|s: &mut AppState, v, _| {
                if v.starts_with("All (") {
                    s.active_pack_filter = None;
                } else if let Some(found) = s
                    .favorites
                    .packs
                    .iter()
                    .find(|pk| format!("{} ({})", pk.name, pk.items.len()) == v)
                {
                    s.active_pack_filter = Some(found.id.clone());
                }
                s.open_overlay = None;
            })
            .build(k, overlays);

        let del_btn = s
            .active_pack_filter
            .clone()
            .filter(|pid| pid != "saved")
            .map(|pid_del| {
                IconButton::new(&ic::TRASH_2)
                    .label("Delete pack")
                    .help("Delete selected pack")
                    .variant(IconButtonVariant::Ghost)
                    .control_size(ControlSize::Small)
                    .on_press(move |s: &mut AppState| s.delete_favorite_pack(&pid_del))
                    .build(k)
                    .key("pack-delete-btn")
            });

        let mut bar = row()
            .key("saved-pack-bar")
            .w_full()
            .min_w(0.0)
            .gap(6.0)
            .center_y()
            .justify_between()
            .child(
                row()
                    .gap(4.0)
                    .center_y()
                    .child(icon_glyph(&ic::FOLDER, 13.0, k.c.icon_muted))
                    .child(pack_select)
                    .children(del_btn),
            );

        if s.show_new_pack_input {
            let new_pack_input = TextInput::new(&s.new_pack_name)
                .width(Some(140.0))
                .placeholder("Pack name…")
                .on_edit(|s: &mut AppState| &mut s.new_pack_name)
                .on_submit(|s: &mut AppState, _| {
                    s.create_favorite_pack();
                    s.show_new_pack_input = false;
                })
                .build(k)
                .key("new-pack-input");
            bar = bar.child(
                row()
                    .gap(4.0)
                    .center_y()
                    .child(new_pack_input)
                    .child(
                        IconButton::new(&ic::CHECK_CIRCLE_2)
                            .label("Create")
                            .help("Create pack")
                            .variant(IconButtonVariant::Ghost)
                            .control_size(ControlSize::Small)
                            .on_press(|s: &mut AppState| {
                                s.create_favorite_pack();
                                s.show_new_pack_input = false;
                            })
                            .build(k)
                            .key("new-pack-btn"),
                    )
                    .child(
                        IconButton::new(&ic::X)
                            .label("Cancel")
                            .help("Cancel")
                            .variant(IconButtonVariant::Ghost)
                            .control_size(ControlSize::Small)
                            .on_press(|s: &mut AppState| s.show_new_pack_input = false)
                            .build(k)
                            .key("new-pack-cancel"),
                    ),
            );
        } else {
            bar = bar.child(
                IconButton::new(&ic::PLUS)
                    .label("New pack")
                    .help("Create a new favorites pack")
                    .variant(IconButtonVariant::Ghost)
                    .control_size(ControlSize::Small)
                    .on_press(|s: &mut AppState| s.show_new_pack_input = true)
                    .build(k)
                    .key("new-pack-toggle"),
            );
        }

        bar
    });

    let mut grid_col = col()
        .key("media-grid-scroll")
        .w_full()
        .min_w(0.0)
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .scroll_edge_fade(18.0)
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
        // Clean shimmer skeleton grid matching the active view mode.
        if is_bento {
            let gap = 8.0;
            let content_w = (avail_w - 24.0).max(160.0);
            let col_w = ((content_w - gap * (cols.saturating_sub(1)) as f32) / cols as f32).max(60.0);
            let ratios: &[f32] = &[1.0, 0.72, 1.45, 0.85, 1.33, 0.66, 1.2, 0.9, 1.5];
            let mut heights = vec![0.0f32; cols];
            let mut buckets: Vec<Vec<El>> = (0..cols).map(|_| Vec::new()).collect();
            for (idx, &ar) in ratios.iter().enumerate() {
                let target = heights
                    .iter()
                    .enumerate()
                    .min_by(|a, b| a.1.total_cmp(b.1))
                    .map(|(i, _)| i)
                    .unwrap_or(0);
                let h = (col_w / ar).round().max(64.0);
                buckets[target].push(bento_skeleton_tile(p, idx, h, s.shimmer_phase));
                heights[target] += h + gap;
            }
            let mut masonry = row().w_full().min_w(0.0).gap(gap).items_start();
            for bucket in buckets {
                let mut c = col().grow(1.0).min_w(0.0).gap(gap);
                for tile in bucket {
                    c = c.child(tile);
                }
                masonry = masonry.child(c);
            }
            grid_col = grid_col.child(masonry);
        } else {
            for r_idx in 0..3 {
                let mut r = row().w_full().min_w(0.0).gap(10.0);
                for c_idx in 0..cols {
                    r = r.child(shimmer_skeleton_card(p, r_idx * cols + c_idx, s.shimmer_phase));
                }
                grid_col = grid_col.child(r);
            }
        }
    } else if items.is_empty() {
        let all_failed = !s.show_saved
            && !s.statuses.is_empty()
            && s.statuses
                .iter()
                .all(|st| matches!(st.state, ProviderState::Throttled | ProviderState::Error));
        let msg = if let Some(notice) = &s.search_empty_notice {
            notice.as_str()
        } else if s.show_saved {
            "Search Saved"
        } else if all_failed {
            "No images available right now"
        } else if !s.last_searched_query.is_empty() {
            "No results found"
        } else {
            match s.search_mode {
                SearchMode::Gifs => "Search GIFs",
                SearchMode::Video => "Search Video",
                SearchMode::Sfx => "Search SFX",
                SearchMode::Music => "Search Music",
                SearchMode::Images => "Search images",
            }
        };
        let empty_ic = if s.show_saved {
            &ic::STAR_FILLED
        } else if all_failed || s.search_empty_notice.is_some() {
            &ic::ALERT_TRIANGLE
        } else {
            match s.search_mode {
                SearchMode::Gifs => &ic::FILM,
                SearchMode::Video => &ic::VIDEO,
                SearchMode::Sfx => &ic::VOLUME_2,
                SearchMode::Music => &ic::MUSIC,
                SearchMode::Images => &ic::IMAGE,
            }
        };
        let mut empty_col = col()
            .key("media-empty-state")
            .w_full()
            .grow(1.0)
            .min_h(160.0)
            .gap(12.0)
            .px(16.0)
            .center()
            .child(icon_glyph(empty_ic, 38.0, k.c.icon_muted))
            .child(
                text(msg)
                    .font(p.ui())
                    .color(k.c.text_muted)
                    .wrap(),
            );
        if all_failed {
            empty_col = empty_col.child(
                Button::new("Manage sources")
                    .variant(ButtonVariant::Neutral)
                    .icon(&ic::SLIDERS_HORIZONTAL)
                    .control_size(ControlSize::Small)
                    .help("Open Settings → Sources to check status")
                    .on_press(|s: &mut AppState, tx: &mut Tx| {
                        s.navigate(Route::Settings(SettingsTab::Sources), tx);
                    })
                    .build(k)
                    .key("media-manage-sources"),
            );
        }
        grid_col = grid_col.child(empty_col);
    } else {
        if is_bento {
            let gap = 8.0;
            let content_w = (avail_w - 24.0).max(160.0);
            let col_w = ((content_w - gap * (cols.saturating_sub(1)) as f32) / cols as f32).max(60.0);
            let mut heights = vec![0.0f32; cols];
            let mut buckets: Vec<Vec<El>> = (0..cols).map(|_| Vec::new()).collect();
            for item in &items {
                let target = heights
                    .iter()
                    .enumerate()
                    .min_by(|a, b| a.1.total_cmp(b.1))
                    .map(|(i, _)| i)
                    .unwrap_or(0);
                let ar = if item.width > 0 && item.height > 0 {
                    (item.width as f32 / item.height as f32).clamp(0.4, 3.0)
                } else {
                    1.0
                };
                let tile_h = (col_w / ar).round().max(56.0);
                buckets[target].push(bento_tile(s, p, item, tile_h));
                heights[target] += tile_h + gap;
            }
            let mut masonry = row()
                .key("media-bento-grid")
                .w_full()
                .min_w(0.0)
                .gap(gap)
                .items_start();
            for bucket in buckets {
                let mut c = col().grow(1.0).min_w(0.0).gap(gap);
                for tile in bucket {
                    c = c.child(tile);
                }
                masonry = masonry.child(c);
            }
            grid_col = grid_col.child(masonry);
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
        .child(filter_bar)
        .children(saved_pack_bar)
        .child(grid_col)
        .children(selected_bar)
}

fn bento_skeleton_tile(p: Paint, idx: usize, height: f32, phase: f32) -> El {
    let k = p.k;
    let phase_off = (phase + (idx as f32 * 0.17)) % 1.0;
    el().key(format!("bskel-{idx}"))
        .w_full()
        .min_w(0.0)
        .h(height)
        .radius(k.radius.md)
        .clip_rounded(k.radius.md)
        .fill(k.c.layer_02)
        .child(shimmer_overlay(phase_off))
}

/// Pure aspect-ratio-preserving Bento / Masonry tile: no title, no provider, no resolution,
/// no outer card. Hovering reveals a top-right favourite button with a soft corner scrim shadow.
fn bento_tile(s: &AppState, p: Paint, item: &MediaItem, height: f32) -> El {
    let k = p.k;
    let selected = s.selected_id.as_deref() == Some(item.id.as_str());
    let hovered = s.hovered_card_id.as_deref() == Some(item.id.as_str());
    let is_fav = s.favorites.contains(&item.id);
    let show_fav = hovered || is_fav;
    let is_caching = item.cache_state == CacheState::Downloading;
    let has_thumb = s.thumbs.contains_key(&item.id);
    let show_shimmer = !has_thumb || is_caching;

    let id_for_press = item.id.clone();
    let id_for_dbl = item.id.clone();
    let id_for_hover = item.id.clone();
    let fav_item = item.clone();

    let mut tile = el()
        .key(format!("bento-{}", item.id))
        .role("button")
        .label(item.title.clone())
        .help(if item.cached_path.is_some() {
            "Drag onto Premiere Pro Timeline · Double-click to enlarge"
        } else {
            "Click to cache · Double-click to enlarge"
        })
        .focusable(true)
        .w_full()
        .min_w(0.0)
        .h(height)
        .radius(k.radius.md)
        .clip_rounded(k.radius.md)
        .fill(k.c.layer_02)
        .border(
            if selected { 1.5 } else { 0.0 },
            if selected { k.c.border_focus } else { Color::TRANSPARENT },
        )
        .cursor(if item.cached_path.is_some() {
            Cursor::Grab
        } else {
            Cursor::Pointer
        })
        .on_hover_change(move |s: &mut AppState, is_h, _| {
            s.set_card_hovered(&id_for_hover, is_h);
        })
        .on_press(move |s: &mut AppState| {
            s.selected_id = Some(id_for_press.clone());
            s.ensure_item_cached(&id_for_press);
        })
        .on_double_press(move |s: &mut AppState, tx: &mut Tx| {
            s.open_lightbox(&id_for_dbl, tx);
        });

    if let Some(img) = s.thumbs.get(&item.id) {
        let fade_alpha = s
            .thumb_loaded_at
            .get(&item.id)
            .map(|at| {
                let t = (at.elapsed().as_secs_f32() / 0.22).clamp(0.0, 1.0);
                1.0 - (1.0 - t).powi(3)
            })
            .unwrap_or(1.0);
        let mut img_layer = el()
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .opacity(fade_alpha)
            .a11y_hidden();
        if let Some(ctrl) = s.thumb_anims.get(&item.id) {
            img_layer = img_layer.pixels_fit(&img.controlled(ctrl), SurfaceFit::Fit);
        } else {
            img_layer = img_layer.pixels_fit(img.pixels(), SurfaceFit::Fit);
        }
        tile = tile.child(img_layer);
    }

    if show_shimmer {
        tile = tile.child(shimmer_overlay(s.shimmer_phase));
    }

    if let Some(flash_at) = s.cached_flash.get(&item.id) {
        if let Some(overlay) = cached_flash_overlay(*flash_at) {
            tile = tile.child(overlay);
        }
    }

    if show_fav {
        // Silky-smooth light radial corner vignette behind the top-right star button (no banding).
        let corner_scrim = el()
            .pin(None, Some(0.0), Some(0.0), None)
            .w(92.0)
            .h(76.0)
            .pixels_fit(corner_scrim_texture(), SurfaceFit::Fill)
            .a11y_hidden();

        let fav_btn = el()
            .key(format!("bfav-{}", item.id))
            .pin(None, Some(6.0), Some(6.0), None)
            .role("button")
            .label(if is_fav { "Unstar" } else { "Save" })
            .help(if is_fav {
                "Remove from favorites"
            } else {
                "Save to favorites pack"
            })
            .focusable(true)
            .cursor(Cursor::Pointer)
            .w(26.0)
            .h(26.0)
            .center()
            .radius(13.0)
            .fill(if is_fav {
                Color::srgba_u8(20, 20, 24, 210)
            } else {
                Color::srgba_u8(0, 0, 0, 95)
            })
            .hover(Color::srgba_u8(24, 24, 28, 225))
            .on_press(move |s: &mut AppState| s.toggle_favorite(&fav_item))
            .child(icon_glyph(
                if is_fav { &ic::STAR_FILLED } else { &ic::STAR },
                14.0,
                if is_fav {
                    Color::srgba_u8(250, 204, 21, 255)
                } else {
                    Color::srgba_u8(255, 255, 255, 235)
                },
            ));

        tile = tile.child(corner_scrim).child(fav_btn);
    }

    if let Some(path_str) = &item.cached_path {
        let path_owned = PathBuf::from(path_str);
        tile = tile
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

    tile
}

fn corner_scrim_texture() -> &'static rune::Pixels {
    use std::sync::OnceLock;
    static TEX: OnceLock<rune::Pixels> = OnceLock::new();
    TEX.get_or_init(|| {
        let w = 96u32;
        let h = 80u32;
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        // Light, smooth radial fade anchored at the top-right corner.
        for y in 0..h {
            let dy = y as f32 / h as f32;
            for x in 0..w {
                let dx = (w as f32 - 1.0 - x as f32) / w as f32;
                let dist = (dx * dx + dy * dy).sqrt().clamp(0.0, 1.0);
                let falloff = (1.0 - dist).powf(2.1);
                let a = (falloff * 78.0).round().clamp(0.0, 255.0) as u8;
                let idx = ((y * w + x) * 4) as usize;
                // Premultiplied black
                rgba[idx] = 0;
                rgba[idx + 1] = 0;
                rgba[idx + 2] = 0;
                rgba[idx + 3] = a;
            }
        }
        rune::Pixels::from_rgba(w, h, rgba)
    })
}

fn shimmer_texture() -> &'static rune::Pixels {
    use std::sync::OnceLock;
    static TEX: OnceLock<rune::Pixels> = OnceLock::new();
    TEX.get_or_init(|| {
        let w = 256u32;
        let h = 256u32;
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        // Smooth diagonal Gaussian sheen (~26° tilt), completely banding-free.
        for y in 0..h {
            let yn = y as f32 / h as f32;
            for x in 0..w {
                let xn = x as f32 / w as f32;
                let d = (xn + (yn - 0.5) * 0.45) - 0.5;
                let sigma = 0.14f32;
                let g = (-0.5 * (d / sigma).powi(2)).exp();
                let a = (g * 32.0).round().clamp(0.0, 255.0) as u8;
                let idx = ((y * w + x) * 4) as usize;
                // Premultiplied white sheen
                rgba[idx] = a;
                rgba[idx + 1] = a;
                rgba[idx + 2] = a;
                rgba[idx + 3] = a;
            }
        }
        rune::Pixels::from_rgba(w, h, rgba)
    })
}

fn shimmer_overlay(phase: f32) -> El {
    // Slide smooth diagonal shimmer texture across the tile bounds.
    let x = (phase.clamp(0.0, 1.0) * 2.2 - 0.6) * 280.0;
    el().pin(Some(x - 160.0), Some(-40.0), None, Some(-40.0))
        .w(320.0)
        .pixels_fit(shimmer_texture(), SurfaceFit::Fill)
        .a11y_hidden()
}

/// Non-interactive 2-second dimmer overlay + big filled green checkmark after caching completes.
/// Marked `a11y_hidden()` with no pointer handlers so dragging the image out works unhindered.
fn cached_flash_overlay(shown_at: std::time::Instant) -> Option<El> {
    let elapsed = shown_at.elapsed().as_secs_f32();
    if elapsed >= 2.0 {
        return None;
    }
    // Solid for 1.35s, then smooth cubic ease-out fade over the final 0.65s.
    let alpha = if elapsed <= 1.35 {
        1.0
    } else {
        let t = ((elapsed - 1.35) / 0.65).clamp(0.0, 1.0);
        let ease = 1.0 - t;
        ease * ease * ease
    };
    let dim_a = (135.0 * alpha).round().clamp(0.0, 255.0) as u8;
    let check_bg = Color::srgba_u8(34, 197, 94, (255.0 * alpha).round() as u8);
    let check_fg = Color::srgba_u8(255, 255, 255, (255.0 * alpha).round() as u8);
    Some(
        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .fill(Color::srgba_u8(0, 0, 0, dim_a))
            .center()
            .a11y_hidden()
            .child(
                el().w(44.0)
                    .h(44.0)
                    .radius(22.0)
                    .fill(check_bg)
                    .center()
                    .a11y_hidden()
                    .child(icon_glyph(&ic::CHECK, 24.0, check_fg)),
            ),
    )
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
        let fade_alpha = s
            .thumb_loaded_at
            .get(&item.id)
            .map(|at| {
                let t = (at.elapsed().as_secs_f32() / 0.22).clamp(0.0, 1.0);
                1.0 - (1.0 - t).powi(3)
            })
            .unwrap_or(1.0);
        let mut img_layer = el()
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .opacity(fade_alpha)
            .a11y_hidden();
        if let Some(ctrl) = s.thumb_anims.get(&item.id) {
            img_layer = img_layer.pixels_fit(&img.controlled(ctrl), SurfaceFit::Fit);
        } else {
            img_layer = img_layer.pixels_fit(img.pixels(), SurfaceFit::Fit);
        }
        thumb_box = thumb_box.child(img_layer);
    }

    if show_shimmer {
        thumb_box = thumb_box.child(shimmer_overlay(s.shimmer_phase));
    }

    if let Some(flash_at) = s.cached_flash.get(&item.id) {
        if let Some(overlay) = cached_flash_overlay(*flash_at) {
            thumb_box = thumb_box.child(overlay);
        }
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
                    text(if item.width > 0 && item.height > 0 {
                        format!("{} · {dims}", item.extension.to_uppercase())
                    } else {
                        dims
                    })
                    .font(p.caption())
                    .color(k.c.text_muted),
                ),
        )
        .child(
            row()
                .key(format!("fav-{}", item.id))
                .role("button")
                .label(if is_fav { "Unstar" } else { "Save" })
                .help(if is_fav { "Remove from favorites" } else { "Save to favorites pack" })
                .focusable(true)
                .cursor(Cursor::Pointer)
                .w(24.0)
                .h(24.0)
                .center()
                .radius(k.radius.sm)
                .hover(k.c.hover)
                .press(k.c.pressed)
                .on_press(move |s: &mut AppState| s.toggle_favorite(&fav_item))
                .child(icon_glyph(
                    if is_fav { &ic::STAR_FILLED } else { &ic::STAR },
                    14.0,
                    if is_fav {
                        Color::srgba_u8(250, 204, 21, 255)
                    } else {
                        k.c.icon_muted
                    },
                )),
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
    let zoom = s.lightbox_zoom.clamp(0.5, 4.0);
    let (pan_x, pan_y) = s.lightbox_pan;

    let mut img_inner = el()
        .key("lightbox-img")
        .w_full()
        .h_full()
        .center();

    if let Some(img) = s.lightbox_image.as_ref().or_else(|| s.thumbs.get(&item.id)) {
        let img_w = if item.width > 0 { item.width as f32 } else { 800.0 };
        let img_h = if item.height > 0 { item.height as f32 } else { 600.0 };
        let ar = (img_w / img_h).clamp(0.2, 5.0);
        if (zoom - 1.0).abs() < 0.01 && pan_x.abs() < 0.5 && pan_y.abs() < 0.5 {
            img_inner = img_inner.pixels_fit(img.pixels(), SurfaceFit::Fit);
        } else {
            let scaled_h = (420.0 * zoom).max(120.0);
            let scaled_w = (scaled_h * ar).max(120.0);
            img_inner = img_inner.child(
                el().w(scaled_w)
                    .h(scaled_h)
                    .mt(pan_y)
                    .ml(pan_x)
                    .pixels_fit(img.pixels(), SurfaceFit::Fit),
            );
        }
    } else if s.lightbox_loading {
        img_inner = img_inner.child(shimmer_overlay(s.shimmer_phase));
    }

    // No drag_out from lightbox: click-and-drag pans the zoomed image instead.
    let img_box = el()
        .key("lightbox-stage")
        .w_full()
        .grow(1.0)
        .min_h(160.0)
        .radius(k.radius.md)
        .clip_rounded(k.radius.md)
        .fill(k.c.bg_deep)
        .cursor(if zoom > 1.01 { Cursor::Grab } else { Cursor::Default })
        .on_drag(|s: &mut AppState, drag, _| {
            if s.lightbox_zoom <= 1.01 {
                return;
            }
            if drag.cancelled {
                if let Some(start) = s.lightbox_pan_start.take() {
                    s.lightbox_pan = start;
                }
                return;
            }
            let start = *s.lightbox_pan_start.get_or_insert(s.lightbox_pan);
            s.lightbox_pan = (
                (start.0 + drag.dx).clamp(-900.0, 900.0),
                (start.1 + drag.dy).clamp(-900.0, 900.0),
            );
            if drag.phase == rune::Phase::Up {
                s.lightbox_pan_start = None;
            }
        })
        .on_double_press(|s: &mut AppState| {
            if (s.lightbox_zoom - 1.0).abs() > 0.05 {
                s.lightbox_zoom = 1.0;
                s.lightbox_pan = (0.0, 0.0);
            } else {
                s.lightbox_zoom = 2.0;
            }
        })
        .child(img_inner);

    let zoom_controls = row()
        .key("lb-zoom-controls")
        .gap(2.0)
        .center_y()
        .child(
            IconButton::new(&ic::MINUS)
                .label("Zoom out")
                .help("Zoom out")
                .variant(IconButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .on_press(|s: &mut AppState| {
                    s.lightbox_zoom = (s.lightbox_zoom - 0.25).max(0.5);
                    if s.lightbox_zoom <= 1.01 {
                        s.lightbox_pan = (0.0, 0.0);
                    }
                })
                .build(k)
                .key("lb-zoom-out"),
        )
        .child(
            Button::new(format!("{}%", (zoom * 100.0).round() as i32))
                .variant(ButtonVariant::GhostMuted)
                .control_size(ControlSize::Small)
                .help("Reset zoom and pan")
                .on_press(|s: &mut AppState| {
                    s.lightbox_zoom = 1.0;
                    s.lightbox_pan = (0.0, 0.0);
                })
                .build(k)
                .key("lb-zoom-reset"),
        )
        .child(
            IconButton::new(&ic::PLUS)
                .label("Zoom in")
                .help("Zoom in")
                .variant(IconButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .on_press(|s: &mut AppState| {
                    s.lightbox_zoom = (s.lightbox_zoom + 0.25).min(4.0);
                })
                .build(k)
                .key("lb-zoom-in"),
        );

    let mut footer_actions = row().gap(6.0).center_y().child(zoom_controls);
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

    let size_part = s
        .lightbox_file_size
        .or_else(|| {
            item.cached_path
                .as_deref()
                .and_then(|pth| std::fs::metadata(pth).ok())
                .map(|m| m.len())
        })
        .map(|b| format!(" · {}", crate::ui::components::format_bytes(b)))
        .unwrap_or_default();

    let dims = if item.width > 0 && item.height > 0 {
        format!("{} · {}×{}{size_part}", item.extension.to_uppercase(), item.width, item.height)
    } else {
        format!("{}{size_part}", item.extension.to_uppercase())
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
