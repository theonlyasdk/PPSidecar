use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserFamily {
    Chromium,
    Gecko,
}

#[derive(Debug, Clone)]
pub struct DetectedBrowser {
    pub id: String,
    pub label: String,
    pub family: BrowserFamily,
    pub cookies_db: PathBuf,
    pub local_state: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct ImportedCookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    /// Unix epoch seconds, or `None` for session cookies.
    pub expires_unix: Option<f64>,
    pub is_secure: bool,
    pub is_http_only: bool,
    /// 0 = None, 1 = Lax, 2 = Strict
    pub same_site: i32,
}

#[derive(Debug, Clone)]
pub struct CookieImportResult {
    pub browser_label: String,
    pub cookies: Vec<ImportedCookie>,
    pub skipped_app_bound: usize,
    pub skipped_other: usize,
}

#[allow(dead_code)]
fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u8;
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b' ' | b'\t' | b'\r' | b'\n' => continue,
            _ => return None,
        };
        buf = (buf << 6) | (val as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::ffi::{CStr, CString, c_char, c_int, c_void};
    use std::path::Path;

    // ------------------------------------------------------------------
    // Browser catalog (mainstream + first-party forks on Windows)
    // ------------------------------------------------------------------

    #[derive(Clone, Copy)]
    enum BaseEnv {
        LocalAppData,
        AppData,
        UserProfile,
    }

    struct ChromiumSpec {
        name: &'static str,
        env: BaseEnv,
        rel: &'static str,
        /// Opera-like browsers store Cookies directly inside the root data folder.
        direct_profile: bool,
    }

    struct GeckoSpec {
        name: &'static str,
        env: BaseEnv,
        rel: &'static str,
    }

    const CHROMIUM_SPECS: &[ChromiumSpec] = &[
        // Google Chrome family
        ChromiumSpec { name: "Google Chrome", env: BaseEnv::LocalAppData, rel: r"Google\Chrome\User Data", direct_profile: false },
        ChromiumSpec { name: "Chrome Beta", env: BaseEnv::LocalAppData, rel: r"Google\Chrome Beta\User Data", direct_profile: false },
        ChromiumSpec { name: "Chrome Dev", env: BaseEnv::LocalAppData, rel: r"Google\Chrome Dev\User Data", direct_profile: false },
        ChromiumSpec { name: "Chrome Canary", env: BaseEnv::LocalAppData, rel: r"Google\Chrome SxS\User Data", direct_profile: false },
        // Chromium & forks
        ChromiumSpec { name: "Chromium", env: BaseEnv::LocalAppData, rel: r"Chromium\User Data", direct_profile: false },
        ChromiumSpec { name: "Cromite", env: BaseEnv::LocalAppData, rel: r"Cromite\User Data", direct_profile: false },
        ChromiumSpec { name: "Cromite", env: BaseEnv::LocalAppData, rel: r"uazo\cromite\User Data", direct_profile: false },
        ChromiumSpec { name: "Ungoogled Chromium", env: BaseEnv::LocalAppData, rel: r"Ungoogled Chromium\User Data", direct_profile: false },
        ChromiumSpec { name: "Thorium", env: BaseEnv::LocalAppData, rel: r"Thorium\User Data", direct_profile: false },
        ChromiumSpec { name: "Supermium", env: BaseEnv::LocalAppData, rel: r"Supermium\User Data", direct_profile: false },
        ChromiumSpec { name: "Helium", env: BaseEnv::LocalAppData, rel: r"imput\Helium\User Data", direct_profile: false },
        ChromiumSpec { name: "Helium", env: BaseEnv::LocalAppData, rel: r"Helium\User Data", direct_profile: false },
        ChromiumSpec { name: "Iridium", env: BaseEnv::LocalAppData, rel: r"Iridium\User Data", direct_profile: false },
        // Microsoft Edge family
        ChromiumSpec { name: "Microsoft Edge", env: BaseEnv::LocalAppData, rel: r"Microsoft\Edge\User Data", direct_profile: false },
        ChromiumSpec { name: "Edge Beta", env: BaseEnv::LocalAppData, rel: r"Microsoft\Edge Beta\User Data", direct_profile: false },
        ChromiumSpec { name: "Edge Dev", env: BaseEnv::LocalAppData, rel: r"Microsoft\Edge Dev\User Data", direct_profile: false },
        ChromiumSpec { name: "Edge Canary", env: BaseEnv::LocalAppData, rel: r"Microsoft\Edge SxS\User Data", direct_profile: false },
        // Brave family
        ChromiumSpec { name: "Brave", env: BaseEnv::LocalAppData, rel: r"BraveSoftware\Brave-Browser\User Data", direct_profile: false },
        ChromiumSpec { name: "Brave Beta", env: BaseEnv::LocalAppData, rel: r"BraveSoftware\Brave-Browser-Beta\User Data", direct_profile: false },
        ChromiumSpec { name: "Brave Nightly", env: BaseEnv::LocalAppData, rel: r"BraveSoftware\Brave-Browser-Nightly\User Data", direct_profile: false },
        // Vivaldi family
        ChromiumSpec { name: "Vivaldi", env: BaseEnv::LocalAppData, rel: r"Vivaldi\User Data", direct_profile: false },
        ChromiumSpec { name: "Vivaldi Snapshot", env: BaseEnv::LocalAppData, rel: r"Vivaldi Snapshot\User Data", direct_profile: false },
        // Opera family
        ChromiumSpec { name: "Opera", env: BaseEnv::AppData, rel: r"Opera Software\Opera Stable", direct_profile: true },
        ChromiumSpec { name: "Opera GX", env: BaseEnv::AppData, rel: r"Opera Software\Opera GX Stable", direct_profile: true },
        ChromiumSpec { name: "Opera Crypto", env: BaseEnv::AppData, rel: r"Opera Software\Opera Crypto Stable", direct_profile: true },
        ChromiumSpec { name: "Opera Air", env: BaseEnv::AppData, rel: r"Opera Software\Opera Air Stable", direct_profile: true },
        ChromiumSpec { name: "Opera Neon", env: BaseEnv::AppData, rel: r"Opera Software\Opera Neon\User Data", direct_profile: false },
        // Arc / Dia / Comet
        ChromiumSpec { name: "Arc", env: BaseEnv::LocalAppData, rel: r"Packages\TheBrowserCompany.Arc_ttt1ap7aakyb4\LocalCache\Local\Arc\User Data", direct_profile: false },
        ChromiumSpec { name: "Arc", env: BaseEnv::LocalAppData, rel: r"Arc\User Data", direct_profile: false },
        ChromiumSpec { name: "Dia", env: BaseEnv::LocalAppData, rel: r"Dia\User Data", direct_profile: false },
        ChromiumSpec { name: "Comet", env: BaseEnv::LocalAppData, rel: r"Perplexity\Comet\User Data", direct_profile: false },
        // Other Chromium forks & regional browsers
        ChromiumSpec { name: "Yandex", env: BaseEnv::LocalAppData, rel: r"Yandex\YandexBrowser\User Data", direct_profile: false },
        ChromiumSpec { name: "Cent Browser", env: BaseEnv::LocalAppData, rel: r"CentBrowser\User Data", direct_profile: false },
        ChromiumSpec { name: "Slimjet", env: BaseEnv::LocalAppData, rel: r"Slimjet\User Data", direct_profile: false },
        ChromiumSpec { name: "Epic", env: BaseEnv::LocalAppData, rel: r"Epic Privacy Browser\User Data", direct_profile: false },
        ChromiumSpec { name: "SRWare Iron", env: BaseEnv::LocalAppData, rel: r"Chromium\Iron\User Data", direct_profile: false },
        ChromiumSpec { name: "Maxthon", env: BaseEnv::LocalAppData, rel: r"Maxthon\User Data", direct_profile: false },
        ChromiumSpec { name: "CocCoc", env: BaseEnv::LocalAppData, rel: r"CocCoc\Browser\User Data", direct_profile: false },
        ChromiumSpec { name: "Naver Whale", env: BaseEnv::LocalAppData, rel: r"Naver\Naver Whale\User Data", direct_profile: false },
        ChromiumSpec { name: "Sidekick", env: BaseEnv::LocalAppData, rel: r"Sidekick\User Data", direct_profile: false },
        ChromiumSpec { name: "Wavebox", env: BaseEnv::LocalAppData, rel: r"WaveboxApp\User Data", direct_profile: false },
        ChromiumSpec { name: "Blisk", env: BaseEnv::LocalAppData, rel: r"Blisk\User Data", direct_profile: false },
        ChromiumSpec { name: "Ghost Browser", env: BaseEnv::LocalAppData, rel: r"GhostBrowser\User Data", direct_profile: false },
        ChromiumSpec { name: "SigmaOS", env: BaseEnv::LocalAppData, rel: r"SigmaOS\User Data", direct_profile: false },
        ChromiumSpec { name: "Catsxp", env: BaseEnv::LocalAppData, rel: r"CatsxpSoftware\Catsxp-Browser\User Data", direct_profile: false },
    ];

    const GECKO_SPECS: &[GeckoSpec] = &[
        GeckoSpec { name: "Firefox", env: BaseEnv::AppData, rel: r"Mozilla\Firefox" },
        GeckoSpec { name: "Waterfox", env: BaseEnv::AppData, rel: r"Waterfox" },
        GeckoSpec { name: "LibreWolf", env: BaseEnv::AppData, rel: r"librewolf" },
        GeckoSpec { name: "LibreWolf", env: BaseEnv::AppData, rel: r"LibreWolf" },
        GeckoSpec { name: "Floorp", env: BaseEnv::AppData, rel: r"Floorp" },
        GeckoSpec { name: "Zen Browser", env: BaseEnv::AppData, rel: r"zen" },
        GeckoSpec { name: "Mullvad Browser", env: BaseEnv::AppData, rel: r"Mullvad Browser" },
        GeckoSpec { name: "Tor Browser", env: BaseEnv::AppData, rel: r"Tor Browser\Browser\TorBrowser\Data\Browser" },
        GeckoSpec { name: "Tor Browser", env: BaseEnv::UserProfile, rel: r"Desktop\Tor Browser\Browser\TorBrowser\Data\Browser" },
        GeckoSpec { name: "Pale Moon", env: BaseEnv::AppData, rel: r"Moonchild Productions\Pale Moon" },
        GeckoSpec { name: "Basilisk", env: BaseEnv::AppData, rel: r"Moonchild Productions\Basilisk" },
        GeckoSpec { name: "SeaMonkey", env: BaseEnv::AppData, rel: r"Mozilla\SeaMonkey" },
        GeckoSpec { name: "Mercury", env: BaseEnv::AppData, rel: r"mercury" },
        GeckoSpec { name: "FireDragon", env: BaseEnv::AppData, rel: r"firedragon" },
        GeckoSpec { name: "GNU IceCat", env: BaseEnv::AppData, rel: r"Mozilla\icecat" },
        GeckoSpec { name: "Pulse Browser", env: BaseEnv::AppData, rel: r"pulse-browser" },
        GeckoSpec { name: "Ghostery Browser", env: BaseEnv::AppData, rel: r"Ghostery Private Browser" },
        GeckoSpec { name: "Camoufox", env: BaseEnv::AppData, rel: r"camoufox" },
    ];

    fn env_base(env: BaseEnv) -> Option<PathBuf> {
        let key = match env {
            BaseEnv::LocalAppData => "LOCALAPPDATA",
            BaseEnv::AppData => "APPDATA",
            BaseEnv::UserProfile => "USERPROFILE",
        };
        std::env::var_os(key).map(PathBuf::from)
    }

    fn find_chromium_cookies_file(profile_dir: &Path) -> Option<PathBuf> {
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

    fn push_unique(out: &mut Vec<DetectedBrowser>, item: DetectedBrowser) {
        if out.iter().any(|b| b.cookies_db == item.cookies_db) {
            return;
        }
        out.push(item);
    }

    pub fn detect_browsers() -> Vec<DetectedBrowser> {
        let mut out = Vec::new();

        for spec in CHROMIUM_SPECS {
            let Some(base) = env_base(spec.env) else { continue };
            let root = base.join(spec.rel);
            if !root.is_dir() {
                continue;
            }
            let local_state = {
                let p = root.join("Local State");
                p.is_file().then_some(p)
            };

            if spec.direct_profile {
                if let Some(cookies_db) = find_chromium_cookies_file(&root) {
                    let id = format!("ch:{}:{}", spec.name, root.display());
                    push_unique(
                        &mut out,
                        DetectedBrowser {
                            id,
                            label: spec.name.to_string(),
                            family: BrowserFamily::Chromium,
                            cookies_db,
                            local_state: local_state.clone(),
                        },
                    );
                }
                continue;
            }

            let mut profiles: Vec<(String, PathBuf)> = Vec::new();
            let default_dir = root.join("Default");
            if let Some(db) = find_chromium_cookies_file(&default_dir) {
                profiles.push(("Default".to_string(), db));
            }
            if let Ok(entries) = std::fs::read_dir(&root) {
                let mut extras: Vec<(String, PathBuf)> = Vec::new();
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().to_string();
                    if name.starts_with("Profile ") || name == "Guest Profile" {
                        if let Some(db) = find_chromium_cookies_file(&entry.path()) {
                            extras.push((name, db));
                        }
                    }
                }
                extras.sort_by(|a, b| a.0.cmp(&b.0));
                profiles.extend(extras);
            }

            let multi = profiles.len() > 1;
            for (prof_name, cookies_db) in profiles {
                let label = if multi {
                    format!("{} ({prof_name})", spec.name)
                } else {
                    spec.name.to_string()
                };
                let id = format!("ch:{}:{}", spec.name, cookies_db.display());
                push_unique(
                    &mut out,
                    DetectedBrowser {
                        id,
                        label,
                        family: BrowserFamily::Chromium,
                        cookies_db,
                        local_state: local_state.clone(),
                    },
                );
            }
        }

        for spec in GECKO_SPECS {
            let Some(base) = env_base(spec.env) else { continue };
            let root = base.join(spec.rel);
            if !root.is_dir() {
                continue;
            }

            let mut found: Vec<(String, PathBuf)> = Vec::new();
            // 1) Scan `Profiles/` folder (standard Mozilla layout)
            let profiles_dir = root.join("Profiles");
            if profiles_dir.is_dir() {
                if let Ok(entries) = std::fs::read_dir(&profiles_dir) {
                    for entry in entries.flatten() {
                        let p = entry.path();
                        let db = p.join("cookies.sqlite");
                        if db.is_file() {
                            let prof = entry.file_name().to_string_lossy().to_string();
                            let short = prof.split_once('.').map(|(_, r)| r).unwrap_or(&prof).to_string();
                            found.push((short, db));
                        }
                    }
                }
            }
            // 2) Scan root directly (Tor Browser / custom layouts)
            let direct_db = root.join("cookies.sqlite");
            if direct_db.is_file() {
                found.push(("default".to_string(), direct_db));
            }
            if let Ok(entries) = std::fs::read_dir(&root) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p == profiles_dir {
                        continue;
                    }
                    let db = p.join("cookies.sqlite");
                    if db.is_file() {
                        let prof = entry.file_name().to_string_lossy().to_string();
                        let short = prof.split_once('.').map(|(_, r)| r).unwrap_or(&prof).to_string();
                        found.push((short, db));
                    }
                }
            }

            found.sort_by(|a, b| a.0.cmp(&b.0));
            let multi = found.len() > 1;
            for (prof_name, cookies_db) in found {
                let label = if multi {
                    format!("{} ({prof_name})", spec.name)
                } else {
                    spec.name.to_string()
                };
                let id = format!("ge:{}:{}", spec.name, cookies_db.display());
                push_unique(
                    &mut out,
                    DetectedBrowser {
                        id,
                        label,
                        family: BrowserFamily::Gecko,
                        cookies_db,
                        local_state: None,
                    },
                );
            }
        }

        out
    }

    pub fn import_from_browser(browser: &DetectedBrowser) -> Result<CookieImportResult, String> {
        let tmp_dir = std::env::temp_dir().join(format!(
            "ppsidecar_cookies_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&tmp_dir)
            .map_err(|e| format!("Failed to create temp folder: {e}"))?;

        let db_name = browser
            .cookies_db
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("cookies.db");
        let tmp_db = tmp_dir.join(db_name);

        let copy_res = copy_db_with_wal(&browser.cookies_db, &tmp_db);
        if let Err(e) = copy_res {
            let _ = std::fs::remove_dir_all(&tmp_dir);
            return Err(e);
        }

        let res = match browser.family {
            BrowserFamily::Chromium => read_chromium_cookies(browser, &tmp_db),
            BrowserFamily::Gecko => read_gecko_cookies(browser, &tmp_db),
        };
        let _ = std::fs::remove_dir_all(&tmp_dir);
        res
    }

    pub fn read_cookies_at(
        cookies_db: &Path,
        family: BrowserFamily,
        local_state: Option<&Path>,
        label: &str,
    ) -> Result<CookieImportResult, String> {
        let browser = DetectedBrowser {
            id: format!("direct:{}", cookies_db.display()),
            label: label.to_string(),
            family,
            cookies_db: cookies_db.to_path_buf(),
            local_state: local_state.map(Path::to_path_buf),
        };
        import_from_browser(&browser)
    }

    fn copy_db_with_wal(src: &Path, dst: &Path) -> Result<(), String> {
        // Attempt normal copy first; if browser holds an exclusive lock (common for Chrome/Edge),
        // give a clear error message.
        std::fs::copy(src, dst).map_err(|e| {
            if e.raw_os_error() == Some(32) || e.raw_os_error() == Some(33) {
                "Browser database is locked. Close that browser and try again.".to_string()
            } else {
                format!("Cannot read cookies database: {e}")
            }
        })?;
        for suffix in ["-wal", "-shm"] {
            let side = PathBuf::from(format!("{}{suffix}", src.display()));
            if side.is_file() {
                let side_dst = PathBuf::from(format!("{}{suffix}", dst.display()));
                let _ = std::fs::copy(&side, &side_dst);
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------------
    // Windows DPAPI (crypt32.dll) + AES-256-GCM (bcrypt.dll)
    // ------------------------------------------------------------------

    #[repr(C)]
    struct DataBlob {
        cb_data: u32,
        pb_data: *mut u8,
    }

    #[link(name = "crypt32")]
    extern "system" {
        fn CryptUnprotectData(
            data_in: *const DataBlob,
            descr: *mut *mut u16,
            optional_entropy: *const DataBlob,
            reserved: *mut c_void,
            prompt_struct: *mut c_void,
            flags: u32,
            data_out: *mut DataBlob,
        ) -> c_int;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(hmem: *mut c_void) -> *mut c_void;
    }

    fn dpapi_decrypt(encrypted: &[u8]) -> Result<Vec<u8>, String> {
        let mut in_buf = encrypted.to_vec();
        let in_blob = DataBlob {
            cb_data: in_buf.len() as u32,
            pb_data: in_buf.as_mut_ptr(),
        };
        let mut out_blob = DataBlob {
            cb_data: 0,
            pb_data: std::ptr::null_mut(),
        };
        let ok = unsafe {
            CryptUnprotectData(
                &in_blob,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0,
                &mut out_blob,
            )
        };
        if ok == 0 {
            return Err("DPAPI decrypt failed".to_string());
        }
        let out = unsafe {
            std::slice::from_raw_parts(out_blob.pb_data, out_blob.cb_data as usize).to_vec()
        };
        unsafe {
            let _ = LocalFree(out_blob.pb_data as *mut c_void);
        }
        Ok(out)
    }

    #[repr(C)]
    struct BCryptAuthCipherModeInfo {
        cb_size: u32,
        dw_info_version: u32,
        pb_nonce: *const u8,
        cb_nonce: u32,
        pb_auth_data: *const u8,
        cb_auth_data: u32,
        pb_tag: *const u8,
        cb_tag: u32,
        pb_mac_context: *mut u8,
        cb_mac_context: u32,
        cb_aad: u32,
        cb_data: u64,
        dw_flags: u32,
    }

    #[link(name = "bcrypt")]
    extern "system" {
        fn BCryptOpenAlgorithmProvider(
            alg: *mut *mut c_void,
            alg_id: *const u16,
            impl_name: *const u16,
            flags: u32,
        ) -> i32;
        fn BCryptSetProperty(
            obj: *mut c_void,
            prop: *const u16,
            input: *const u8,
            input_len: u32,
            flags: u32,
        ) -> i32;
        fn BCryptGenerateSymmetricKey(
            alg: *mut c_void,
            key: *mut *mut c_void,
            key_obj: *mut u8,
            key_obj_len: u32,
            secret: *const u8,
            secret_len: u32,
            flags: u32,
        ) -> i32;
        fn BCryptDecrypt(
            key: *mut c_void,
            input: *const u8,
            input_len: u32,
            padding_info: *const c_void,
            iv: *mut u8,
            iv_len: u32,
            output: *mut u8,
            output_len: u32,
            result_len: *mut u32,
            flags: u32,
        ) -> i32;
        fn BCryptDestroyKey(key: *mut c_void) -> i32;
        fn BCryptCloseAlgorithmProvider(alg: *mut c_void, flags: u32) -> i32;
    }

    fn wide_z(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn aes_gcm_decrypt(key: &[u8], nonce: &[u8], ciphertext: &[u8], tag: &[u8]) -> Option<Vec<u8>> {
        let alg_id = wide_z("AES");
        let prop_name = wide_z("ChainingMode");
        let mode_val = wide_z("ChainingModeGCM");
        let mode_bytes_len = (mode_val.len() * 2) as u32;

        let mut alg: *mut c_void = std::ptr::null_mut();
        let mut hkey: *mut c_void = std::ptr::null_mut();
        unsafe {
            if BCryptOpenAlgorithmProvider(&mut alg, alg_id.as_ptr(), std::ptr::null(), 0) != 0 {
                return None;
            }
            if BCryptSetProperty(
                alg,
                prop_name.as_ptr(),
                mode_val.as_ptr() as *const u8,
                mode_bytes_len,
                0,
            ) != 0
            {
                BCryptCloseAlgorithmProvider(alg, 0);
                return None;
            }
            if BCryptGenerateSymmetricKey(
                alg,
                &mut hkey,
                std::ptr::null_mut(),
                0,
                key.as_ptr(),
                key.len() as u32,
                0,
            ) != 0
            {
                BCryptCloseAlgorithmProvider(alg, 0);
                return None;
            }

            let info = BCryptAuthCipherModeInfo {
                cb_size: std::mem::size_of::<BCryptAuthCipherModeInfo>() as u32,
                dw_info_version: 1,
                pb_nonce: nonce.as_ptr(),
                cb_nonce: nonce.len() as u32,
                pb_auth_data: std::ptr::null(),
                cb_auth_data: 0,
                pb_tag: tag.as_ptr(),
                cb_tag: tag.len() as u32,
                pb_mac_context: std::ptr::null_mut(),
                cb_mac_context: 0,
                cb_aad: 0,
                cb_data: 0,
                dw_flags: 0,
            };

            let mut plain = vec![0u8; ciphertext.len()];
            let mut out_len: u32 = 0;
            let st = BCryptDecrypt(
                hkey,
                ciphertext.as_ptr(),
                ciphertext.len() as u32,
                (&info as *const BCryptAuthCipherModeInfo) as *const c_void,
                std::ptr::null_mut(),
                0,
                plain.as_mut_ptr(),
                plain.len() as u32,
                &mut out_len,
                0,
            );
            BCryptDestroyKey(hkey);
            BCryptCloseAlgorithmProvider(alg, 0);
            if st != 0 {
                return None;
            }
            plain.truncate(out_len as usize);
            Some(plain)
        }
    }

    fn load_chromium_master_key(local_state_path: &Path) -> Result<Vec<u8>, String> {
        let raw = std::fs::read_to_string(local_state_path)
            .map_err(|e| format!("Failed to read Local State: {e}"))?;
        let val: serde_json::Value = serde_json::from_str(&raw)
            .map_err(|e| format!("Invalid Local State JSON: {e}"))?;
        let b64 = val
            .get("os_crypt")
            .and_then(|v| v.get("encrypted_key"))
            .and_then(|v| v.as_str())
            .ok_or_else(|| "Missing os_crypt.encrypted_key in Local State".to_string())?;
        let decoded = decode_base64(b64).ok_or_else(|| "Invalid base64 key".to_string())?;
        if decoded.len() <= 5 || &decoded[..5] != b"DPAPI" {
            return Err("Unexpected encrypted_key prefix".to_string());
        }
        dpapi_decrypt(&decoded[5..])
    }

    // ------------------------------------------------------------------
    // Windows built-in SQLite (winsqlite3.dll)
    // ------------------------------------------------------------------

    const SQLITE_OK: c_int = 0;
    const SQLITE_ROW: c_int = 100;
    const SQLITE_OPEN_READONLY: c_int = 0x0000_0001;

    #[link(name = "winsqlite3")]
    extern "system" {
        fn sqlite3_open_v2(
            filename: *const c_char,
            db: *mut *mut c_void,
            flags: c_int,
            vfs: *const c_char,
        ) -> c_int;
        fn sqlite3_prepare_v2(
            db: *mut c_void,
            sql: *const c_char,
            n_byte: c_int,
            stmt: *mut *mut c_void,
            tail: *mut *const c_char,
        ) -> c_int;
        fn sqlite3_step(stmt: *mut c_void) -> c_int;
        fn sqlite3_column_text(stmt: *mut c_void, col: c_int) -> *const u8;
        fn sqlite3_column_blob(stmt: *mut c_void, col: c_int) -> *const u8;
        fn sqlite3_column_bytes(stmt: *mut c_void, col: c_int) -> c_int;
        fn sqlite3_column_int64(stmt: *mut c_void, col: c_int) -> i64;
        fn sqlite3_finalize(stmt: *mut c_void) -> c_int;
        fn sqlite3_close(db: *mut c_void) -> c_int;
    }

    struct SqliteDb(*mut c_void);
    impl SqliteDb {
        fn open_readonly(path: &Path) -> Result<Self, String> {
            let cpath = CString::new(path.to_string_lossy().as_bytes())
                .map_err(|_| "Invalid DB path".to_string())?;
            let mut db: *mut c_void = std::ptr::null_mut();
            let rc = unsafe {
                sqlite3_open_v2(cpath.as_ptr(), &mut db, SQLITE_OPEN_READONLY, std::ptr::null())
            };
            if rc != SQLITE_OK || db.is_null() {
                if !db.is_null() {
                    unsafe { sqlite3_close(db); }
                }
                return Err(format!("SQLite open failed (code {rc})"));
            }
            Ok(Self(db))
        }

        fn prepare(&self, sql: &str) -> Result<SqliteStmt, String> {
            let csql = CString::new(sql).map_err(|_| "Invalid SQL".to_string())?;
            let mut stmt: *mut c_void = std::ptr::null_mut();
            let rc = unsafe {
                sqlite3_prepare_v2(self.0, csql.as_ptr(), -1, &mut stmt, std::ptr::null_mut())
            };
            if rc != SQLITE_OK || stmt.is_null() {
                return Err(format!("SQLite prepare failed (code {rc})"));
            }
            Ok(SqliteStmt(stmt))
        }
    }
    impl Drop for SqliteDb {
        fn drop(&mut self) {
            unsafe {
                sqlite3_close(self.0);
            }
        }
    }

    struct SqliteStmt(*mut c_void);
    impl SqliteStmt {
        fn step_row(&self) -> bool {
            unsafe { sqlite3_step(self.0) == SQLITE_ROW }
        }
        fn col_text(&self, col: c_int) -> String {
            unsafe {
                let p = sqlite3_column_text(self.0, col);
                if p.is_null() {
                    return String::new();
                }
                CStr::from_ptr(p as *const c_char).to_string_lossy().into_owned()
            }
        }
        fn col_blob(&self, col: c_int) -> Vec<u8> {
            unsafe {
                let len = sqlite3_column_bytes(self.0, col);
                if len <= 0 {
                    return Vec::new();
                }
                let p = sqlite3_column_blob(self.0, col);
                if p.is_null() {
                    return Vec::new();
                }
                std::slice::from_raw_parts(p, len as usize).to_vec()
            }
        }
        fn col_i64(&self, col: c_int) -> i64 {
            unsafe { sqlite3_column_int64(self.0, col) }
        }
    }
    impl Drop for SqliteStmt {
        fn drop(&mut self) {
            unsafe {
                sqlite3_finalize(self.0);
            }
        }
    }

    fn chromium_filetime_to_unix(micros_since_1601: i64) -> Option<f64> {
        if micros_since_1601 <= 0 {
            return None;
        }
        const EPOCH_DIFF_SECS: f64 = 11_644_473_600.0;
        let secs = (micros_since_1601 as f64) / 1_000_000.0 - EPOCH_DIFF_SECS;
        if secs <= 0.0 || !secs.is_finite() {
            None
        } else {
            Some(secs)
        }
    }

    fn read_chromium_cookies(
        browser: &DetectedBrowser,
        tmp_db: &Path,
    ) -> Result<CookieImportResult, String> {
        let master_key = browser
            .local_state
            .as_deref()
            .and_then(|p| load_chromium_master_key(p).ok());

        let db = SqliteDb::open_readonly(tmp_db)?;

        // Chromium schema v24+ prepends a 32-byte SHA-256 domain hash to decrypted values.
        let schema_version: i64 = db
            .prepare("SELECT value FROM meta WHERE key = 'version'")
            .ok()
            .and_then(|st| if st.step_row() { st.col_text(0).parse::<i64>().ok() } else { None })
            .unwrap_or(0);
        let strip_hash_prefix = schema_version >= 24;

        let stmt = db.prepare(
            "SELECT host_key, name, value, encrypted_value, path, expires_utc, is_secure, is_httponly, samesite FROM cookies",
        )?;

        let mut cookies = Vec::new();
        let mut skipped_app_bound = 0usize;
        let mut skipped_other = 0usize;

        while stmt.step_row() {
            let domain = stmt.col_text(0);
            let name = stmt.col_text(1);
            if domain.is_empty() || name.is_empty() {
                continue;
            }
            let plain_col = stmt.col_text(2);
            let enc = stmt.col_blob(3);
            let path = {
                let p = stmt.col_text(4);
                if p.is_empty() { "/".to_string() } else { p }
            };
            let expires_unix = chromium_filetime_to_unix(stmt.col_i64(5));
            let is_secure = stmt.col_i64(6) != 0;
            let is_http_only = stmt.col_i64(7) != 0;
            let same_site = match stmt.col_i64(8) {
                2 => 2,
                1 => 1,
                _ => 0,
            };

            let value = if !plain_col.is_empty() {
                plain_col
            } else if enc.is_empty() {
                String::new()
            } else if enc.len() >= 3 && &enc[..3] == b"v20" {
                skipped_app_bound += 1;
                continue;
            } else if enc.len() > 3 + 12 + 16 && (&enc[..3] == b"v10" || &enc[..3] == b"v11") {
                let Some(key) = master_key.as_deref() else {
                    skipped_other += 1;
                    continue;
                };
                let nonce = &enc[3..15];
                let ct_tag = &enc[15..];
                let split = ct_tag.len() - 16;
                let Some(raw_plain) = aes_gcm_decrypt(key, nonce, &ct_tag[..split], &ct_tag[split..])
                else {
                    skipped_other += 1;
                    continue;
                };
                let slice = if strip_hash_prefix && raw_plain.len() >= 32 {
                    &raw_plain[32..]
                } else {
                    raw_plain.as_slice()
                };
                match String::from_utf8(slice.to_vec()) {
                    Ok(s) => s,
                    Err(_) => {
                        skipped_other += 1;
                        continue;
                    }
                }
            } else {
                match dpapi_decrypt(&enc).and_then(|b| {
                    String::from_utf8(b).map_err(|e| e.to_string())
                }) {
                    Ok(s) => s,
                    Err(_) => {
                        skipped_other += 1;
                        continue;
                    }
                }
            };

            cookies.push(ImportedCookie {
                name,
                value,
                domain,
                path,
                expires_unix,
                is_secure,
                is_http_only,
                same_site,
            });
        }

        Ok(CookieImportResult {
            browser_label: browser.label.clone(),
            cookies,
            skipped_app_bound,
            skipped_other,
        })
    }

    fn read_gecko_cookies(
        browser: &DetectedBrowser,
        tmp_db: &Path,
    ) -> Result<CookieImportResult, String> {
        let db = SqliteDb::open_readonly(tmp_db)?;
        let (stmt, has_same_site, has_origin_attrs) = match db.prepare(
            "SELECT host, name, value, path, expiry, isSecure, isHttpOnly, sameSite, originAttributes FROM moz_cookies",
        ) {
            Ok(s) => (s, true, true),
            Err(_) => match db.prepare(
                "SELECT host, name, value, path, expiry, isSecure, isHttpOnly, sameSite FROM moz_cookies",
            ) {
                Ok(s) => (s, true, false),
                Err(_) => (
                    db.prepare(
                        "SELECT host, name, value, path, expiry, isSecure, isHttpOnly FROM moz_cookies",
                    )?,
                    false,
                    false,
                ),
            },
        };

        let mut cookies = Vec::new();
        while stmt.step_row() {
            if has_origin_attrs {
                let oa = stmt.col_text(8);
                if oa.contains("userContextId=") || oa.contains("privateBrowsingId=") {
                    continue;
                }
            }
            let domain = stmt.col_text(0);
            let name = stmt.col_text(1);
            if domain.is_empty() || name.is_empty() {
                continue;
            }
            let value = stmt.col_text(2);
            let path = {
                let p = stmt.col_text(3);
                if p.is_empty() { "/".to_string() } else { p }
            };
            let raw_exp = stmt.col_i64(4);
            let expires_unix = if raw_exp <= 0 {
                None
            } else if raw_exp > 100_000_000_000 {
                Some(raw_exp as f64 / 1000.0)
            } else {
                Some(raw_exp as f64)
            };
            let is_secure = stmt.col_i64(5) != 0;
            let is_http_only = stmt.col_i64(6) != 0;
            let same_site = if has_same_site {
                match stmt.col_i64(7) {
                    2 => 2,
                    1 => 1,
                    _ => 0,
                }
            } else {
                0
            };
            cookies.push(ImportedCookie {
                name,
                value,
                domain,
                path,
                expires_unix,
                is_secure,
                is_http_only,
                same_site,
            });
        }

        Ok(CookieImportResult {
            browser_label: browser.label.clone(),
            cookies,
            skipped_app_bound: 0,
            skipped_other: 0,
        })
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    pub fn detect_browsers() -> Vec<DetectedBrowser> {
        Vec::new()
    }
    pub fn import_from_browser(_: &DetectedBrowser) -> Result<CookieImportResult, String> {
        Err("Cookie import is only supported on Windows".to_string())
    }
    pub fn read_cookies_at(
        _: &std::path::Path,
        _: BrowserFamily,
        _: Option<&std::path::Path>,
        _: &str,
    ) -> Result<CookieImportResult, String> {
        Err("Cookie import is only supported on Windows".to_string())
    }
}

pub use imp::*;

/// Parses a standard Netscape `cookies.txt` export (including `#HttpOnly_` entries).
pub fn parse_netscape_cookies(raw: &str) -> Vec<ImportedCookie> {
    let mut cookies = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let (is_http_only, body) = if let Some(rest) = trimmed.strip_prefix("#HttpOnly_") {
            (true, rest)
        } else if trimmed.starts_with('#') {
            continue;
        } else {
            (false, trimmed)
        };
        let parts: Vec<&str> = body.split('\t').collect();
        if parts.len() < 7 {
            continue;
        }
        let domain = parts[0].trim();
        let path = parts[2].trim();
        let is_secure = parts[3].trim().eq_ignore_ascii_case("TRUE");
        let exp_raw = parts[4].trim().parse::<f64>().unwrap_or(0.0);
        let name = parts[5].trim();
        let value = parts[6].trim();
        if domain.is_empty() || name.is_empty() {
            continue;
        }
        cookies.push(ImportedCookie {
            name: name.to_string(),
            value: value.to_string(),
            domain: domain.to_string(),
            path: if path.is_empty() { "/".to_string() } else { path.to_string() },
            expires_unix: if exp_raw > 0.0 { Some(exp_raw) } else { None },
            is_secure,
            is_http_only,
            same_site: 0,
        });
    }
    cookies
}

pub fn import_from_netscape_file(path: &std::path::Path) -> Result<CookieImportResult, String> {
    let raw = std::fs::read_to_string(path).map_err(|e| format!("Failed to read file: {e}"))?;
    let cookies = parse_netscape_cookies(&raw);
    let label = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("cookies.txt")
        .to_string();
    Ok(CookieImportResult {
        browser_label: label,
        cookies,
        skipped_app_bound: 0,
        skipped_other: 0,
    })
}

/// Formats cookies as a standard Netscape `cookies.txt` file accepted by `yt-dlp`.
pub fn format_netscape_cookies(cookies: &[ImportedCookie]) -> String {
    fn clean(s: &str) -> String {
        s.chars()
            .filter(|c| !matches!(c, '\t' | '\r' | '\n' | '\0'))
            .collect()
    }
    let mut out = String::from(
        "# Netscape HTTP Cookie File\n# Generated temporarily by PPSidecar\n\n",
    );
    for c in cookies {
        let domain = clean(&c.domain);
        let name = clean(&c.name);
        if domain.is_empty() || name.is_empty() {
            continue;
        }
        let value = clean(&c.value);
        let path = {
            let p = clean(&c.path);
            if p.is_empty() { "/".to_string() } else { p }
        };
        let include_sub = if domain.starts_with('.') { "TRUE" } else { "FALSE" };
        let secure = if c.is_secure { "TRUE" } else { "FALSE" };
        let expiry = c
            .expires_unix
            .filter(|v| v.is_finite() && *v > 0.0)
            .map(|v| v.floor() as u64)
            .unwrap_or(0);
        let prefix = if c.is_http_only { "#HttpOnly_" } else { "" };
        out.push_str(&format!(
            "{prefix}{domain}\t{include_sub}\t{path}\t{secure}\t{expiry}\t{name}\t{value}\n"
        ));
    }
    out
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CookieDomainStats {
    pub youtube_total: usize,
    pub youtube_auth: usize,
    pub google_total: usize,
}

/// Counts YouTube vs Google cookies separately and checks for signed-in YouTube auth cookies
/// (inspects domain and cookie name only, never cookie values).
pub fn youtube_cookie_stats(cookies: &[ImportedCookie]) -> CookieDomainStats {
    let mut stats = CookieDomainStats::default();
    for c in cookies {
        let d = c.domain.trim().trim_start_matches('.').to_ascii_lowercase();
        let is_yt = d == "youtube.com" || d.ends_with(".youtube.com") || d == "youtu.be";
        let is_google = d == "google.com" || d.ends_with(".google.com");
        if is_yt {
            stats.youtube_total += 1;
            if matches!(
                c.name.as_str(),
                "LOGIN_INFO"
                    | "SID"
                    | "HSID"
                    | "SSID"
                    | "APISID"
                    | "SAPISID"
                    | "__Secure-1PSID"
                    | "__Secure-3PSID"
            ) {
                stats.youtube_auth += 1;
            }
        } else if is_google {
            stats.google_total += 1;
        }
    }
    stats
}

/// Counts cookies matching YouTube authentication domains (never inspects values).
pub fn count_youtube_cookies(cookies: &[ImportedCookie]) -> usize {
    youtube_cookie_stats(cookies).youtube_total
}

/// RAII temporary `cookies.txt` file deleted automatically when the download finishes.
pub struct TempCookieFile {
    path: PathBuf,
}

impl TempCookieFile {
    pub fn write(cookies: &[ImportedCookie]) -> Result<Self, String> {
        cleanup_stale_temp_cookies();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "ppsidecar_ytcookies_{}_{}.txt",
            std::process::id(),
            nanos
        ));
        let body = format_netscape_cookies(cookies);
        std::fs::write(&path, body.as_bytes())
            .map_err(|e| format!("Failed to write temp cookies file: {e}"))?;
        Ok(Self { path })
    }

    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
}

impl Drop for TempCookieFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Deletes any leftover temp cookie exports from crashed/interrupted runs older than 1 hour.
pub fn cleanup_stale_temp_cookies() {
    let dir = std::env::temp_dir();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let cutoff = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    for ent in rd.flatten() {
        let name = ent.file_name().to_string_lossy().to_string();
        if name.starts_with("ppsidecar_ytcookies_") && name.ends_with(".txt") {
            let old = ent
                .metadata()
                .and_then(|m| m.modified())
                .map(|t| t < cutoff)
                .unwrap_or(false);
            if old {
                let _ = std::fs::remove_file(ent.path());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_decoder_works() {
        assert_eq!(decode_base64("RFBBUEk=").as_deref(), Some(b"DPAPI".as_slice()));
        assert_eq!(decode_base64("aGVsbG8=").as_deref(), Some(b"hello".as_slice()));
    }

    #[test]
    fn parses_netscape_cookies_txt() {
        let sample = "# Netscape HTTP Cookie File\n\
#HttpOnly_.example.com\tTRUE\t/\tTRUE\t1900000000\tsid\tabc123\n\
sub.example.com\tFALSE\t/app\tFALSE\t0\tpref\tdark\n";
        let list = parse_netscape_cookies(sample);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].domain, ".example.com");
        assert!(list[0].is_http_only);
        assert!(list[0].is_secure);
        assert_eq!(list[0].expires_unix, Some(1900000000.0));
        assert_eq!(list[1].name, "pref");
        assert_eq!(list[1].expires_unix, None);
    }

    #[test]
    fn formats_and_round_trips_netscape_cookies_and_counts_youtube() {
        let cookies = vec![
            ImportedCookie {
                name: "SID".into(),
                value: "val\twith\nstrip".into(),
                domain: ".youtube.com".into(),
                path: "/".into(),
                expires_unix: Some(1900000000.9),
                is_secure: true,
                is_http_only: true,
                same_site: 1,
            },
            ImportedCookie {
                name: "other".into(),
                value: "1".into(),
                domain: "example.com".into(),
                path: "/".into(),
                expires_unix: None,
                is_secure: false,
                is_http_only: false,
                same_site: 0,
            },
        ];
        assert_eq!(count_youtube_cookies(&cookies), 1);
        let text = format_netscape_cookies(&cookies);
        assert!(text.contains("#HttpOnly_.youtube.com\tTRUE\t/\tTRUE\t1900000000\tSID\tvalwithstrip"));
        let parsed = parse_netscape_cookies(&text);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].value, "valwithstrip");
        assert!(parsed[0].is_http_only);
        assert_eq!(parsed[1].expires_unix, None);
    }
}
