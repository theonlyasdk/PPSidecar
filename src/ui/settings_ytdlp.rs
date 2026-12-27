use crate::cache;
use crate::config::{
    self, YT_AUDIO_QUALITY_PRESETS, YT_FILENAME_PRESETS, YT_RATE_LIMIT_PRESETS,
    YT_RETRIES_PRESETS, YT_SPONSORBLOCK_PRESETS, YtBrowserCategory, YtCookiesBrowser,
};
use crate::state::AppState;
use crate::tools::updater::ToolId;
use crate::tools::ytdlp::{self, YtAudioFormat, YtMode, YtVideoContainer, YtVideoQuality};
use crate::ui::components::{
    Paint, icon_glyph, modal_backdrop, setting_row, settings_section, solid_btn, switch_row,
    switch_row_disabled, tile_icon_btn,
};
use crate::ui::icons as ic;
use rune::{Color, Cursor, El, ScrollSpec, col, el, row, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Select, SelectAppearance,
    Spinner, TextArea, TextInput,
};

pub fn pane(s: &AppState, p: Paint, overlays: &mut Vec<El>) -> El {
    let k = p.k;

    if s.yt_paste_cookies_open {
        overlays.push(paste_cookies_overlay(s, p));
    }

    let cookies_sec = cookies_section(s, p, overlays);
    let defaults_sec = defaults_section(s, p, overlays);
    let media_sec = media_extras_section(s, p, overlays);
    let engine_sec = connection_engine_section(s, p, overlays);

    col()
        .key("settings-ytdlp-pane")
        .w_full()
        .gap(12.0)
        .child(cookies_sec)
        .child(defaults_sec)
        .child(media_sec)
        .child(engine_sec)
        .child(
            row()
                .w_full()
                .justify_end()
                .child(
                    Button::new("Reset yt-dlp options")
                        .variant(ButtonVariant::GhostMuted)
                        .icon(&ic::ROTATE_CW)
                        .control_size(ControlSize::Small)
                        .help("Reset yt-dlp options: restore all yt-dlp preferences to defaults")
                        .on_press(|s: &mut AppState| s.reset_ytdlp_settings())
                        .build(k)
                        .key("ytdlp-reset-btn"),
                ),
        )
}

