use crate::config::SearchMode;
use crate::state::{AppState, Route, SettingsTab};
use crate::ui::components::{Paint, icon_glyph};
use crate::ui::icons as ic;
use rune::{Color, Cursor, El, Icon, Key, ScrollSpec, Tx, col, el, row, text};
use rune_kit::TextInput;

#[derive(Clone)]
pub enum PaletteAction {
    Go(Route),
    SearchMode(SearchMode),
    NewNote,
    ToggleSidebar,
    ToggleDock,
    TogglePin,
    CheckUpdate,
    OpenDownloads,
    OpenBookmark(String),
}

#[derive(Clone)]
pub struct PaletteItem {
    pub key: String,
    pub label: String,
    pub hint: &'static str,
    pub icon: &'static Icon,
    pub action: PaletteAction,
}

pub fn items_for(s: &AppState) -> Vec<PaletteItem> {
    let mut items = vec![
        PaletteItem { key: "go-home".into(), label: "Go to Home".into(), hint: "View", icon: &ic::HOME, action: PaletteAction::Go(Route::Home) },
        PaletteItem { key: "go-media".into(), label: "Go to Media".into(), hint: "View", icon: &ic::LAYOUT_GRID, action: PaletteAction::Go(Route::Media) },
        PaletteItem { key: "go-notes".into(), label: "Go to Notes".into(), hint: "View", icon: &ic::NOTEBOOK_PEN, action: PaletteAction::Go(Route::Notes) },
        PaletteItem { key: "go-browser".into(), label: "Go to Browser".into(), hint: "View", icon: &ic::GLOBE, action: PaletteAction::Go(Route::Browser) },
        PaletteItem { key: "go-fonts".into(), label: "Google Fonts Downloader".into(), hint: "Tool", icon: &ic::TYPE, action: PaletteAction::Go(Route::Fonts) },
        PaletteItem { key: "go-rmbg".into(), label: "Remove BG".into(), hint: "Tool", icon: &ic::SCISSORS, action: PaletteAction::Go(Route::RemoveBg) },
        PaletteItem { key: "go-convert".into(), label: "Video Converter".into(), hint: "Tool", icon: &ic::ARROW_LEFT_RIGHT, action: PaletteAction::Go(Route::VideoConvert) },
        PaletteItem { key: "go-sfx".into(), label: "SFX Grabber".into(), hint: "Tool", icon: &ic::VOLUME_2, action: PaletteAction::Go(Route::Sfx) },
        PaletteItem { key: "go-music".into(), label: "Music Grabber".into(), hint: "Tool", icon: &ic::MUSIC, action: PaletteAction::Go(Route::Music) },
        PaletteItem { key: "go-video".into(), label: "Video Grabber".into(), hint: "Tool", icon: &ic::VIDEO, action: PaletteAction::Go(Route::Video) },
        PaletteItem { key: "mode-images".into(), label: "Search Images".into(), hint: "Media", icon: &ic::IMAGE, action: PaletteAction::SearchMode(SearchMode::Images) },
        PaletteItem { key: "mode-gifs".into(), label: "Search GIFs".into(), hint: "Media", icon: &ic::FILM, action: PaletteAction::SearchMode(SearchMode::Gifs) },
        PaletteItem { key: "mode-saved".into(), label: "Open Saved Favorites".into(), hint: "Media", icon: &ic::STAR, action: PaletteAction::Go(Route::Media) },
        PaletteItem { key: "act-newnote".into(), label: "New Note".into(), hint: "Notes", icon: &ic::PLUS, action: PaletteAction::NewNote },
        PaletteItem { key: "act-sidebar".into(), label: "Toggle Sidebar".into(), hint: "Window", icon: &ic::PANEL_LEFT, action: PaletteAction::ToggleSidebar },
        PaletteItem { key: "act-dock".into(), label: "Toggle Docking".into(), hint: "Window", icon: &ic::PANEL_RIGHT, action: PaletteAction::ToggleDock },
        PaletteItem { key: "act-pin".into(), label: "Toggle Always on Top".into(), hint: "Window", icon: &ic::PIN, action: PaletteAction::TogglePin },
        PaletteItem { key: "act-dl".into(), label: "Open Downloads Folder".into(), hint: "Files", icon: &ic::FOLDER, action: PaletteAction::OpenDownloads },
        PaletteItem { key: "act-upd".into(), label: "Check for Updates".into(), hint: "App", icon: &ic::REFRESH_CW, action: PaletteAction::CheckUpdate },
        PaletteItem { key: "set-gen".into(), label: "Settings: General".into(), hint: "Settings", icon: &ic::SLIDERS_HORIZONTAL, action: PaletteAction::Go(Route::Settings(SettingsTab::General)) },
        PaletteItem { key: "set-apps".into(), label: "Settings: Target Apps".into(), hint: "Settings", icon: &ic::APP_WINDOW, action: PaletteAction::Go(Route::Settings(SettingsTab::Apps)) },
        PaletteItem { key: "set-shortcuts".into(), label: "Settings: Shortcuts".into(), hint: "Settings", icon: &ic::KEYBOARD, action: PaletteAction::Go(Route::Settings(SettingsTab::Shortcuts)) },
        PaletteItem { key: "set-src".into(), label: "Settings: Sources".into(), hint: "Settings", icon: &ic::CPU, action: PaletteAction::Go(Route::Settings(SettingsTab::Sources)) },
        PaletteItem { key: "set-br".into(), label: "Settings: Browser".into(), hint: "Settings", icon: &ic::GLOBE, action: PaletteAction::Go(Route::Settings(SettingsTab::Browser)) },
        PaletteItem { key: "set-ytdlp".into(), label: "Settings: yt-dlp".into(), hint: "Settings", icon: &ic::DOWNLOAD, action: PaletteAction::Go(Route::Settings(SettingsTab::YtDlp)) },
        PaletteItem { key: "set-tools".into(), label: "Settings: Tools".into(), hint: "Settings", icon: &ic::SLIDERS_HORIZONTAL, action: PaletteAction::Go(Route::Settings(SettingsTab::Tools)) },
        PaletteItem { key: "set-st".into(), label: "Settings: Storage".into(), hint: "Settings", icon: &ic::HARD_DRIVE, action: PaletteAction::Go(Route::Settings(SettingsTab::Storage)) },
        PaletteItem { key: "set-ab".into(), label: "Settings: About".into(), hint: "Settings", icon: &ic::INFO, action: PaletteAction::Go(Route::Settings(SettingsTab::About)) },
    ];
    for (idx, bm) in s.config.bookmarks.iter().enumerate() {
        items.push(PaletteItem {
            key: format!("bm-{idx}"),
            label: format!("Open {}", bm.title),
            hint: "Bookmark",
            icon: &ic::BOOKMARK,
            action: PaletteAction::OpenBookmark(bm.url.clone()),
        });
    }

    let q = s.palette_query.text.trim().to_lowercase();
    if !q.is_empty() {
        items.retain(|it| {
            it.label.to_lowercase().contains(&q) || it.hint.to_lowercase().contains(&q)
        });
    }
    items
}

