use crate::browser::cookies::{self, BrowserFamily, TempCookieFile};
use crate::config::YtCookiesBrowser;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct BrowserProfileEntry {
    pub name: String,
    pub profile_dir: PathBuf,
    pub cookies_db: PathBuf,
    pub local_state: Option<PathBuf>,
    pub family: BrowserFamily,
    pub is_default: bool,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct CookieTestReport {
    pub ok: bool,
    pub summary: String,
    pub total_cookies: usize,
    pub youtube_cookies: usize,
    pub skipped_app_bound: usize,
    pub locked: bool,
    pub uses_fallback_export: bool,
}

pub enum PreparedCookies {
    None,
    /// Native `--cookies-from-browser <spec>` (used for explicit Gecko containers or fallback).
    FromBrowser(String),
    /// User-supplied static Netscape `cookies.txt`.
    StaticFile(PathBuf),
    /// Temporary RAII-managed Netscape `cookies.txt` safely exported from a fork/browser DB.
    TempFile {
        guard: TempCookieFile,
        summary: String,
    },
}

impl PreparedCookies {
    pub fn cli_args(&self) -> Vec<String> {
        match self {
            Self::None => Vec::new(),
            Self::FromBrowser(spec) => vec!["--cookies-from-browser".into(), spec.clone()],
            Self::StaticFile(p) => vec!["--cookies".into(), p.to_string_lossy().to_string()],
            Self::TempFile { guard, .. } => {
                vec!["--cookies".into(), guard.path().to_string_lossy().to_string()]
            }
        }
    }

    pub fn summary(&self) -> Option<&str> {
        match self {
            Self::TempFile { summary, .. } => Some(summary.as_str()),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
enum EnvRoot {
    LocalAppData,
    AppData,
    UserProfile,
}

struct BrowserPathSpec {
    env: EnvRoot,
    rel: &'static str,
    direct_profile: bool,
}

fn env_dir(env: EnvRoot) -> Option<PathBuf> {
    let key = match env {
        EnvRoot::LocalAppData => "LOCALAPPDATA",
        EnvRoot::AppData => "APPDATA",
        EnvRoot::UserProfile => "USERPROFILE",
    };
    std::env::var_os(key).map(PathBuf::from)
}

fn browser_path_specs(browser: YtCookiesBrowser) -> &'static [BrowserPathSpec] {
    use EnvRoot::*;
    match browser {
        // First-party
        YtCookiesBrowser::Chrome => &[
            BrowserPathSpec { env: LocalAppData, rel: r"Google\Chrome\User Data", direct_profile: false },
            BrowserPathSpec { env: LocalAppData, rel: r"Google\Chrome Beta\User Data", direct_profile: false },
            BrowserPathSpec { env: LocalAppData, rel: r"Google\Chrome SxS\User Data", direct_profile: false },
        ],
        YtCookiesBrowser::Firefox => &[
            BrowserPathSpec { env: AppData, rel: r"Mozilla\Firefox", direct_profile: false },
        ],
        YtCookiesBrowser::Brave => &[
            BrowserPathSpec { env: LocalAppData, rel: r"BraveSoftware\Brave-Browser\User Data", direct_profile: false },
            BrowserPathSpec { env: LocalAppData, rel: r"BraveSoftware\Brave-Browser-Beta\User Data", direct_profile: false },
            BrowserPathSpec { env: LocalAppData, rel: r"BraveSoftware\Brave-Browser-Nightly\User Data", direct_profile: false },
        ],
        YtCookiesBrowser::Edge => &[
            BrowserPathSpec { env: LocalAppData, rel: r"Microsoft\Edge\User Data", direct_profile: false },
            BrowserPathSpec { env: LocalAppData, rel: r"Microsoft\Edge Beta\User Data", direct_profile: false },
            BrowserPathSpec { env: LocalAppData, rel: r"Microsoft\Edge SxS\User Data", direct_profile: false },
        ],
        YtCookiesBrowser::Opera => &[
            BrowserPathSpec { env: AppData, rel: r"Opera Software\Opera Stable", direct_profile: true },
        ],
        // Firefox forks
        YtCookiesBrowser::Waterfox => &[
            BrowserPathSpec { env: AppData, rel: r"Waterfox", direct_profile: false },
        ],
        YtCookiesBrowser::LibreWolf => &[
            BrowserPathSpec { env: AppData, rel: r"librewolf", direct_profile: false },
            BrowserPathSpec { env: AppData, rel: r"LibreWolf", direct_profile: false },
        ],
        YtCookiesBrowser::Floorp => &[
            BrowserPathSpec { env: AppData, rel: r"Floorp", direct_profile: false },
        ],
        YtCookiesBrowser::Zen => &[
            BrowserPathSpec { env: AppData, rel: r"zen", direct_profile: false },
        ],
        YtCookiesBrowser::Mullvad => &[
            BrowserPathSpec { env: AppData, rel: r"Mullvad Browser", direct_profile: false },
        ],
        YtCookiesBrowser::Tor => &[
            BrowserPathSpec { env: AppData, rel: r"Tor Browser\Browser\TorBrowser\Data\Browser", direct_profile: false },
            BrowserPathSpec { env: UserProfile, rel: r"Desktop\Tor Browser\Browser\TorBrowser\Data\Browser", direct_profile: false },
        ],
        YtCookiesBrowser::PaleMoon => &[
            BrowserPathSpec { env: AppData, rel: r"Moonchild Productions\Pale Moon", direct_profile: false },
        ],
        YtCookiesBrowser::Basilisk => &[
            BrowserPathSpec { env: AppData, rel: r"Moonchild Productions\Basilisk", direct_profile: false },
        ],
        YtCookiesBrowser::Mercury => &[
            BrowserPathSpec { env: AppData, rel: r"mercury", direct_profile: false },
        ],
        // Chromium forks
        YtCookiesBrowser::Vivaldi => &[
            BrowserPathSpec { env: LocalAppData, rel: r"Vivaldi\User Data", direct_profile: false },
            BrowserPathSpec { env: LocalAppData, rel: r"Vivaldi Snapshot\User Data", direct_profile: false },
        ],
        YtCookiesBrowser::OperaGx => &[
            BrowserPathSpec { env: AppData, rel: r"Opera Software\Opera GX Stable", direct_profile: true },
        ],
        YtCookiesBrowser::Arc => &[
            BrowserPathSpec { env: LocalAppData, rel: r"Packages\TheBrowserCompany.Arc_ttt1ap7aakyb4\LocalCache\Local\Arc\User Data", direct_profile: false },
            BrowserPathSpec { env: LocalAppData, rel: r"Arc\User Data", direct_profile: false },
        ],
        YtCookiesBrowser::Dia => &[
            BrowserPathSpec { env: LocalAppData, rel: r"Dia\User Data", direct_profile: false },
        ],
        YtCookiesBrowser::Comet => &[
            BrowserPathSpec { env: LocalAppData, rel: r"Perplexity\Comet\User Data", direct_profile: false },
        ],
        YtCookiesBrowser::Cromite => &[
            BrowserPathSpec { env: LocalAppData, rel: r"Cromite\User Data", direct_profile: false },
            BrowserPathSpec { env: LocalAppData, rel: r"uazo\cromite\User Data", direct_profile: false },
        ],
        YtCookiesBrowser::Thorium => &[
            BrowserPathSpec { env: LocalAppData, rel: r"Thorium\User Data", direct_profile: false },
        ],
        YtCookiesBrowser::UngoogledChromium => &[
            BrowserPathSpec { env: LocalAppData, rel: r"Ungoogled Chromium\User Data", direct_profile: false },
        ],
        YtCookiesBrowser::Supermium => &[
            BrowserPathSpec { env: LocalAppData, rel: r"Supermium\User Data", direct_profile: false },
        ],
        YtCookiesBrowser::Helium => &[
            BrowserPathSpec { env: LocalAppData, rel: r"imput\Helium\User Data", direct_profile: false },
            BrowserPathSpec { env: LocalAppData, rel: r"Helium\User Data", direct_profile: false },
        ],
        YtCookiesBrowser::Chromium => &[
            BrowserPathSpec { env: LocalAppData, rel: r"Chromium\User Data", direct_profile: false },
        ],
        YtCookiesBrowser::Yandex => &[
            BrowserPathSpec { env: LocalAppData, rel: r"Yandex\YandexBrowser\User Data", direct_profile: false },
        ],
        YtCookiesBrowser::None | YtCookiesBrowser::CookiesFile | YtCookiesBrowser::CustomProfile => &[],
    }
}

pub fn ytdlp_native_browser_name(browser: YtCookiesBrowser) -> Option<&'static str> {
    match browser {
        YtCookiesBrowser::Chrome => Some("chrome"),
        YtCookiesBrowser::Edge => Some("edge"),
        YtCookiesBrowser::Firefox => Some("firefox"),
        YtCookiesBrowser::Brave => Some("brave"),
        YtCookiesBrowser::Opera => Some("opera"),
        YtCookiesBrowser::Vivaldi => Some("vivaldi"),
        YtCookiesBrowser::Chromium => Some("chromium"),
        b if b.is_gecko() => Some("firefox"),
        b if b.is_chromium() => Some("chromium"),
        _ => None,
    }
}

pub fn find_chromium_cookies_db(profile_dir: &Path) -> Option<PathBuf> {
    let net = profile_dir.join("Network").join("Cookies");
    if net.is_file() {
        return Some(net);
    }
    let legacy = profile_dir.join("Cookies");
    if legacy.is_file() {
        return Some(legacy);
    }
    None
}

/// Parses Mozilla `installs.ini` / `profiles.ini` to locate the real active default profile path
/// (ignores `BackgroundTasksProfiles` and profiles without `cookies.sqlite`).
pub fn parse_mozilla_default_profiles(root: &Path) -> Vec<PathBuf> {
    let mut defaults = Vec::new();
    let parse_ini_path = |raw: &str, is_rel: bool| -> PathBuf {
        let normalized = raw.trim().replace('/', std::path::MAIN_SEPARATOR_STR);
        if is_rel {
            root.join(normalized)
        } else {
            PathBuf::from(normalized)
        }
    };

    // 1. `installs.ini` is the authoritative active profile mapping on modern Gecko forks (Waterfox, Firefox, Floorp, Zen).
    let installs_ini = root.join("installs.ini");
    if let Ok(raw) = std::fs::read_to_string(&installs_ini) {
        for line in raw.lines() {
            let t = line.trim();
            if let Some(rest) = t.strip_prefix("Default=") {
                let p = parse_ini_path(rest, true);
                if p.join("cookies.sqlite").is_file() && !defaults.contains(&p) {
                    defaults.push(p);
                }
            }
        }
    }

    // 2. `profiles.ini`: `[Install*]` sections first, then `[Profile*]` sections with `Default=1`.
    let profiles_ini = root.join("profiles.ini");
    if let Ok(raw) = std::fs::read_to_string(&profiles_ini) {
        let mut section = String::new();
        let mut cur_path: Option<String> = None;
        let mut cur_rel = true;
        let mut cur_def = false;
        let mut profile_defaults = Vec::new();
        let flush = |sec: &str,
                     path: &mut Option<String>,
                     rel: bool,
                     def: bool,
                     inst_defs: &mut Vec<PathBuf>,
                     prof_defs: &mut Vec<PathBuf>| {
            if let Some(pv) = path.take() {
                if sec.starts_with("[Install") {
                    let p = parse_ini_path(&pv, true);
                    if p.join("cookies.sqlite").is_file() && !inst_defs.contains(&p) {
                        inst_defs.push(p);
                    }
                } else if sec.starts_with("[Profile") && def {
                    let p = parse_ini_path(&pv, rel);
                    if p.join("cookies.sqlite").is_file() && !prof_defs.contains(&p) {
                        prof_defs.push(p);
                    }
                }
            }
        };

        for line in raw.lines() {
            let t = line.trim();
            if t.is_empty() || t.starts_with(';') || t.starts_with('#') {
                continue;
            }
            if t.starts_with('[') && t.ends_with(']') {
                flush(&section, &mut cur_path, cur_rel, cur_def, &mut defaults, &mut profile_defaults);
                section = t.to_string();
                cur_rel = true;
                cur_def = false;
                continue;
            }
            if let Some((k, v)) = t.split_once('=') {
                let k = k.trim();
                let v = v.trim();
                if section.starts_with("[Install") && k.eq_ignore_ascii_case("Default") {
                    cur_path = Some(v.to_string());
                } else if section.starts_with("[Profile") {
                    if k.eq_ignore_ascii_case("Path") {
                        cur_path = Some(v.to_string());
                    } else if k.eq_ignore_ascii_case("IsRelative") {
                        cur_rel = v != "0";
                    } else if k.eq_ignore_ascii_case("Default") {
                        cur_def = v == "1";
                    }
                }
            }
        }
        flush(&section, &mut cur_path, cur_rel, cur_def, &mut defaults, &mut profile_defaults);
        for p in profile_defaults {
            if !defaults.contains(&p) {
                defaults.push(p);
            }
        }
    }

    defaults
}

fn friendly_gecko_profile_name(dir: &Path) -> String {
    let raw = dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("default");
    raw.split_once('.')
        .map(|(_, rest)| rest.to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| raw.to_string())
}

pub fn discover_profiles_in_gecko_root(root: &Path) -> Vec<BrowserProfileEntry> {
    let mut out: Vec<BrowserProfileEntry> = Vec::new();
    let defaults = parse_mozilla_default_profiles(root);

    let mut push = |dir: PathBuf| {
        let db = dir.join("cookies.sqlite");
        if !db.is_file() {
            return;
        }
        if out.iter().any(|e| e.cookies_db == db) {
            return;
        }
        let dir_lower = dir.to_string_lossy().to_ascii_lowercase();
        if dir_lower.contains("backgroundtask") {
            return;
        }
        let is_default = defaults.iter().any(|d| d == &dir)
            || dir
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.to_ascii_lowercase().contains("default-release"))
                .unwrap_or(false);
        let name = friendly_gecko_profile_name(&dir);
        out.push(BrowserProfileEntry {
            name,
            profile_dir: dir,
            cookies_db: db,
            local_state: None,
            family: BrowserFamily::Gecko,
            is_default,
        });
    };

    for d in &defaults {
        push(d.clone());
    }
    if root.join("cookies.sqlite").is_file() {
        push(root.to_path_buf());
    }
    let profiles_dir = root.join("Profiles");
    if profiles_dir.is_dir() {
        if let Ok(rd) = std::fs::read_dir(&profiles_dir) {
            for ent in rd.flatten() {
                let p = ent.path();
                if p.is_dir() {
                    push(p);
                }
            }
        }
    }
    if let Ok(rd) = std::fs::read_dir(root) {
        for ent in rd.flatten() {
            let p = ent.path();
            if p.is_dir() && p != profiles_dir {
                push(p);
            }
        }
    }

    out.sort_by(|a, b| {
        let mt = |p: &Path| {
            std::fs::metadata(p)
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH)
        };
        b.is_default
            .cmp(&a.is_default)
            .then_with(|| mt(&b.cookies_db).cmp(&mt(&a.cookies_db)))
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

pub fn discover_profiles_in_chromium_root(root: &Path, direct_profile: bool) -> Vec<BrowserProfileEntry> {
    let mut out = Vec::new();
    let local_state = {
        let ls = root.join("Local State");
        ls.is_file().then_some(ls)
    };
    let parent_ls = local_state.clone().or_else(|| {
        let p = root.parent()?.join("Local State");
        p.is_file().then_some(p)
    });

    if direct_profile {
        if let Some(db) = find_chromium_cookies_db(root) {
            out.push(BrowserProfileEntry {
                name: "Default".into(),
                profile_dir: root.to_path_buf(),
                cookies_db: db,
                local_state: parent_ls,
                family: BrowserFamily::Chromium,
                is_default: true,
            });
            return out;
        }
    }

    if let Some(db) = find_chromium_cookies_db(root) {
        out.push(BrowserProfileEntry {
            name: root
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("Default")
                .to_string(),
            profile_dir: root.to_path_buf(),
            cookies_db: db,
            local_state: parent_ls.clone(),
            family: BrowserFamily::Chromium,
            is_default: true,
        });
    }

    let default_dir = root.join("Default");
    if let Some(db) = find_chromium_cookies_db(&default_dir) {
        if !out.iter().any(|e| e.cookies_db == db) {
            out.push(BrowserProfileEntry {
                name: "Default".into(),
                profile_dir: default_dir,
                cookies_db: db,
                local_state: local_state.clone(),
                family: BrowserFamily::Chromium,
                is_default: true,
            });
        }
    }

    if let Ok(rd) = std::fs::read_dir(root) {
        let mut extras = Vec::new();
        for ent in rd.flatten() {
            let p = ent.path();
            if !p.is_dir() {
                continue;
            }
            let name = ent.file_name().to_string_lossy().to_string();
            if name.starts_with("Profile ") || name == "Guest Profile" {
                if let Some(db) = find_chromium_cookies_db(&p) {
                    if !out.iter().any(|e| e.cookies_db == db) {
                        extras.push(BrowserProfileEntry {
                            name,
                            profile_dir: p,
                            cookies_db: db,
                            local_state: local_state.clone(),
                            family: BrowserFamily::Chromium,
                            is_default: false,
                        });
                    }
                }
            }
        }
        extras.sort_by(|a, b| a.name.cmp(&b.name));
        out.extend(extras);
    }

    out
}

pub fn discover_browser_profiles(browser: YtCookiesBrowser, custom_dir: Option<&str>) -> Vec<BrowserProfileEntry> {
    if browser == YtCookiesBrowser::CustomProfile {
        let Some(raw) = custom_dir.map(str::trim).filter(|s| !s.is_empty()) else {
            return Vec::new();
        };
        return discover_custom_folder_profiles(Path::new(raw));
    }

    let mut out = Vec::new();
    for spec in browser_path_specs(browser) {
        let Some(base) = env_dir(spec.env) else { continue };
        let root = base.join(spec.rel);
        if !root.is_dir() {
            continue;
        }
        let entries = if browser.is_gecko() {
            discover_profiles_in_gecko_root(&root)
        } else {
            discover_profiles_in_chromium_root(&root, spec.direct_profile)
        };
        for e in entries {
            if !out.iter().any(|x: &BrowserProfileEntry| x.cookies_db == e.cookies_db) {
                out.push(e);
            }
        }
    }
    out
}

pub fn discover_custom_folder_profiles(dir: &Path) -> Vec<BrowserProfileEntry> {
    if !dir.is_dir() {
        return Vec::new();
    }
    let gecko = discover_profiles_in_gecko_root(dir);
    if !gecko.is_empty() {
        return gecko;
    }
    discover_profiles_in_chromium_root(dir, true)
}

pub fn detect_installed_browsers() -> Vec<YtCookiesBrowser> {
    let mut found = Vec::new();
    for b in YtCookiesBrowser::ALL {
        if matches!(
            b,
            YtCookiesBrowser::None | YtCookiesBrowser::CookiesFile | YtCookiesBrowser::CustomProfile
        ) {
            continue;
        }
        if !discover_browser_profiles(b, None).is_empty() {
            found.push(b);
        }
    }
    found
}

pub fn pick_profile(
    browser: YtCookiesBrowser,
    profile_hint: &str,
) -> Result<BrowserProfileEntry, String> {
    let hint = profile_hint.trim();
    if browser == YtCookiesBrowser::CustomProfile {
        if hint.is_empty() {
            return Err("Pick a custom browser profile folder in Settings → yt-dlp.".into());
        }
        let list = discover_custom_folder_profiles(Path::new(hint));
        return list.into_iter().next().ok_or_else(|| {
            "No cookies.sqlite or Cookies database found in that folder.".into()
        });
    }

    let profiles = discover_browser_profiles(browser, None);
    if profiles.is_empty() {
        return Err(format!(
            "{} profile not found. Open {} once or choose another browser in Settings → yt-dlp.",
            browser.label(),
            browser.label()
        ));
    }

    if !hint.is_empty() {
        // Exact path match
        let hint_path = Path::new(hint);
        if hint_path.is_dir() {
            let direct = if browser.is_gecko() {
                discover_profiles_in_gecko_root(hint_path)
            } else {
                discover_profiles_in_chromium_root(hint_path, true)
            };
            if let Some(p) = direct.into_iter().next() {
                return Ok(p);
            }
        }
        // Name match (case-insensitive)
        if let Some(p) = profiles.iter().find(|p| {
            p.name.eq_ignore_ascii_case(hint)
                || p.profile_dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.eq_ignore_ascii_case(hint))
                    .unwrap_or(false)
        }) {
            return Ok(p.clone());
        }
    }

    Ok(profiles.into_iter().next().unwrap())
}

/// Validates and summarizes the selected cookie configuration without ever printing cookie values.
pub fn test_cookie_config(
    browser: YtCookiesBrowser,
    profile_hint: &str,
    cookies_file: &str,
    container: &str,
) -> CookieTestReport {
    match browser {
        YtCookiesBrowser::None => CookieTestReport {
            ok: false,
            summary: "Cookies are turned off.".into(),
            total_cookies: 0,
            youtube_cookies: 0,
            skipped_app_bound: 0,
            locked: false,
            uses_fallback_export: false,
        },
        YtCookiesBrowser::CookiesFile => {
            let path = Path::new(cookies_file.trim());
            if cookies_file.trim().is_empty() {
                return CookieTestReport {
                    ok: false,
                    summary: "No cookies.txt file selected.".into(),
                    total_cookies: 0,
                    youtube_cookies: 0,
                    skipped_app_bound: 0,
                    locked: false,
                    uses_fallback_export: false,
                };
            }
            match cookies::import_from_netscape_file(path) {
                Ok(res) if !res.cookies.is_empty() => {
                    let st = cookies::youtube_cookie_stats(&res.cookies);
                    if st.youtube_total == 0 {
                        let g_note = if st.google_total > 0 {
                            format!(" (only {} Google.com cookies found)", st.google_total)
                        } else {
                            String::new()
                        };
                        CookieTestReport {
                            ok: false,
                            summary: format!(
                                "No youtube.com cookies in this file{g_note}. Export cookies while signed in on youtube.com."
                            ),
                            total_cookies: res.cookies.len(),
                            youtube_cookies: 0,
                            skipped_app_bound: 0,
                            locked: false,
                            uses_fallback_export: false,
                        }
                    } else if st.youtube_auth == 0 {
                        CookieTestReport {
                            ok: false,
                            summary: format!(
                                "Found {} youtube.com cookies, but not signed in. Re-export while logged into YouTube.",
                                st.youtube_total
                            ),
                            total_cookies: res.cookies.len(),
                            youtube_cookies: st.youtube_total,
                            skipped_app_bound: 0,
                            locked: false,
                            uses_fallback_export: false,
                        }
                    } else {
                        CookieTestReport {
                            ok: true,
                            summary: format!(
                                "Ready · {} YouTube cookies (signed in, {} total)",
                                st.youtube_total,
                                res.cookies.len()
                            ),
                            total_cookies: res.cookies.len(),
                            youtube_cookies: st.youtube_total,
                            skipped_app_bound: 0,
                            locked: false,
                            uses_fallback_export: false,
                        }
                    }
                }
                Ok(_) => CookieTestReport {
                    ok: false,
                    summary: "File found, but no valid Netscape cookies were parsed.".into(),
                    total_cookies: 0,
                    youtube_cookies: 0,
                    skipped_app_bound: 0,
                    locked: false,
                    uses_fallback_export: false,
                },
                Err(e) => CookieTestReport {
                    ok: false,
                    summary: e,
                    total_cookies: 0,
                    youtube_cookies: 0,
                    skipped_app_bound: 0,
                    locked: false,
                    uses_fallback_export: false,
                },
            }
        }
        b => {
            let profile = match pick_profile(b, profile_hint) {
                Ok(p) => p,
                Err(e) => {
                    return CookieTestReport {
                        ok: false,
                        summary: e,
                        total_cookies: 0,
                        youtube_cookies: 0,
                        skipped_app_bound: 0,
                        locked: false,
                        uses_fallback_export: false,
                    };
                }
            };
            let _fam_label = if profile.family == BrowserFamily::Gecko {
                "Firefox-style"
            } else {
                "Chromium-style"
            };
            let cont_note = if !container.trim().is_empty() && profile.family == BrowserFamily::Gecko {
                format!(" · container \"{}\"", container.trim())
            } else {
                String::new()
            };
            match cookies::read_cookies_at(
                &profile.cookies_db,
                profile.family,
                profile.local_state.as_deref(),
                &format!("{} ({})", b.label(), profile.name),
            ) {
                Ok(res) => {
                    let total = res.cookies.len();
                    let st = cookies::youtube_cookie_stats(&res.cookies);
                    if profile.family == BrowserFamily::Chromium
                        && res.skipped_app_bound > 0
                        && st.youtube_total == 0
                    {
                        CookieTestReport {
                            ok: false,
                            summary: format!(
                                "{} ({}) blocks external reading with Windows v20 App-Bound Encryption ({} cookies skipped). Use Firefox/Waterfox or cookies.txt.",
                                b.label(),
                                profile.name,
                                res.skipped_app_bound
                            ),
                            total_cookies: total,
                            youtube_cookies: 0,
                            skipped_app_bound: res.skipped_app_bound,
                            locked: false,
                            uses_fallback_export: false,
                        }
                    } else if total == 0 {
                        CookieTestReport {
                            ok: false,
                            summary: format!(
                                "{} ({}) has 0 readable cookies{}. Sign in to YouTube first or try cookies.txt.",
                                b.label(),
                                profile.name,
                                if res.skipped_app_bound > 0 {
                                    " (v20 encryption blocked them)"
                                } else {
                                    ""
                                }
                            ),
                            total_cookies: 0,
                            youtube_cookies: 0,
                            skipped_app_bound: res.skipped_app_bound,
                            locked: false,
                            uses_fallback_export: false,
                        }
                    } else if st.youtube_total == 0 {
                        let g_note = if st.google_total > 0 {
                            format!(" (only {} Google.com cookies found)", st.google_total)
                        } else {
                            String::new()
                        };
                        CookieTestReport {
                            ok: false,
                            summary: format!(
                                "No youtube.com cookies in {} ({}){g_note}. Open youtube.com in {}, sign in, and test again.",
                                b.label(),
                                profile.name,
                                b.label()
                            ),
                            total_cookies: total,
                            youtube_cookies: 0,
                            skipped_app_bound: res.skipped_app_bound,
                            locked: false,
                            uses_fallback_export: false,
                        }
                    } else if st.youtube_auth == 0 {
                        CookieTestReport {
                            ok: false,
                            summary: format!(
                                "Found {} youtube.com cookies in {} ({}), but not signed in. Open youtube.com in {}, sign in, and test again.",
                                st.youtube_total,
                                b.label(),
                                profile.name,
                                b.label()
                            ),
                            total_cookies: total,
                            youtube_cookies: st.youtube_total,
                            skipped_app_bound: res.skipped_app_bound,
                            locked: false,
                            uses_fallback_export: false,
                        }
                    } else {
                        let v20_note = if res.skipped_app_bound > 0 {
                            format!(" · {} v20 skipped", res.skipped_app_bound)
                        } else {
                            String::new()
                        };
                        CookieTestReport {
                            ok: true,
                            summary: format!(
                                "Ready · {} YouTube cookies (signed in) · {} ({}{cont_note}{v20_note})",
                                st.youtube_total,
                                b.label(),
                                profile.name
                            ),
                            total_cookies: total,
                            youtube_cookies: st.youtube_total,
                            skipped_app_bound: res.skipped_app_bound,
                            locked: false,
                            uses_fallback_export: true,
                        }
                    }
                }
                Err(e) => {
                    let locked = e.to_ascii_lowercase().contains("locked");
                    CookieTestReport {
                        ok: false,
                        summary: format!("{e}. Close {} or use Firefox/Waterfox.", b.label()),
                        total_cookies: 0,
                        youtube_cookies: 0,
                        skipped_app_bound: 0,
                        locked,
                        uses_fallback_export: false,
                    }
                }
            }
        }
    }
}

/// Resolves cookies for an actual `yt-dlp` run.
/// For Firefox & ALL Firefox forks (Waterfox, LibreWolf, Floorp, Zen, Pale Moon, etc.) and Chromium forks,
/// reads the cookie database safely (handling `-wal`/`-shm` and open Gecko browsers) and writes an RAII temp
/// Netscape `cookies.txt` that is deleted immediately when the run ends.
pub fn prepare_cookies_for_ytdlp(
    browser: YtCookiesBrowser,
    profile_hint: &str,
    cookies_file: &str,
    container: &str,
) -> Result<PreparedCookies, String> {
    match browser {
        YtCookiesBrowser::None => Ok(PreparedCookies::None),
        YtCookiesBrowser::CookiesFile => {
            let trimmed = cookies_file.trim();
            if trimmed.is_empty() {
                return Err("No cookies.txt file selected. Pick one in Settings → yt-dlp.".into());
            }
            let path = PathBuf::from(trimmed);
            if !path.is_file() {
                return Err("Selected cookies.txt file was not found.".into());
            }
            Ok(PreparedCookies::StaticFile(path))
        }
        b => {
            let profile = pick_profile(b, profile_hint)?;

            // When a Gecko Multi-Account Container is explicitly requested, let yt-dlp filter it natively.
            if profile.family == BrowserFamily::Gecko && !container.trim().is_empty() {
                return Ok(PreparedCookies::FromBrowser(format!(
                    "firefox:{}::{}",
                    profile.profile_dir.display(),
                    container.trim()
                )));
            }

            // Primary path: our safe pure-Rust snapshot reader -> RAII temp Netscape cookies.txt.
            // Makes Waterfox, LibreWolf, Floorp, Zen, Pale Moon, Basilisk, Arc, Comet, Cromite, Helium, etc. work cleanly!
            match cookies::read_cookies_at(
                &profile.cookies_db,
                profile.family,
                profile.local_state.as_deref(),
                &format!("{} ({})", b.label(), profile.name),
            ) {
                Ok(res) if !res.cookies.is_empty() => {
                    let st = cookies::youtube_cookie_stats(&res.cookies);
                    if profile.family == BrowserFamily::Chromium
                        && res.skipped_app_bound > 0
                        && st.youtube_total == 0
                    {
                        return Err(format!(
                            "{} uses Windows App-Bound Encryption (v20), blocking external cookie reads ({} skipped). Switch to Firefox/Waterfox or import cookies.txt in Settings → yt-dlp.",
                            b.label(),
                            res.skipped_app_bound
                        ));
                    }
                    let guard = TempCookieFile::write(&res.cookies)?;
                    let v20_note = if res.skipped_app_bound > 0 {
                        format!(", {} v20 skipped", res.skipped_app_bound)
                    } else {
                        String::new()
                    };
                    let warn_note = if st.youtube_total == 0 {
                        format!(" WARNING: no youtube.com cookies found (only {} google.com). Open youtube.com in {} and sign in.", st.google_total, b.label())
                    } else if st.youtube_auth == 0 {
                        format!(" WARNING: youtube.com cookies found, but not signed in. Sign in on youtube.com in {}.", b.label())
                    } else {
                        String::new()
                    };
                    let summary = format!(
                        "Loaded {} cookies ({} youtube.com, {} google.com{v20_note}) from {} ({}){warn_note}",
                        res.cookies.len(),
                        st.youtube_total,
                        st.google_total,
                        b.label(),
                        profile.name
                    );
                    Ok(PreparedCookies::TempFile { guard, summary })
                }
                Ok(res) if res.skipped_app_bound > 0 => Err(format!(
                    "{} blocks external cookie reads with Windows App-Bound Encryption (v20). Switch to Firefox/Waterfox or use a cookies.txt file in Settings → yt-dlp.",
                    b.label()
                )),
                Ok(_) => {
                    // Empty snapshot; try yt-dlp's native flag as fallback.
                    if let Some(native) = ytdlp_native_browser_name(b) {
                        let target = if profile.family == BrowserFamily::Gecko {
                            profile.profile_dir.clone()
                        } else {
                            profile
                                .profile_dir
                                .parent()
                                .filter(|_| {
                                    profile
                                        .profile_dir
                                        .file_name()
                                        .and_then(|n| n.to_str())
                                        .map(|n| n == "Default" || n.starts_with("Profile "))
                                        .unwrap_or(false)
                                })
                                .map(Path::to_path_buf)
                                .unwrap_or_else(|| profile.profile_dir.clone())
                        };
                        Ok(PreparedCookies::FromBrowser(format!(
                            "{native}:{}",
                            target.display()
                        )))
                    } else {
                        Err(format!("{} has no readable cookies.", b.label()))
                    }
                }
                Err(e) => {
                    if e.to_ascii_lowercase().contains("locked") {
                        Err(format!(
                            "{} cookie database is locked. Close {} first, or switch to Firefox/Waterfox in Settings → yt-dlp.",
                            b.label(),
                            b.label()
                        ))
                    } else if let Some(native) = ytdlp_native_browser_name(b) {
                        Ok(PreparedCookies::FromBrowser(format!(
                            "{native}:{}",
                            profile.profile_dir.display()
                        )))
                    } else {
                        Err(e)
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_catalog_has_first_party_and_at_least_12_more_forks() {
        assert_eq!(YtCookiesBrowser::FIRST_PARTY.len(), 5);
        assert!(YtCookiesBrowser::FIRST_PARTY.contains(&YtCookiesBrowser::Chrome));
        assert!(YtCookiesBrowser::FIRST_PARTY.contains(&YtCookiesBrowser::Firefox));
        assert!(YtCookiesBrowser::FIRST_PARTY.contains(&YtCookiesBrowser::Brave));
        assert!(YtCookiesBrowser::FIRST_PARTY.contains(&YtCookiesBrowser::Edge));

        let extra = YtCookiesBrowser::FIRST_PARTY.len() - 4
            + YtCookiesBrowser::FIREFOX_FORKS.len()
            + YtCookiesBrowser::CHROMIUM_FORKS.len();
        assert!(extra >= 12, "expected >=12 additional browsers, got {extra}");
        assert!(YtCookiesBrowser::FIREFOX_FORKS.contains(&YtCookiesBrowser::Waterfox));
    }

    #[test]
    fn parses_waterfox_installs_ini_and_ignores_background_tasks() {
        let dir = std::env::temp_dir().join(format!("pps_wf_ini_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let p_old = dir.join("Profiles").join("abc.68-edition-default");
        let p_real = dir.join("Profiles").join("xyz.default-release");
        let p_bg = dir.join("Profiles").join("bg.BrowserWorksBackgroundTask-1");
        std::fs::create_dir_all(&p_old).unwrap();
        std::fs::create_dir_all(&p_real).unwrap();
        std::fs::create_dir_all(&p_bg).unwrap();
        std::fs::write(p_real.join("cookies.sqlite"), b"stub").unwrap();
        std::fs::write(p_bg.join("cookies.sqlite"), b"stub").unwrap();
        std::fs::write(
            dir.join("profiles.ini"),
            "[Profile1]\nName=68-edition-default\nIsRelative=1\nPath=Profiles/abc.68-edition-default\nDefault=1\n\n\
[Profile0]\nName=default-release\nIsRelative=1\nPath=Profiles/xyz.default-release\n\n\
[Install6F940AC]\nDefault=Profiles/xyz.default-release\nLocked=1\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("installs.ini"),
            "[6F940AC]\nDefault=Profiles/xyz.default-release\nLocked=1\n",
        )
        .unwrap();

        let profiles = discover_profiles_in_gecko_root(&dir);
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].name, "default-release");
        assert!(profiles[0].is_default);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn temp_cookie_file_is_removed_on_drop() {
        let p = {
            let guard = TempCookieFile::write(&[]).unwrap();
            let path = guard.path().to_path_buf();
            assert!(path.is_file());
            path
        };
        assert!(!p.exists());
    }
}