fn cookies_section(s: &AppState, p: Paint, overlays: &mut Vec<El>) -> El {
    let k = p.k;
    let cur_browser = s.config.ytdlp_cookies_browser;
    let cur_cat = cur_browser.category();
    let cur_installed = s.yt_installed_browsers.contains(&cur_browser);

    // Quick suggestion strip when cookies are off and a Firefox-family browser (like Waterfox) is installed.
    let quick_gecko = (cur_browser == YtCookiesBrowser::None)
        .then(|| {
            s.yt_installed_browsers
                .iter()
                .copied()
                .find(|b| b.is_gecko() && *b != YtCookiesBrowser::Firefox)
                .or_else(|| {
                    s.yt_installed_browsers
                        .iter()
                        .copied()
                        .find(|b| *b == YtCookiesBrowser::Firefox)
                })
        })
        .flatten();

    let mut rows: Vec<El> = Vec::new();

    if let Some(suggested) = quick_gecko {
        rows.push(
            row()
                .key("ytdlp-cookie-suggest")
                .w_full()
                .px(12.0)
                .py(8.0)
                .gap(8.0)
                .center_y()
                .justify_between()
                .child(
                    row()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(7.0)
                        .center_y()
                        .child(icon_glyph(&ic::SPARKLES, 13.0, k.c.success.icon))
                        .child(
                            text(format!(
                                "{} detected. Recommended for YouTube cookies.",
                                suggested.label()
                            ))
                            .font(p.caption())
                            .color(k.c.text_base)
                            .wrap(),
                        ),
                )
                .child(solid_btn(
                    p,
                    "ytdlp-cookie-use-suggested",
                    Some(&ic::CHECK),
                    format!("Use {}", suggested.label()),
                    true,
                    false,
                    26.0,
                    move |s: &mut AppState| {
                        s.set_ytdlp_cookies_browser(suggested);
                        s.test_ytdlp_cookies();
                    },
                )),
        );
    }

    // Compact Cookie source selector button that opens the searchable picker dialog.
    let show_dot = matches!(
        cur_cat,
        YtBrowserCategory::FirstParty
            | YtBrowserCategory::FirefoxFork
            | YtBrowserCategory::ChromiumFork
    );
    let dot_col = if cur_installed {
        k.c.success.icon
    } else {
        Color::srgba_u8(255, 255, 255, 56)
    };
    let picker_btn = row()
        .key("ytdlp-cookie-picker-btn")
        .role("button")
        .label("Choose cookie source")
        .focusable(true)
        .cursor(Cursor::Pointer)
        .h(26.0)
        .px(9.0)
        .gap(6.0)
        .center_y()
        .radius(k.radius.sm)
        .fill(k.c.layer_02)
        .hover(k.c.layer_03)
        .press(k.c.pressed)
        .on_press(|s: &mut AppState| {
            s.yt_cookie_search_edit = rune::TextEdit::new("");
            s.yt_cookie_picker_open = true;
            s.sync_webview(false);
        })
        .children(show_dot.then(|| el().w(6.0).h(6.0).radius(3.0).fill(dot_col).a11y_hidden()))
        .child(
            text(cur_browser.label())
                .font(p.caption())
                .color(k.c.text_base)
                .a11y_hidden(),
        )
        .child(icon_glyph(&ic::CHEVRON_DOWN, 12.0, k.c.icon_muted));

    rows.push(setting_row(
        p,
        "ytdlp-cookie-source-row",
        Some(&ic::SHIELD),
        "Cookie source",
        picker_btn,
    ));

    if matches!(
        cur_cat,
        YtBrowserCategory::FirstParty
            | YtBrowserCategory::FirefoxFork
            | YtBrowserCategory::ChromiumFork
    ) {
        // Profile selector (auto-populated from installs.ini / profiles.ini / Chromium profiles)
        let mut prof_opts: Vec<String> = vec!["Auto (default)".to_string()];
        for entry in &s.yt_browser_profiles {
            if !prof_opts.iter().any(|x| x.eq_ignore_ascii_case(&entry.name)) {
                prof_opts.push(entry.name.clone());
            }
        }
        let prof_refs: Vec<&str> = prof_opts.iter().map(String::as_str).collect();
        let cur_prof_lbl = if s.config.ytdlp_cookies_profile.trim().is_empty() {
            "Auto (default)"
        } else {
            s.config.ytdlp_cookies_profile.trim()
        };
        let prof_sel = Select::new("ytdlp-profile-select", &prof_refs)
            .label("Browser profile")
            .appearance(SelectAppearance::Inline)
            .current(Some(cur_prof_lbl))
            .open(s.is_overlay_open("ytdlp-profile-select"))
            .on_toggle(|s: &mut AppState| s.toggle_overlay("ytdlp-profile-select"))
            .on_close(|s: &mut AppState| s.open_overlay = None)
            .on_choose(|s: &mut AppState, v, _| {
                if v == "Auto (default)" {
                    s.set_ytdlp_cookies_profile("");
                } else {
                    s.set_ytdlp_cookies_profile(v);
                }
                s.open_overlay = None;
            })
            .build(k, overlays);
        rows.push(setting_row(
            p,
            "ytdlp-profile-row",
            Some(&ic::GLOBE),
            "Profile",
            prof_sel,
        ));

        if cur_browser.is_gecko() {
            let cont_input = TextInput::new(&s.yt_cookies_container_edit)
                .width(Some(140.0))
                .placeholder("None")
                .on_edit(|s: &mut AppState| &mut s.yt_cookies_container_edit)
                .on_change(|s: &mut AppState, _| {
                    let v = s.yt_cookies_container_edit.text.clone();
                    s.set_ytdlp_cookies_container(&v);
                })
                .on_blur(|s: &mut AppState, _| {
                    let v = s.yt_cookies_container_edit.text.clone();
                    s.set_ytdlp_cookies_container(&v);
                })
                .build(k)
                .key("ytdlp-container-input");
            rows.push(setting_row(
                p,
                "ytdlp-container-row",
                Some(&ic::LAYERS),
                "Container",
                cont_input,
            ));
        }
    } else if cur_cat == YtBrowserCategory::CookiesFile {
        let file_input = TextInput::new(&s.yt_cookies_file_edit)
            .width(None)
            .placeholder("C:\\path\\to\\cookies.txt")
            .leading_icon(&ic::LOCK)
            .leading_icon_size(13.0)
            .on_edit(|s: &mut AppState| &mut s.yt_cookies_file_edit)
            .on_blur(|s: &mut AppState, _| s.apply_ytdlp_cookies_file())
            .on_submit(|s: &mut AppState, _| s.apply_ytdlp_cookies_file())
            .build(k)
            .key("ytdlp-cfile-input");

        rows.push(
            col()
                .key("ytdlp-cfile-row")
                .w_full()
                .px(12.0)
                .py(10.0)
                .gap(8.0)
                .child(file_input)
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .center_y()
                        .gap(6.0)
                        .child(
                            text("Export using a Netscape cookies.txt browser extension.")
                                .font(p.micro())
                                .color(k.c.text_faint)
                                .grow(1.0)
                                .min_w(0.0)
                                .wrap(),
                        )
                        .child(
                            row()
                                .gap(5.0)
                                .center_y()
                                .child(solid_btn(
                                    p,
                                    "ytdlp-cfile-paste",
                                    Some(&ic::CLIPBOARD_PASTE),
                                    "Paste",
                                    false,
                                    false,
                                    26.0,
                                    |s: &mut AppState| {
                                        s.yt_paste_cookies_open = true;
                                        s.sync_webview(false);
                                    },
                                ))
                                .child(solid_btn(
                                    p,
                                    "ytdlp-cfile-browse",
                                    Some(&ic::FOLDER),
                                    "Browse…",
                                    true,
                                    false,
                                    26.0,
                                    |s: &mut AppState| s.pick_ytdlp_cookies_file(),
                                )),
                        ),
                ),
        );
    } else if cur_cat == YtBrowserCategory::CustomFolder {
        let dir_input = TextInput::new(&s.yt_cookies_profile_edit)
            .width(None)
            .placeholder("Profile or User Data folder path…")
            .leading_icon(&ic::FOLDER)
            .leading_icon_size(13.0)
            .on_edit(|s: &mut AppState| &mut s.yt_cookies_profile_edit)
            .on_blur(|s: &mut AppState, _| {
                let v = s.yt_cookies_profile_edit.text.clone();
                s.set_ytdlp_cookies_profile(&v);
            })
            .on_submit(|s: &mut AppState, _| {
                let v = s.yt_cookies_profile_edit.text.clone();
                s.set_ytdlp_cookies_profile(&v);
            })
            .build(k)
            .key("ytdlp-cdir-input");

        let detected_hint = s.yt_browser_profiles.first().map(|pr| {
            let eng = if pr.family == crate::browser::cookies::BrowserFamily::Gecko {
                "Firefox-style (cookies.sqlite)"
            } else {
                "Chromium-style (Cookies DB)"
            };
            format!("Detected: {eng} · {}", pr.name)
        });

        rows.push(
            col()
                .key("ytdlp-cdir-row")
                .w_full()
                .px(12.0)
                .py(10.0)
                .gap(8.0)
                .child(dir_input)
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .center_y()
                        .gap(6.0)
                        .child(
                            text(detected_hint.unwrap_or_else(|| {
                                "Point to any fork or portable browser profile folder.".into()
                            }))
                            .font(p.micro())
                            .color(k.c.text_faint)
                            .grow(1.0)
                            .min_w(0.0)
                            .wrap(),
                        )
                        .child(solid_btn(
                            p,
                            "ytdlp-cdir-browse",
                            Some(&ic::FOLDER),
                            "Browse…",
                            true,
                            false,
                            26.0,
                            |s: &mut AppState| s.pick_ytdlp_custom_profile_folder(),
                        )),
                ),
        );
    }

    // Action & verification row (Rescan + Test cookies + live status stacked cleanly so they never overlap)
    if cur_browser != YtCookiesBrowser::None {
        let status_el = match &s.yt_cookie_test_result {
            Some((ok, msg)) => text(msg.clone())
                .key("ytdlp-cookie-verify-status")
                .font(p.caption())
                .color(if *ok { k.c.success.icon } else { k.c.danger.icon })
                .w_full()
                .wrap()
                .selectable(true),
            None if s.yt_cookie_test_busy => row()
                .key("ytdlp-cookie-verify-status")
                .w_full()
                .gap(6.0)
                .center_y()
                .child(Spinner::new().size(12.0).build(k))
                .child(text("Testing cookies…").font(p.caption()).color(k.c.text_muted)),
            None => text("Verify before downloading to confirm cookies work.")
                .key("ytdlp-cookie-verify-status")
                .font(p.micro())
                .color(k.c.text_faint)
                .w_full()
                .wrap(),
        };

        rows.push(
            col()
                .key("ytdlp-cookie-verify-row")
                .w_full()
                .px(12.0)
                .py(8.0)
                .gap(6.0)
                .child(status_el)
                .child(
                    row()
                        .w_full()
                        .justify_end()
                        .gap(4.0)
                        .center_y()
                        .child(
                            IconButton::new(&ic::REFRESH_CW)
                                .label("Rescan browsers")
                                .help("Rescan installed browsers and profiles")
                                .variant(IconButtonVariant::Ghost)
                                .control_size(ControlSize::Small)
                                .on_press(|s: &mut AppState| {
                                    s.refresh_yt_browser_state();
                                    s.show_toast("Rescanned browsers", false);
                                })
                                .build(k)
                                .key("ytdlp-rescan-browsers"),
                        )
                        .child(solid_btn(
                            p,
                            "ytdlp-test-cookies-btn",
                            Some(&ic::SHIELD_CHECK),
                            if s.yt_cookie_test_busy { "Testing…" } else { "Test cookies" },
                            false,
                            s.yt_cookie_test_busy,
                            26.0,
                            |s: &mut AppState| s.test_ytdlp_cookies(),
                        )),
                ),
        );
    }

    settings_section(p, "ytdlp-cookies-card", "Cookies & Authentication", rows)
}