pub fn overlay(s: &AppState, p: Paint) -> El {
    let k = p.k;
    let items = items_for(s);
    let sel_idx = s.palette_selected.min(items.len().saturating_sub(1));

    let input = TextInput::new(&s.palette_query)
        .width(None)
        .height(38.0)
        .leading_icon(&ic::SEARCH)
        .leading_icon_size(14.0)
        .placeholder("Type a command or bookmark…")
        .on_edit(|s: &mut AppState| &mut s.palette_query)
        .on_change(|s: &mut AppState, _| {
            s.palette_selected = 0;
        })
        .on_submit(|s: &mut AppState, tx: &mut Tx| {
            let list = items_for(s);
            let idx = s.palette_selected.min(list.len().saturating_sub(1));
            if let Some(item) = list.get(idx).cloned() {
                s.execute_palette_action(item, tx);
            }
        })
        .build(k)
        .key("palette-input");

    let mut list_col = col()
        .key("palette-list")
        .w_full()
        .max_h(300.0)
        .scroll(ScrollSpec::default())
        .scroll_edge_fade(16.0)
        .gap(2.0);

    if items.is_empty() {
        list_col = list_col.child(
            row()
                .w_full()
                .h(34.0)
                .px(10.0)
                .center_y()
                .child(text("No matching commands").font(p.caption()).color(k.c.text_muted)),
        );
    } else {
        for (idx, item) in items.into_iter().enumerate() {
            let is_sel = idx == sel_idx;
            let item_clone = item.clone();
            list_col = list_col.child(
                row()
                    .key(format!("pal-item-{}", item.key))
                    .role("option")
                    .label(item.label.clone())
                    .checked(is_sel)
                    .focusable(true)
                    .cursor(Cursor::Pointer)
                    .w_full()
                    .h(32.0)
                    .px(10.0)
                    .gap(8.0)
                    .center_y()
                    .justify_between()
                    .radius(k.radius.sm)
                    .fill(if is_sel { k.c.layer_02 } else { Color::TRANSPARENT })
                    .hover(k.c.hover)
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        s.execute_palette_action(item_clone.clone(), tx);
                    })
                    .child(
                        row()
                            .gap(8.0)
                            .center_y()
                            .grow(1.0)
                            .min_w(0.0)
                            .child(icon_glyph(
                                item.icon,
                                14.0,
                                if is_sel { k.c.icon_base } else { k.c.icon_muted },
                            ))
                            .child(
                                el().grow(1.0)
                                    .min_w(0.0)
                                    .clip_x()
                                    .child(
                                        text(item.label)
                                            .font(p.label())
                                            .color(if is_sel { k.c.text_base } else { k.c.text_muted })
                                            .a11y_hidden(),
                                    ),
                            ),
                    )
                    .child(
                        text(item.hint)
                            .font(p.micro())
                            .color(k.c.text_faint)
                            .a11y_hidden(),
                    ),
            );
        }
    }

    let card = col()
        .key("palette-card")
        .w_full()
        .max_w(420.0)
        .padding(10.0)
        .gap(8.0)
        .radius(k.radius.lg)
        .fill(k.c.layer_01)
        .border(p.hair, k.c.border_base)
        .hit()
        .on_press(|_: &mut AppState| {})
        .child(input)
        .child(list_col);

    el().key("palette-backdrop")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .pt(72.0)
        .px(16.0)
        .items_center()
        .on_key_preview(|s: &mut AppState, ev, tx: &mut Tx| match ev.key {
            Key::Escape => {
                s.close_palette();
                true
            }
            Key::Down => {
                let len = items_for(s).len();
                if len > 0 {
                    s.palette_selected = (s.palette_selected + 1) % len;
                }
                true
            }
            Key::Up => {
                let len = items_for(s).len();
                if len > 0 {
                    s.palette_selected = if s.palette_selected == 0 {
                        len - 1
                    } else {
                        s.palette_selected - 1
                    };
                }
                true
            }
            Key::Enter => {
                let list = items_for(s);
                let idx = s.palette_selected.min(list.len().saturating_sub(1));
                if let Some(item) = list.get(idx).cloned() {
                    s.execute_palette_action(item, tx);
                }
                true
            }
            _ => false,
        })
        .child(
            el().key("palette-scrim")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .fill(Color::srgba_u8(0, 0, 0, 170))
                .on_press(|s: &mut AppState| s.close_palette()),
        )
        .child(card)
}