pub fn cookie_picker_overlay(s: &AppState, p: Paint) -> El {
    let k = p.k;
    let query = s.yt_cookie_search_edit.text.trim().to_ascii_lowercase();
    let cur = s.config.ytdlp_cookies_browser;

    let search = TextInput::new(&s.yt_cookie_search_edit)
        .width(None)
        .placeholder("Search browsers or options…")
        .leading_icon(&ic::SEARCH)
        .leading_icon_size(13.0)
        .on_edit(|s: &mut AppState| &mut s.yt_cookie_search_edit)
        .build(k)
        .key("ytdlp-cookie-search");

    let groups: &[(&str, &[YtCookiesBrowser])] = &[
        ("General", &[YtCookiesBrowser::None]),
        ("First-party", &YtCookiesBrowser::FIRST_PARTY),
        ("Firefox forks", &YtCookiesBrowser::FIREFOX_FORKS),
        ("Chromium forks", &YtCookiesBrowser::CHROMIUM_FORKS),
        ("Custom", &[YtCookiesBrowser::CookiesFile, YtCookiesBrowser::CustomProfile]),
    ];

    let mut list = col().w_full().gap(10.0);
    let mut total_matches = 0usize;

    for &(group_name, items) in groups {
        let group_matches: Vec<YtCookiesBrowser> = items
            .iter()
            .copied()
            .filter(|b| {
                if query.is_empty() {
                    return true;
                }
                b.label().to_ascii_lowercase().contains(&query)
                    || group_name.to_ascii_lowercase().contains(&query)
            })
            .collect();
        if group_matches.is_empty() {
            continue;
        }
        total_matches += group_matches.len();

        let mut sec = col()
            .w_full()
            .gap(3.0)
            .child(
                text(group_name)
                    .font(p.micro())
                    .color(k.c.text_faint),
            );
        for b in group_matches {
            let active = cur == b;
            let installed = s.yt_installed_browsers.contains(&b);
            let show_dot = matches!(
                b.category(),
                YtBrowserCategory::FirstParty
                    | YtBrowserCategory::FirefoxFork
                    | YtBrowserCategory::ChromiumFork
            );
            let dot_col = if installed {
                k.c.success.icon
            } else {
                Color::srgba_u8(255, 255, 255, 38)
            };
            let bg = if active { k.c.layer_03 } else { Color::TRANSPARENT };
            let key_slug = b.label().to_lowercase().replace([' ', '.'], "-");

            sec = sec.child(
                row()
                    .key(format!("ytdlp-br-{key_slug}"))
                    .role("option")
                    .label(b.label())
                    .checked(active)
                    .focusable(true)
                    .cursor(Cursor::Pointer)
                    .w_full()
                    .h(32.0)
                    .px(10.0)
                    .gap(8.0)
                    .center_y()
                    .justify_between()
                    .radius(k.radius.sm)
                    .fill(bg)
                    .hover(k.c.layer_02)
                    .press(k.c.pressed)
                    .on_press(move |s: &mut AppState| {
                        s.set_ytdlp_cookies_browser(b);
                        s.sync_yt_cmd_preview();
                        s.yt_cookie_picker_open = false;
                        s.sync_webview(s.route == crate::state::Route::Browser);
                    })
                    .child(
                        row()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(8.0)
                            .center_y()
                            .children(show_dot.then(|| {
                                el().w(6.0).h(6.0).radius(3.0).fill(dot_col).a11y_hidden()
                            }))
                            .child(
                                text(b.label())
                                    .font(p.label())
                                    .color(if active || installed || !show_dot {
                                        k.c.text_base
                                    } else {
                                        k.c.text_muted
                                    })
                                    .max_lines(1)
                                    .a11y_hidden(),
                            ),
                    )
                    .child(
                        row()
                            .gap(8.0)
                            .center_y()
                            .children((show_dot && installed).then(|| {
                                text("Detected")
                                    .font(p.micro())
                                    .color(k.c.success.icon)
                                    .a11y_hidden()
                            }))
                            .children(active.then(|| icon_glyph(&ic::CHECK, 13.0, k.c.text_base))),
                    ),
            );
        }
        list = list.child(sec);
    }

    if total_matches == 0 {
        list = list.child(
            el().w_full()
                .py(20.0)
                .center()
                .child(
                    text("No matching cookie source found.")
                        .font(p.caption())
                        .color(k.c.text_faint),
                ),
        );
    }

    let card = col()
        .key("ytdlp-cookie-picker-card")
        .w_full()
        .max_w(400.0)
        .padding(14.0)
        .gap(10.0)
        .radius(k.radius.lg)
        .fill(k.c.bg_deep)
        .border(p.hair, k.c.border_base)
        .hit()
        .on_press(|_: &mut AppState| {})
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(text("Choose cookie source").font(p.label()).color(k.c.text_base))
                .child(tile_icon_btn(
                    p,
                    "ytdlp-cookie-picker-close",
                    "Close",
                    &ic::X,
                    26.0,
                    false,
                    false,
                    |s: &mut AppState| {
                        s.yt_cookie_picker_open = false;
                        s.sync_webview(s.route == crate::state::Route::Browser);
                    },
                )),
        )
        .child(search)
        .child(
            col()
                .key("ytdlp-cookie-picker-list")
                .w_full()
                .h(340.0)
                .scroll(ScrollSpec::default())
                .scroll_edge_fade(14.0)
                .child(list),
        );

    modal_backdrop("ytdlp-cookie-picker", card, |s| {
        s.yt_cookie_picker_open = false;
        s.sync_webview(s.route == crate::state::Route::Browser);
    })
}

fn defaults_section(s: &AppState, p: Paint, overlays: &mut Vec<El>) -> El {
    let k = p.k;

    let afmt_labels: Vec<&'static str> = YtAudioFormat::ALL.iter().map(|f| f.label()).collect();
    let afmt_sel = Select::new("ytdlp-def-afmt", &afmt_labels)
        .label("Audio format")
        .appearance(SelectAppearance::Inline)
        .current(Some(
            YtAudioFormat::from_cli(&s.config.ytdlp_default_audio_format)
                .unwrap_or_default()
                .label(),
        ))
        .open(s.is_overlay_open("ytdlp-def-afmt"))
        .on_toggle(|s: &mut AppState| s.toggle_overlay("ytdlp-def-afmt"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .on_choose(|s: &mut AppState, v, _| {
            if let Some(f) = YtAudioFormat::ALL.iter().copied().find(|f| f.label() == v) {
                s.set_ytdlp_default_audio_format(f);
            }
            s.sync_yt_cmd_preview();
            s.open_overlay = None;
        })
        .build(k, overlays);

    let aqual_labels: Vec<&'static str> = YT_AUDIO_QUALITY_PRESETS.iter().map(|(_, l)| *l).collect();
    let aqual_sel = Select::new("ytdlp-def-aqual", &aqual_labels)
        .label("Audio quality")
        .appearance(SelectAppearance::Inline)
        .current(Some(config::yt_audio_quality_label(&s.config.ytdlp_audio_quality)))
        .open(s.is_overlay_open("ytdlp-def-aqual"))
        .on_toggle(|s: &mut AppState| s.toggle_overlay("ytdlp-def-aqual"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .on_choose(|s: &mut AppState, v, _| {
            s.config.ytdlp_audio_quality = config::parse_yt_audio_quality(v).to_string();
            s.save_config();
            s.sync_yt_cmd_preview();
            s.open_overlay = None;
        })
        .build(k, overlays);

    let vq_labels: Vec<&'static str> = YtVideoQuality::ALL.iter().map(|q| q.label()).collect();
    let vq_sel = Select::new("ytdlp-def-vq", &vq_labels)
        .label("Video quality")
        .appearance(SelectAppearance::Inline)
        .current(Some(
            YtVideoQuality::from_label_loose(&s.config.ytdlp_default_video_quality)
                .unwrap_or_default()
                .label(),
        ))
        .open(s.is_overlay_open("ytdlp-def-vq"))
        .on_toggle(|s: &mut AppState| s.toggle_overlay("ytdlp-def-vq"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .on_choose(|s: &mut AppState, v, _| {
            if let Some(q) = YtVideoQuality::ALL.iter().copied().find(|q| q.label() == v) {
                s.set_ytdlp_default_video_quality(q);
            }
            s.sync_yt_cmd_preview();
            s.open_overlay = None;
        })
        .build(k, overlays);

    let vc_labels: Vec<&'static str> = YtVideoContainer::ALL.iter().map(|c| c.label()).collect();
    let vc_sel = Select::new("ytdlp-def-vc", &vc_labels)
        .label("Video container")
        .appearance(SelectAppearance::Inline)
        .current(Some(
            YtVideoContainer::from_cli(&s.config.ytdlp_default_video_container)
                .unwrap_or_default()
                .label(),
        ))
        .open(s.is_overlay_open("ytdlp-def-vc"))
        .on_toggle(|s: &mut AppState| s.toggle_overlay("ytdlp-def-vc"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .on_choose(|s: &mut AppState, v, _| {
            if let Some(c) = YtVideoContainer::ALL.iter().copied().find(|c| c.label() == v) {
                s.set_ytdlp_default_video_container(c);
            }
            s.sync_yt_cmd_preview();
            s.open_overlay = None;
        })
        .build(k, overlays);

    let tpl_labels: Vec<&'static str> = YT_FILENAME_PRESETS.iter().map(|(_, l, _)| *l).collect();
    let tpl_sel = Select::new("ytdlp-def-tpl", &tpl_labels)
        .label("Filename style")
        .appearance(SelectAppearance::Inline)
        .current(Some(config::yt_filename_preset_label(&s.config.ytdlp_filename_template)))
        .open(s.is_overlay_open("ytdlp-def-tpl"))
        .on_toggle(|s: &mut AppState| s.toggle_overlay("ytdlp-def-tpl"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .on_choose(|s: &mut AppState, v, _| {
            s.config.ytdlp_filename_template = config::parse_yt_filename_preset(v).to_string();
            s.save_config();
            s.sync_yt_cmd_preview();
            s.open_overlay = None;
        })
        .build(k, overlays);

    let default_dir = ytdlp::ytdlp_output_dir(YtMode::Video, s.config.override_root_opt())
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();

    let mut rows = vec![
        setting_row(p, "ytdlp-afmt-row", Some(&ic::MUSIC), "Audio format", afmt_sel),
        setting_row(p, "ytdlp-aqual-row", Some(&ic::SLIDERS_HORIZONTAL), "Audio quality", aqual_sel),
        setting_row(p, "ytdlp-vq-row", Some(&ic::VIDEO), "Video quality", vq_sel),
        setting_row(p, "ytdlp-vc-row", Some(&ic::FILM), "Video container", vc_sel),
        setting_row(p, "ytdlp-tpl-row", Some(&ic::TYPE), "Filename style", tpl_sel),
    ];

    if s.config.ytdlp_filename_template == "custom" {
        let custom_tpl = TextInput::new(&s.yt_custom_tpl_edit)
            .width(None)
            .placeholder("%(title).120s.%(ext)s")
            .on_edit(|s: &mut AppState| &mut s.yt_custom_tpl_edit)
            .on_blur(|s: &mut AppState, _| {
                s.config.ytdlp_custom_template = s.yt_custom_tpl_edit.text.trim().to_string();
                s.save_config();
                s.sync_yt_cmd_preview();
            })
            .on_submit(|s: &mut AppState, _| {
                s.config.ytdlp_custom_template = s.yt_custom_tpl_edit.text.trim().to_string();
                s.save_config();
                s.sync_yt_cmd_preview();
            })
            .build(k)
            .key("ytdlp-custom-tpl-input");
        rows.push(
            col()
                .w_full()
                .px(12.0)
                .py(8.0)
                .gap(4.0)
                .child(text("Custom template").font(p.micro()).color(k.c.text_muted))
                .child(custom_tpl),
        );
    }

    let out_input = TextInput::new(&s.yt_output_dir_edit)
        .width(None)
        .placeholder(default_dir)
        .leading_icon(&ic::FOLDER)
        .leading_icon_size(13.0)
        .on_edit(|s: &mut AppState| &mut s.yt_output_dir_edit)
        .on_blur(|s: &mut AppState, _| {
            s.config.ytdlp_output_dir = s.yt_output_dir_edit.text.trim().to_string();
            s.save_config();
            s.sync_yt_cmd_preview();
        })
        .on_submit(|s: &mut AppState, _| {
            s.config.ytdlp_output_dir = s.yt_output_dir_edit.text.trim().to_string();
            s.save_config();
            s.sync_yt_cmd_preview();
        })
        .build(k)
        .key("ytdlp-outdir-input");
    rows.push(
        col()
            .w_full()
            .px(12.0)
            .py(8.0)
            .gap(6.0)
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .center_y()
                    .child(text("Output folder").font(p.micro()).color(k.c.text_muted))
                    .child(
                        row()
                            .gap(4.0)
                            .center_y()
                            .children((!s.config.ytdlp_output_dir.trim().is_empty()).then(|| {
                                solid_btn(
                                    p,
                                    "ytdlp-outdir-clear",
                                    None,
                                    "Default",
                                    false,
                                    false,
                                    22.0,
                                    |s: &mut AppState| {
                                        s.config.ytdlp_output_dir.clear();
                                        s.yt_output_dir_edit = rune::TextEdit::new("");
                                        s.save_config();
                                    },
                                )
                            }))
                            .child(solid_btn(
                                p,
                                "ytdlp-outdir-browse",
                                Some(&ic::FOLDER),
                                "Browse…",
                                false,
                                false,
                                22.0,
                                |s: &mut AppState| s.pick_ytdlp_output_folder(),
                            ))
                            .child(tile_icon_btn(
                                p,
                                "ytdlp-outdir-open",
                                "Open output folder",
                                &ic::EXTERNAL_LINK,
                                22.0,
                                false,
                                false,
                                |s: &mut AppState| {
                                    let d = ytdlp::ytdlp_output_dir_with_override(
                                        s.yt_mode,
                                        s.config.override_root_opt(),
                                        Some(s.config.ytdlp_output_dir.as_str()),
                                    );
                                    if let Err(e) = cache::open_folder_sync(&d) {
                                        s.show_toast(e, true);
                                    }
                                },
                            )),
                    ),
            )
            .child(out_input),
    );

    settings_section(p, "ytdlp-defaults-card", "Defaults", rows)
}

fn media_extras_section(s: &AppState, p: Paint, overlays: &mut Vec<El>) -> El {
    let k = p.k;
    let sb_labels: Vec<&'static str> = YT_SPONSORBLOCK_PRESETS.iter().map(|(_, l)| *l).collect();
    let sb_sel = Select::new("ytdlp-sponsorblock", &sb_labels)
        .label("SponsorBlock")
        .appearance(SelectAppearance::Inline)
        .current(Some(config::yt_sponsorblock_label(&s.config.ytdlp_sponsorblock)))
        .open(s.is_overlay_open("ytdlp-sponsorblock"))
        .on_toggle(|s: &mut AppState| s.toggle_overlay("ytdlp-sponsorblock"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .on_choose(|s: &mut AppState, v, _| {
            s.config.ytdlp_sponsorblock = config::parse_yt_sponsorblock(v).to_string();
            s.save_config();
            s.sync_yt_cmd_preview();
            s.open_overlay = None;
        })
        .build(k, overlays);

    let mut rows = vec![
        switch_row(
            p,
            "ytdlp-no-playlist-row",
            Some(&ic::LINK),
            "Single video only",
            s.config.ytdlp_no_playlist,
            |s| {
                s.config.ytdlp_no_playlist = !s.config.ytdlp_no_playlist;
                s.save_config();
                s.sync_yt_cmd_preview();
            },
        ),
        switch_row(
            p,
            "ytdlp-mp4-compat-row",
            Some(&ic::FILM),
            "Prefer Premiere-friendly H.264 / AAC",
            s.config.ytdlp_prefer_mp4_compat,
            |s| {
                s.config.ytdlp_prefer_mp4_compat = !s.config.ytdlp_prefer_mp4_compat;
                s.save_config();
                s.sync_yt_cmd_preview();
            },
        ),
        switch_row(
            p,
            "ytdlp-meta-row",
            Some(&ic::INFO),
            "Embed title & artist metadata",
            s.config.ytdlp_embed_metadata,
            |s| {
                s.config.ytdlp_embed_metadata = !s.config.ytdlp_embed_metadata;
                s.save_config();
                s.sync_yt_cmd_preview();
            },
        ),
        switch_row(
            p,
            "ytdlp-thumb-row",
            Some(&ic::IMAGE),
            "Embed cover art / thumbnail",
            s.config.ytdlp_embed_thumbnail,
            |s| {
                s.config.ytdlp_embed_thumbnail = !s.config.ytdlp_embed_thumbnail;
                s.save_config();
                s.sync_yt_cmd_preview();
            },
        ),
        switch_row(
            p,
            "ytdlp-subs-row",
            Some(&ic::TYPE),
            "Save subtitles",
            s.config.ytdlp_write_subtitles,
            |s| {
                s.config.ytdlp_write_subtitles = !s.config.ytdlp_write_subtitles;
                s.save_config();
                s.sync_yt_cmd_preview();
            },
        ),
    ];

    if s.config.ytdlp_write_subtitles {
        let lang_input = TextInput::new(&s.yt_sub_langs_edit)
            .width(Some(100.0))
            .placeholder("en")
            .on_edit(|s: &mut AppState| &mut s.yt_sub_langs_edit)
            .on_blur(|s: &mut AppState, _| {
                s.config.ytdlp_sub_langs = s.yt_sub_langs_edit.text.trim().to_string();
                s.save_config();
                s.sync_yt_cmd_preview();
            })
            .on_submit(|s: &mut AppState, _| {
                s.config.ytdlp_sub_langs = s.yt_sub_langs_edit.text.trim().to_string();
                s.save_config();
                s.sync_yt_cmd_preview();
            })
            .build(k)
            .key("ytdlp-sub-langs-input");
        rows.push(setting_row(
            p,
            "ytdlp-sub-langs-row",
            Some(&ic::GLOBE),
            "Subtitle languages",
            lang_input,
        ));
    }

    rows.push(switch_row(
        p,
        "ytdlp-chapters-row",
        Some(&ic::LAYERS),
        "Split chapters into files",
        s.config.ytdlp_split_chapters,
        |s| {
            s.config.ytdlp_split_chapters = !s.config.ytdlp_split_chapters;
            s.save_config();
            s.sync_yt_cmd_preview();
        },
    ));
    rows.push(setting_row(
        p,
        "ytdlp-sb-row",
        Some(&ic::SHIELD),
        "SponsorBlock",
        sb_sel,
    ));

    settings_section(p, "ytdlp-media-card", "Media & Extras", rows)
}

fn connection_engine_section(s: &AppState, p: Paint, overlays: &mut Vec<El>) -> El {
    let k = p.k;

    let rl_labels: Vec<&'static str> = YT_RATE_LIMIT_PRESETS.iter().map(|(_, l)| *l).collect();
    let rl_sel = Select::new("ytdlp-rate-limit", &rl_labels)
        .label("Speed limit")
        .appearance(SelectAppearance::Inline)
        .current(Some(config::yt_rate_limit_label(&s.config.ytdlp_rate_limit)))
        .open(s.is_overlay_open("ytdlp-rate-limit"))
        .on_toggle(|s: &mut AppState| s.toggle_overlay("ytdlp-rate-limit"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .on_choose(|s: &mut AppState, v, _| {
            s.config.ytdlp_rate_limit = config::parse_yt_rate_limit(v).to_string();
            s.save_config();
            s.sync_yt_cmd_preview();
            s.open_overlay = None;
        })
        .build(k, overlays);

    let ret_labels: Vec<&'static str> = YT_RETRIES_PRESETS.iter().map(|(_, l)| *l).collect();
    let ret_sel = Select::new("ytdlp-retries", &ret_labels)
        .label("Retries")
        .appearance(SelectAppearance::Inline)
        .current(Some(config::yt_retries_label(s.config.ytdlp_retries)))
        .open(s.is_overlay_open("ytdlp-retries"))
        .on_toggle(|s: &mut AppState| s.toggle_overlay("ytdlp-retries"))
        .on_close(|s: &mut AppState| s.open_overlay = None)
        .on_choose(|s: &mut AppState, v, _| {
            s.config.ytdlp_retries = config::parse_yt_retries(v);
            s.save_config();
            s.sync_yt_cmd_preview();
            s.open_overlay = None;
        })
        .build(k, overlays);

    let proxy_input = TextInput::new(&s.yt_proxy_edit)
        .width(None)
        .placeholder("http://127.0.0.1:7890")
        .on_edit(|s: &mut AppState| &mut s.yt_proxy_edit)
        .on_blur(|s: &mut AppState, _| {
            s.config.ytdlp_proxy = s.yt_proxy_edit.text.trim().to_string();
            s.save_config();
            s.sync_yt_cmd_preview();
        })
        .on_submit(|s: &mut AppState, _| {
            s.config.ytdlp_proxy = s.yt_proxy_edit.text.trim().to_string();
            s.save_config();
            s.sync_yt_cmd_preview();
        })
        .build(k)
        .key("ytdlp-proxy-input");

    let extra_input = TextInput::new(&s.yt_extra_args_edit)
        .width(None)
        .placeholder("e.g. --sleep-interval 2")
        .on_edit(|s: &mut AppState| &mut s.yt_extra_args_edit)
        .on_blur(|s: &mut AppState, _| {
            s.config.ytdlp_extra_args = s.yt_extra_args_edit.text.trim().to_string();
            s.save_config();
            s.sync_yt_cmd_preview();
        })
        .on_submit(|s: &mut AppState, _| {
            s.config.ytdlp_extra_args = s.yt_extra_args_edit.text.trim().to_string();
            s.save_config();
            s.sync_yt_cmd_preview();
        })
        .build(k)
        .key("ytdlp-extra-args-input");

    let preview_cmd = ytdlp::build_preview_command(&s.config, s.yt_mode);
    let preview_copy = preview_cmd.clone();

    let deno_detected = ytdlp::detect_deno().is_some();

    let yt_btn = solid_btn(
        p,
        "ytdlp-sec-update-btn",
        Some(if s.yt_bin.is_some() { &ic::REFRESH_CW } else { &ic::DOWNLOAD }),
        if s.yt_bin.is_some() { "Update" } else { "Install" },
        s.yt_bin.is_none(),
        s.tool_update_dialog.as_ref().is_some_and(|d| d.busy),
        26.0,
        |s: &mut AppState| s.start_tool_update(ToolId::YtDlp),
    );

    settings_section(
        p,
        "ytdlp-engine-card",
        "Connection & Engine",
        [
            setting_row(
                p,
                "ytdlp-bin-row",
                Some(&ic::TERMINAL),
                if s.yt_bin.is_some() {
                    "yt-dlp installed"
                } else {
                    "yt-dlp missing"
                },
                yt_btn,
            ),
            switch_row_disabled(
                p,
                "ytdlp-deno-row",
                Some(&ic::CPU),
                "Use built-in Deno JS runtime",
                deno_detected && s.config.ytdlp_use_deno_js,
                !deno_detected,
                |s| {
                    if ytdlp::detect_deno().is_some() {
                        s.config.ytdlp_use_deno_js = !s.config.ytdlp_use_deno_js;
                        s.save_config();
                        s.sync_yt_cmd_preview();
                    }
                },
            ),
            switch_row(
                p,
                "ytdlp-ejs-row",
                Some(&ic::GLOBE),
                "Allow remote YouTube JS solver",
                s.config.ytdlp_remote_ejs,
                |s| {
                    s.config.ytdlp_remote_ejs = !s.config.ytdlp_remote_ejs;
                    s.save_config();
                    s.sync_yt_cmd_preview();
                },
            ),
            switch_row(
                p,
                "ytdlp-ipv4-row",
                Some(&ic::WIFI_OFF),
                "Force IPv4",
                s.config.ytdlp_force_ipv4,
                |s| {
                    s.config.ytdlp_force_ipv4 = !s.config.ytdlp_force_ipv4;
                    s.save_config();
                    s.sync_yt_cmd_preview();
                },
            ),
            setting_row(p, "ytdlp-rl-row", Some(&ic::SLIDERS_HORIZONTAL), "Speed limit", rl_sel),
            setting_row(p, "ytdlp-ret-row", Some(&ic::ROTATE_CW), "Retries", ret_sel),
            col()
                .w_full()
                .px(12.0)
                .py(8.0)
                .gap(4.0)
                .child(text("Proxy URL").font(p.micro()).color(k.c.text_muted))
                .child(proxy_input),
            col()
                .w_full()
                .px(12.0)
                .py(8.0)
                .gap(4.0)
                .child(text("Extra arguments").font(p.micro()).color(k.c.text_muted))
                .child(extra_input),
            col()
                .key("ytdlp-cmd-preview")
                .w_full()
                .px(12.0)
                .py(8.0)
                .gap(6.0)
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .center_y()
                        .child(text("Command preview").font(p.micro()).color(k.c.text_muted))
                        .child(tile_icon_btn(
                            p,
                            "ytdlp-preview-copy",
                            "Copy command",
                            &ic::COPY,
                            22.0,
                            false,
                            false,
                            move |s: &mut AppState| s.copy_to_clipboard(&preview_copy, "Command copied"),
                        )),
                )
                .child(
                    TextArea::new(&s.yt_cmd_preview_edit)
                        .width(None)
                        .auto_grow(2, 8)
                        .read_only(true)
                        .wrap_anywhere()
                        .label("Command preview")
                        .on_edit(|s: &mut AppState| &mut s.yt_cmd_preview_edit)
                        .build(k)
                        .key("ytdlp-cmd-preview-box"),
                ),
        ],
    )
}

fn paste_cookies_overlay(s: &AppState, p: Paint) -> El {
    let k = p.k;
    let editor = TextArea::new(&s.yt_paste_cookies_edit)
        .width(None)
        .auto_grow(8, 20)
        .return_inserts_newline(true)
        .placeholder("# Netscape HTTP Cookie File\n.youtube.com\tTRUE\t/\tTRUE\t...")
        .on_edit(|s: &mut AppState| &mut s.yt_paste_cookies_edit)
        .build(k)
        .key("ytdlp-paste-cookies-editor");

    let card = col()
        .key("ytdlp-paste-cookies-card")
        .w_full()
        .max_w(480.0)
        .padding(16.0)
        .gap(10.0)
        .radius(k.radius.lg)
        .fill(k.c.bg_deep)
        .border(p.hair, k.c.border_base)
        .hit()
        .on_press(|_: &mut AppState| {})
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(text("Paste cookies.txt").font(p.label()).color(k.c.text_base))
                .child(tile_icon_btn(
                    p,
                    "ytdlp-paste-cookies-close",
                    "Close",
                    &ic::X,
                    26.0,
                    false,
                    false,
                    |s: &mut AppState| {
                        s.yt_paste_cookies_open = false;
                        s.sync_webview(s.route == crate::state::Route::Browser);
                    },
                )),
        )
        .child(
            text("Saved locally on this computer (never uploaded anywhere).")
                .font(p.micro())
                .color(k.c.text_faint)
                .wrap(),
        )
        .child(el().w_full().scroll(ScrollSpec::default()).child(editor))
        .child(
            row()
                .w_full()
                .justify_end()
                .gap(6.0)
                .child(solid_btn(
                    p,
                    "ytdlp-paste-cookies-cancel",
                    None,
                    "Cancel",
                    false,
                    false,
                    28.0,
                    |s: &mut AppState| {
                        s.yt_paste_cookies_open = false;
                        s.sync_webview(s.route == crate::state::Route::Browser);
                    },
                ))
                .child(solid_btn(
                    p,
                    "ytdlp-paste-cookies-save",
                    Some(&ic::CHECK),
                    "Save cookies",
                    true,
                    false,
                    28.0,
                    |s: &mut AppState| s.save_pasted_ytdlp_cookies(),
                )),
        );

    modal_backdrop("ytdlp-paste-cookies", card, |s| {
        s.yt_paste_cookies_open = false;
        s.sync_webview(s.route == crate::state::Route::Browser);
    })
}
