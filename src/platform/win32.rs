#[cfg(windows)]
mod imp {
    use std::ffi::{OsString, c_void};
    use std::os::windows::ffi::OsStringExt;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct Rect {
        pub left: i32,
        pub top: i32,
        pub right: i32,
        pub bottom: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct Point {
        pub x: i32,
        pub y: i32,
    }

    type EnumProc = extern "system" fn(*mut c_void, isize) -> i32;

    extern "system" {
        fn GetForegroundWindow() -> *mut c_void;
        fn GetWindowThreadProcessId(hwnd: *mut c_void, pid: *mut u32) -> u32;
        fn GetCurrentProcessId() -> u32;
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn QueryFullProcessImageNameW(
            proc_handle: *mut c_void,
            flags: u32,
            buf: *mut u16,
            size: *mut u32,
        ) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
        fn EnumWindows(cb: EnumProc, lparam: isize) -> i32;
        fn IsWindow(hwnd: *mut c_void) -> i32;
        fn IsWindowVisible(hwnd: *mut c_void) -> i32;
        fn IsIconic(hwnd: *mut c_void) -> i32;
        fn GetWindowRect(hwnd: *mut c_void, rect: *mut Rect) -> i32;
        fn GetDpiForWindow(hwnd: *mut c_void) -> u32;
        fn SetWindowPos(
            hwnd: *mut c_void,
            insert_after: *mut c_void,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> i32;
        fn GetCursorPos(pt: *mut Point) -> i32;
        fn GetWindowTextW(hwnd: *mut c_void, buf: *mut u16, max_count: i32) -> i32;
        fn ShowWindow(hwnd: *mut c_void, cmd_show: i32) -> i32;
        fn SetForegroundWindow(hwnd: *mut c_void) -> i32;
        fn MonitorFromWindow(hwnd: *mut c_void, flags: u32) -> *mut c_void;
        fn GetMonitorInfoW(hmon: *mut c_void, lpmi: *mut MonitorInfo) -> i32;
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct MonitorInfo {
        cb_size: u32,
        rc_monitor: Rect,
        rc_work: Rect,
        dw_flags: u32,
    }

    const MONITOR_DEFAULTTONEAREST: u32 = 2;

    pub fn monitor_rect(hwnd: *mut c_void) -> Option<(i32, i32, i32, i32)> {
        unsafe {
            let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            if hmon.is_null() {
                return None;
            }
            let mut mi = MonitorInfo {
                cb_size: std::mem::size_of::<MonitorInfo>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(hmon, &mut mi) != 0 {
                let r = mi.rc_work;
                Some((r.left, r.top, r.right, r.bottom))
            } else {
                None
            }
        }
    }

    fn window_title(hwnd: *mut c_void) -> String {
        unsafe {
            let mut buf = [0u16; 256];
            let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            if len <= 0 {
                return String::new();
            }
            OsString::from_wide(&buf[..len as usize])
                .to_string_lossy()
                .to_string()
        }
    }

    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmGetWindowAttribute(
            hwnd: *mut c_void,
            dw_attribute: u32,
            pv_attribute: *mut c_void,
            cb_attribute: u32,
        ) -> i32;
        fn DwmSetWindowAttribute(
            hwnd: *mut c_void,
            dw_attribute: u32,
            pv_attribute: *const c_void,
            cb_attribute: u32,
        ) -> i32;
    }

    const DWMWA_EXTENDED_FRAME_BOUNDS: u32 = 9;
    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWCP_ROUND: u32 = 2;

    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOMOVE: u32 = 0x0002;
    const SWP_NOZORDER: u32 = 0x0004;
    const SWP_NOACTIVATE: u32 = 0x0010;
    const SWP_SHOWWINDOW: u32 = 0x0040;
    const HWND_TOPMOST: *mut c_void = -1isize as *mut c_void;
    const HWND_NOTOPMOST: *mut c_void = -2isize as *mut c_void;
    const SW_HIDE: i32 = 0;
    const SW_SHOW: i32 = 5;
    const SW_RESTORE: i32 = 9;

    pub fn set_corner_preference_round(hwnd: *mut c_void) {
        unsafe {
            let pref: u32 = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&pref as *const u32) as *const c_void,
                std::mem::size_of::<u32>() as u32,
            );
        }
    }

    fn exe_name_for_pid(pid: u32) -> Option<String> {
        if pid == 0 {
            return None;
        }
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return None;
            }
            let mut buf = vec![0u16; 520];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len);
            CloseHandle(handle);
            if ok == 0 || len == 0 {
                return None;
            }
            let path = OsString::from_wide(&buf[..len as usize])
                .to_string_lossy()
                .to_lowercase();
            path.rsplit(['\\', '/']).next().map(String::from)
        }
    }

    pub fn foreground_exe_name() -> Option<String> {
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_null() {
                return None;
            }
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            exe_name_for_pid(pid)
        }
    }

    pub fn cursor_pos() -> Option<(i32, i32)> {
        unsafe {
            let mut pt = Point::default();
            if GetCursorPos(&mut pt) != 0 {
                Some((pt.x, pt.y))
            } else {
                None
            }
        }
    }

    pub fn is_valid_window(hwnd: *mut c_void) -> bool {
        !hwnd.is_null() && unsafe { IsWindow(hwnd) != 0 }
    }

    pub fn is_valid_visible_window(hwnd: *mut c_void) -> bool {
        !hwnd.is_null() && unsafe { IsWindow(hwnd) != 0 && IsWindowVisible(hwnd) != 0 }
    }

    pub fn is_window_visible(hwnd: *mut c_void) -> bool {
        !hwnd.is_null() && unsafe { IsWindowVisible(hwnd) != 0 }
    }

    pub fn set_window_visible(hwnd: *mut c_void, visible: bool) {
        if hwnd.is_null() {
            return;
        }
        unsafe {
            ShowWindow(hwnd, if visible { SW_SHOW } else { SW_HIDE });
        }
    }

    pub fn focus_window(hwnd: *mut c_void) {
        if hwnd.is_null() {
            return;
        }
        unsafe {
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            } else {
                ShowWindow(hwnd, SW_SHOW);
            }
            SetForegroundWindow(hwnd);
        }
    }

    pub fn set_always_on_top(hwnd: *mut c_void, on_top: bool) {
        if hwnd.is_null() {
            return;
        }
        unsafe {
            SetWindowPos(
                hwnd,
                if on_top { HWND_TOPMOST } else { HWND_NOTOPMOST },
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    pub fn window_dpi_scale(hwnd: *mut c_void) -> f64 {
        let dpi = unsafe { GetDpiForWindow(hwnd) };
        if dpi == 0 { 1.0 } else { (dpi as f64) / 96.0 }
    }

    pub fn window_rect(hwnd: *mut c_void) -> Option<(i32, i32, i32, i32)> {
        unsafe {
            let mut r = Rect::default();
            if GetWindowRect(hwnd, &mut r) != 0 {
                Some((r.left, r.top, r.right, r.bottom))
            } else {
                None
            }
        }
    }

    pub fn extended_window_rect(hwnd: *mut c_void) -> Option<(i32, i32, i32, i32)> {
        unsafe {
            let mut r = Rect::default();
            let hr = DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                (&mut r as *mut Rect) as *mut c_void,
                std::mem::size_of::<Rect>() as u32,
            );
            if hr == 0 && r.right > r.left && r.bottom > r.top {
                return Some((r.left, r.top, r.right, r.bottom));
            }
        }
        window_rect(hwnd)
    }

    pub fn set_window_rect(hwnd: *mut c_void, x: i32, y: i32, w: i32, h: i32) {
        unsafe {
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                x,
                y,
                w,
                h,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }

    pub fn is_minimized(hwnd: *mut c_void) -> bool {
        unsafe { IsIconic(hwnd) != 0 }
    }

    #[derive(Debug, Clone)]
    pub struct TargetAppMatch {
        pub name: String,
        #[allow(dead_code)]
        pub exe: String,
        pub hwnd: *mut c_void,
    }

    struct TargetSearch<'a> {
        targets: &'a [crate::config::TargetApp],
        hwnd: *mut c_void,
        name: String,
        exe: String,
        area: i64,
    }

    extern "system" fn enum_target_cb(hwnd: *mut c_void, lparam: isize) -> i32 {
        unsafe {
            if IsWindowVisible(hwnd) == 0 {
                return 1;
            }
            let st = &mut *(lparam as *mut TargetSearch<'_>);
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == GetCurrentProcessId() {
                return 1;
            }
            if let Some(exe) = exe_name_for_pid(pid) {
                let matched = st
                    .targets
                    .iter()
                    .find(|t| t.enabled && t.matches_exe(&exe));
                if let Some(app) = matched {
                    let mut r = Rect::default();
                    if GetWindowRect(hwnd, &mut r) != 0 {
                        let w = (r.right - r.left).max(0) as i64;
                        let h = (r.bottom - r.top).max(0) as i64;
                        let minimized = IsIconic(hwnd) != 0;
                        if !minimized {
                            if w < app.min_width as i64 || h < app.min_height as i64 {
                                return 1;
                            }
                            if !app.ignore_titles.is_empty() {
                                let title_low = window_title(hwnd).to_lowercase();
                                if app
                                    .ignore_titles
                                    .iter()
                                    .any(|ign| !ign.is_empty() && title_low.contains(&ign.to_lowercase()))
                                {
                                    return 1;
                                }
                                if let Some((ml, _, mr, _)) = monitor_rect(hwnd) {
                                    let mon_w = (mr - ml).max(1) as i64;
                                    if w * 10 < mon_w * 7 {
                                        return 1;
                                    }
                                }
                            }
                        }
                        let area = if minimized { 1 } else { w * h };
                        if area > st.area {
                            st.area = area;
                            st.hwnd = hwnd;
                            st.name = app.name.clone();
                            st.exe = exe;
                        }
                    }
                }
            }
            1
        }
    }

    pub fn find_target_window(targets: &[crate::config::TargetApp]) -> Option<TargetAppMatch> {
        if targets.is_empty() {
            return None;
        }
        let mut st = TargetSearch {
            targets,
            hwnd: std::ptr::null_mut(),
            name: String::new(),
            exe: String::new(),
            area: 0,
        };
        unsafe {
            EnumWindows(enum_target_cb, (&mut st as *mut TargetSearch<'_>) as isize);
        }
        if st.hwnd.is_null() {
            None
        } else {
            Some(TargetAppMatch {
                name: st.name,
                exe: st.exe,
                hwnd: st.hwnd,
            })
        }
    }

    #[derive(Debug, Clone)]
    pub struct RunningApp {
        pub name: String,
        pub exe: String,
        pub title: String,
        pub exe_path: String,
    }

    struct RunningCollector {
        self_pid: u32,
        seen: std::collections::HashSet<String>,
        items: Vec<RunningApp>,
    }

    fn exe_path_and_name_for_pid(pid: u32) -> Option<(String, String)> {
        if pid == 0 {
            return None;
        }
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return None;
            }
            let mut buf = vec![0u16; 520];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len);
            CloseHandle(handle);
            if ok == 0 || len == 0 {
                return None;
            }
            let full = OsString::from_wide(&buf[..len as usize])
                .to_string_lossy()
                .to_string();
            let exe = full.rsplit(['\\', '/']).next()?.to_string();
            Some((full, exe))
        }
    }

    extern "system" fn enum_running_cb(hwnd: *mut c_void, lparam: isize) -> i32 {
        unsafe {
            if IsWindowVisible(hwnd) == 0 {
                return 1;
            }
            let title = window_title(hwnd);
            if title.trim().is_empty() {
                return 1;
            }
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            let col = &mut *(lparam as *mut RunningCollector);
            if pid == col.self_pid || pid == 0 {
                return 1;
            }
            if let Some((full_path, exe)) = exe_path_and_name_for_pid(pid) {
                let exe_low = exe.to_lowercase();
                if matches!(
                    exe_low.as_str(),
                    "textinputhost.exe"
                        | "shellexperiencehost.exe"
                        | "searchhost.exe"
                        | "startmenuexperiencehost.exe"
                        | "applicationframehost.exe"
                        | "ppsidecar.exe"
                ) {
                    return 1;
                }
                if col.seen.insert(exe_low) {
                    let friendly = exe
                        .strip_suffix(".exe")
                        .or_else(|| exe.strip_suffix(".EXE"))
                        .unwrap_or(&exe)
                        .to_string();
                    col.items.push(RunningApp {
                        name: friendly,
                        exe,
                        title,
                        exe_path: full_path,
                    });
                }
            }
            1
        }
    }

    pub fn list_running_apps() -> Vec<RunningApp> {
        let mut col = RunningCollector {
            self_pid: unsafe { GetCurrentProcessId() },
            seen: std::collections::HashSet::new(),
            items: Vec::new(),
        };
        unsafe {
            EnumWindows(enum_running_cb, (&mut col as *mut RunningCollector) as isize);
        }
        col.items.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        col.items
    }

    pub fn resolve_exe_path(
        exe_or_path: &str,
        running: &[RunningApp],
    ) -> Option<std::path::PathBuf> {
        let trimmed = exe_or_path.trim().trim_matches('"');
        if trimmed.is_empty() {
            return None;
        }
        let direct = std::path::Path::new(trimmed);
        if direct.is_file() {
            return Some(direct.to_path_buf());
        }
        let exe_name = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed);
        if let Some(r) = running
            .iter()
            .find(|r| r.exe.eq_ignore_ascii_case(exe_name) && !r.exe_path.is_empty())
        {
            let p = std::path::PathBuf::from(&r.exe_path);
            if p.is_file() {
                return Some(p);
            }
        }
        // Check Windows App Paths registry (HKLM and HKCU)
        {
            use windows::Win32::System::Registry::{
                HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, REG_VALUE_TYPE,
                RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
            };
            use windows::core::PCWSTR;
            let sub: Vec<u16> = format!(
                "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths\\{exe_name}\0"
            )
            .encode_utf16()
            .collect();
            for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
                let mut hkey = HKEY::default();
                let open_ok = unsafe {
                    RegOpenKeyExW(root, PCWSTR(sub.as_ptr()), Some(0), KEY_READ, &mut hkey)
                };
                if open_ok.is_ok() {
                    let mut buf = vec![0u16; 520];
                    let mut cb = (buf.len() * 2) as u32;
                    let mut ty = REG_VALUE_TYPE::default();
                    let q_ok = unsafe {
                        RegQueryValueExW(
                            hkey,
                            PCWSTR::null(),
                            None,
                            Some(&mut ty),
                            Some(buf.as_mut_ptr() as *mut u8),
                            Some(&mut cb),
                        )
                    };
                    let _ = unsafe { RegCloseKey(hkey) };
                    if q_ok.is_ok() && cb >= 2 {
                        let chars = (cb as usize / 2).min(buf.len());
                        let val = String::from_utf16_lossy(&buf[..chars])
                            .trim_end_matches('\0')
                            .trim()
                            .trim_matches('"')
                            .to_string();
                        let p = std::path::PathBuf::from(&val);
                        if p.is_file() {
                            return Some(p);
                        }
                    }
                }
            }
        }
        // Check PATH
        if let Some(path_var) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path_var) {
                let cand = dir.join(exe_name);
                if cand.is_file() {
                    return Some(cand);
                }
            }
        }
        // Common video-editor install locations
        let pf = std::env::var_os("ProgramFiles")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Program Files"));
        if exe_name.eq_ignore_ascii_case("Resolve.exe") {
            let cand = pf.join("Blackmagic Design").join("DaVinci Resolve").join("Resolve.exe");
            if cand.is_file() {
                return Some(cand);
            }
        }
        if exe_name.eq_ignore_ascii_case("Adobe Premiere Pro.exe")
            || exe_name.eq_ignore_ascii_case("AfterFX.exe")
        {
            let adobe = pf.join("Adobe");
            if let Ok(entries) = std::fs::read_dir(&adobe) {
                for ent in entries.flatten() {
                    let p1 = ent.path().join(exe_name);
                    if p1.is_file() {
                        return Some(p1);
                    }
                    let p2 = ent.path().join("Support Files").join(exe_name);
                    if p2.is_file() {
                        return Some(p2);
                    }
                }
            }
        }
        None
    }

    pub fn extract_exe_icon_png(
        exe_or_path: &str,
        running: &[RunningApp],
    ) -> Option<Vec<u8>> {
        #[repr(C)]
        #[derive(Default)]
        struct IconInfo {
            f_icon: i32,
            x_hotspot: u32,
            y_hotspot: u32,
            hbm_mask: *mut c_void,
            hbm_color: *mut c_void,
        }
        #[repr(C)]
        #[derive(Default)]
        struct Bitmap {
            bm_type: i32,
            bm_width: i32,
            bm_height: i32,
            bm_width_bytes: i32,
            bm_planes: u16,
            bm_bits_pixel: u16,
            bm_bits: *mut c_void,
        }
        #[repr(C)]
        #[derive(Default)]
        struct BitmapInfoHeader {
            bi_size: u32,
            bi_width: i32,
            bi_height: i32,
            bi_planes: u16,
            bi_bit_count: u16,
            bi_compression: u32,
            bi_size_image: u32,
            bi_x_pels_per_meter: i32,
            bi_y_pels_per_meter: i32,
            bi_clr_used: u32,
            bi_clr_important: u32,
        }
        #[link(name = "shell32")]
        extern "system" {
            fn ExtractIconExW(
                lpsz_file: *const u16,
                n_icon_index: i32,
                phicon_large: *mut *mut c_void,
                phicon_small: *mut *mut c_void,
                n_icons: u32,
            ) -> u32;
        }
        #[link(name = "user32")]
        extern "system" {
            fn GetIconInfo(hicon: *mut c_void, piconinfo: *mut IconInfo) -> i32;
            fn DestroyIcon(hicon: *mut c_void) -> i32;
            fn GetDC(hwnd: *mut c_void) -> *mut c_void;
            fn ReleaseDC(hwnd: *mut c_void, hdc: *mut c_void) -> i32;
        }
        #[link(name = "gdi32")]
        extern "system" {
            fn GetObjectW(h: *mut c_void, c: i32, pv: *mut c_void) -> i32;
            fn GetDIBits(
                hdc: *mut c_void,
                hbm: *mut c_void,
                start: u32,
                c_lines: u32,
                lpv_bits: *mut c_void,
                lpbmi: *mut BitmapInfoHeader,
                usage: u32,
            ) -> i32;
            fn DeleteObject(ho: *mut c_void) -> i32;
        }

        let resolved = resolve_exe_path(exe_or_path, running)?;
        let wide: Vec<u16> = resolved
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();

        unsafe {
            let mut hicon: *mut c_void = std::ptr::null_mut();
            let count = ExtractIconExW(wide.as_ptr(), 0, &mut hicon, std::ptr::null_mut(), 1);
            if count == 0 || hicon.is_null() {
                return None;
            }
            let mut ii = IconInfo::default();
            if GetIconInfo(hicon, &mut ii) == 0 {
                DestroyIcon(hicon);
                return None;
            }
            let hbm = if !ii.hbm_color.is_null() {
                ii.hbm_color
            } else {
                ii.hbm_mask
            };
            let mut bmp = Bitmap::default();
            let got = if !hbm.is_null() {
                GetObjectW(
                    hbm,
                    std::mem::size_of::<Bitmap>() as i32,
                    (&mut bmp as *mut Bitmap) as *mut c_void,
                )
            } else {
                0
            };
            let w = bmp.bm_width.clamp(0, 256) as usize;
            let h = bmp.bm_height.clamp(0, 256) as usize;
            let mut rgba_out: Option<Vec<u8>> = None;
            if got > 0 && w > 0 && h > 0 && !ii.hbm_color.is_null() {
                let mut bmi = BitmapInfoHeader {
                    bi_size: std::mem::size_of::<BitmapInfoHeader>() as u32,
                    bi_width: w as i32,
                    bi_height: -(h as i32), // top-down
                    bi_planes: 1,
                    bi_bit_count: 32,
                    bi_compression: 0, // BI_RGB
                    ..Default::default()
                };
                let mut bgra = vec![0u8; w * h * 4];
                let hdc = GetDC(std::ptr::null_mut());
                let lines = GetDIBits(
                    hdc,
                    ii.hbm_color,
                    0,
                    h as u32,
                    bgra.as_mut_ptr() as *mut c_void,
                    &mut bmi,
                    0, // DIB_RGB_COLORS
                );
                if !hdc.is_null() {
                    ReleaseDC(std::ptr::null_mut(), hdc);
                }
                if lines > 0 {
                    let mut has_alpha = false;
                    for px in bgra.chunks_exact_mut(4) {
                        px.swap(0, 2); // BGRA -> RGBA
                        if px[3] != 0 {
                            has_alpha = true;
                        }
                    }
                    if !has_alpha {
                        for px in bgra.chunks_exact_mut(4) {
                            px[3] = 255;
                        }
                    }
                    let mut png_bytes = Vec::new();
                    let ok = {
                        let mut enc = png::Encoder::new(&mut png_bytes, w as u32, h as u32);
                        enc.set_color(png::ColorType::Rgba);
                        enc.set_depth(png::BitDepth::Eight);
                        if let Ok(mut writer) = enc.write_header() {
                            writer.write_image_data(&bgra).is_ok()
                        } else {
                            false
                        }
                    };
                    if ok {
                        rgba_out = Some(png_bytes);
                    }
                }
            }
            if !ii.hbm_color.is_null() {
                DeleteObject(ii.hbm_color);
            }
            if !ii.hbm_mask.is_null() {
                DeleteObject(ii.hbm_mask);
            }
            DestroyIcon(hicon);
            rgba_out
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum HostApp {
        PremierePro,
        AfterEffects,
        DaVinciResolve,
    }

    impl HostApp {
        #[allow(dead_code)]
        pub fn label(self) -> &'static str {
            match self {
                Self::PremierePro => "Premiere Pro",
                Self::AfterEffects => "After Effects",
                Self::DaVinciResolve => "DaVinci Resolve",
            }
        }

        pub fn matches_exe(exe_lower: &str) -> Option<Self> {
            if exe_lower.contains("adobe premiere pro") {
                Some(Self::PremierePro)
            } else if exe_lower.contains("afterfx") {
                Some(Self::AfterEffects)
            } else if exe_lower == "resolve.exe" || exe_lower.contains("davinci resolve") {
                Some(Self::DaVinciResolve)
            } else {
                None
            }
        }
    }

    struct SearchBest {
        hwnd: *mut c_void,
        host: HostApp,
        area: i64,
    }

    extern "system" fn enum_ppro_cb(hwnd: *mut c_void, lparam: isize) -> i32 {
        unsafe {
            if IsWindowVisible(hwnd) == 0 {
                return 1;
            }
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if let Some(exe) = exe_name_for_pid(pid) {
                if let Some(host) = HostApp::matches_exe(&exe) {
                    let mut r = Rect::default();
                    if GetWindowRect(hwnd, &mut r) != 0 {
                        let w = (r.right - r.left).max(0) as i64;
                        let h = (r.bottom - r.top).max(0) as i64;
                        let minimized = IsIconic(hwnd) != 0;
                        // Skip splash screens, popups, and DaVinci Resolve's centered Project
                        // Manager (Start Page) dialog so docking only attaches to real workspaces.
                        if !minimized {
                            if w < 800 || h < 500 {
                                return 1;
                            }
                            if host == HostApp::DaVinciResolve {
                                let title_low = window_title(hwnd).to_lowercase();
                                if title_low.contains("project manager") {
                                    return 1;
                                }
                                if let Some((ml, _, mr, _)) = monitor_rect(hwnd) {
                                    let mon_w = (mr - ml).max(1) as i64;
                                    if w * 10 < mon_w * 7 {
                                        return 1;
                                    }
                                }
                            }
                        }
                        let area = if minimized { 1 } else { w * h };
                        let best = &mut *(lparam as *mut SearchBest);
                        if area > best.area {
                            best.area = area;
                            best.hwnd = hwnd;
                            best.host = host;
                        }
                    }
                }
            }
            1
        }
    }

    pub fn find_host_window() -> Option<(HostApp, *mut c_void)> {
        let mut best = SearchBest {
            hwnd: std::ptr::null_mut(),
            host: HostApp::PremierePro,
            area: 0,
        };
        unsafe {
            EnumWindows(enum_ppro_cb, (&mut best as *mut SearchBest) as isize);
        }
        if best.hwnd.is_null() {
            None
        } else {
            Some((best.host, best.hwnd))
        }
    }

    pub fn find_premiere_window() -> Option<*mut c_void> {
        find_host_window().map(|(_, h)| h)
    }

    pub fn is_any_host_installed() -> bool {
        if is_premiere_installed() {
            return true;
        }
        for var in ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"] {
            if let Ok(base) = std::env::var(var) {
                let adobe = std::path::Path::new(&base).join("Adobe");
                if let Ok(entries) = std::fs::read_dir(&adobe) {
                    for e in entries.flatten() {
                        let name = e.file_name().to_string_lossy().to_lowercase();
                        if name.contains("after effects") {
                            return true;
                        }
                    }
                }
                let bm = std::path::Path::new(&base)
                    .join("Blackmagic Design")
                    .join("DaVinci Resolve")
                    .join("Resolve.exe");
                if bm.is_file() {
                    return true;
                }
            }
        }
        false
    }

    pub fn copy_text_to_clipboard(text: &str) -> Result<(), String> {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "user32")]
        extern "system" {
            fn OpenClipboard(hwnd: *mut c_void) -> i32;
            fn CloseClipboard() -> i32;
            fn EmptyClipboard() -> i32;
            fn SetClipboardData(format: u32, mem: *mut c_void) -> *mut c_void;
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GlobalAlloc(flags: u32, bytes: usize) -> *mut c_void;
            fn GlobalLock(mem: *mut c_void) -> *mut c_void;
            fn GlobalUnlock(mem: *mut c_void) -> i32;
            fn GlobalFree(mem: *mut c_void) -> *mut c_void;
        }
        const CF_UNICODETEXT: u32 = 13;
        const GMEM_MOVEABLE: u32 = 0x0002;
        let wide: Vec<u16> = std::ffi::OsStr::new(text)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let bytes = wide.len() * 2;
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return Err("Clipboard is busy".into());
            }
            EmptyClipboard();
            let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes);
            if hmem.is_null() {
                CloseClipboard();
                return Err("Out of memory".into());
            }
            let ptr = GlobalLock(hmem);
            if ptr.is_null() {
                GlobalFree(hmem);
                CloseClipboard();
                return Err("Failed to lock clipboard memory".into());
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr() as *const u8, ptr as *mut u8, bytes);
            GlobalUnlock(hmem);
            if SetClipboardData(CF_UNICODETEXT, hmem).is_null() {
                GlobalFree(hmem);
                CloseClipboard();
                return Err("Failed to write clipboard".into());
            }
            CloseClipboard();
            Ok(())
        }
    }

    pub fn paste_text_from_clipboard() -> Option<String> {
        #[link(name = "user32")]
        extern "system" {
            fn OpenClipboard(hwnd: *mut c_void) -> i32;
            fn CloseClipboard() -> i32;
            fn GetClipboardData(format: u32) -> *mut c_void;
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GlobalLock(mem: *mut c_void) -> *mut c_void;
            fn GlobalUnlock(mem: *mut c_void) -> i32;
            fn GlobalSize(mem: *mut c_void) -> usize;
        }
        const CF_UNICODETEXT: u32 = 13;
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return None;
            }
            let hmem = GetClipboardData(CF_UNICODETEXT);
            let out = if !hmem.is_null() {
                let bytes = GlobalSize(hmem);
                let ptr = GlobalLock(hmem) as *const u16;
                let text = if !ptr.is_null() && bytes >= 2 {
                    let max_u16 = (bytes / 2).min(64 * 1024);
                    let slice = std::slice::from_raw_parts(ptr, max_u16);
                    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
                    Some(OsString::from_wide(&slice[..end]).to_string_lossy().to_string())
                } else {
                    None
                };
                if !ptr.is_null() {
                    GlobalUnlock(hmem);
                }
                text
            } else {
                None
            };
            CloseClipboard();
            out
        }
    }

    struct SearchSelf {
        pid: u32,
        hwnd: *mut c_void,
    }

    extern "system" fn enum_self_cb(hwnd: *mut c_void, lparam: isize) -> i32 {
        unsafe {
            let st = &mut *(lparam as *mut SearchSelf);
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == st.pid {
                let mut buf = [0u16; 64];
                let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), 64);
                if len > 0 {
                    let os_title = OsString::from_wide(&buf[..len as usize]);
                    if os_title.to_string_lossy() == "PPSidecar" {
                        st.hwnd = hwnd;
                        return 0;
                    }
                }
            }
            1
        }
    }

    #[link(name = "user32")]
    extern "system" {
        fn LoadImageW(
            hinst: *mut c_void,
            name: *const u16,
            r#type: u32,
            cx: i32,
            cy: i32,
            fu_load: u32,
        ) -> *mut c_void;
        fn SendMessageW(hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> isize;
    }

    const IMAGE_ICON: u32 = 1;
    const LR_LOADFROMFILE: u32 = 0x0010;
    const WM_SETICON: u32 = 0x0080;
    const ICON_SMALL: usize = 0;
    const ICON_BIG: usize = 1;

    pub fn set_window_icon_from_ico(hwnd: *mut c_void, ico_bytes: &[u8]) {
        if hwnd.is_null() {
            return;
        }
        let icon_path = std::env::var_os("LOCALAPPDATA")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("ASDK")
            .join("PPSidecar")
            .join("app-icon.ico");
        if let Some(parent) = icon_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if std::fs::write(&icon_path, ico_bytes).is_err() {
            return;
        }
        let wide = to_wide_null(&icon_path.to_string_lossy());
        unsafe {
            let small = LoadImageW(
                std::ptr::null_mut(),
                wide.as_ptr(),
                IMAGE_ICON,
                16,
                16,
                LR_LOADFROMFILE,
            );
            let big = LoadImageW(
                std::ptr::null_mut(),
                wide.as_ptr(),
                IMAGE_ICON,
                48,
                48,
                LR_LOADFROMFILE,
            );
            if !small.is_null() {
                SendMessageW(hwnd, WM_SETICON, ICON_SMALL, small as isize);
            }
            if !big.is_null() {
                SendMessageW(hwnd, WM_SETICON, ICON_BIG, big as isize);
            }
        }
    }

    pub fn is_premiere_installed() -> bool {
        if find_premiere_window().is_some() {
            return true;
        }
        // Check standard Adobe install directories
        for env_key in ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"] {
            if let Some(base) = std::env::var_os(env_key) {
                let adobe_dir = std::path::PathBuf::from(base).join("Adobe");
                if let Ok(entries) = std::fs::read_dir(&adobe_dir) {
                    for entry in entries.flatten() {
                        let name = entry.file_name().to_string_lossy().to_lowercase();
                        if name.starts_with("adobe premiere pro") {
                            let exe = entry.path().join("Adobe Premiere Pro.exe");
                            if exe.is_file() {
                                return true;
                            }
                        }
                    }
                }
            }
        }
        // Fallback: check HKLM Adobe Premiere Pro registry keys
        const HKEY_LOCAL_MACHINE: *mut c_void = -2147483646isize as *mut c_void;
        for sub in [
            "SOFTWARE\\Adobe\\Premiere Pro",
            "SOFTWARE\\WOW6432Node\\Adobe\\Premiere Pro",
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths\\Adobe Premiere Pro.exe",
        ] {
            let wide = to_wide_null(sub);
            let mut hkey: *mut c_void = std::ptr::null_mut();
            unsafe {
                if RegOpenKeyExW(HKEY_LOCAL_MACHINE, wide.as_ptr(), 0, KEY_QUERY_VALUE, &mut hkey)
                    == ERROR_SUCCESS
                {
                    RegCloseKey(hkey);
                    return true;
                }
            }
        }
        false
    }

    pub fn enable_csxs_player_debug_mode() -> Result<(), String> {
        const REG_OPTION_NON_VOLATILE: u32 = 0;
        extern "system" {
            #[link_name = "RegCreateKeyExW"]
            fn reg_create_key_ex_w(
                hkey: *mut c_void,
                sub_key: *const u16,
                reserved: u32,
                class: *const u16,
                options: u32,
                sam_desired: u32,
                security_attrs: *mut c_void,
                phk_result: *mut *mut c_void,
                disposition: *mut u32,
            ) -> i32;
        }
        let val_name = to_wide_null("PlayerDebugMode");
        let val_data = to_wide_null("1");
        let val_bytes = (val_data.len() * 2) as u32;
        for ver in ["10", "11", "12", "13", "14", "15"] {
            let sub = to_wide_null(&format!("Software\\Adobe\\CSXS.{ver}"));
            let mut hkey: *mut c_void = std::ptr::null_mut();
            unsafe {
                let st = reg_create_key_ex_w(
                    HKEY_CURRENT_USER,
                    sub.as_ptr(),
                    0,
                    std::ptr::null(),
                    REG_OPTION_NON_VOLATILE,
                    KEY_SET_VALUE,
                    std::ptr::null_mut(),
                    &mut hkey,
                    std::ptr::null_mut(),
                );
                if st == ERROR_SUCCESS {
                    let _ = RegSetValueExW(
                        hkey,
                        val_name.as_ptr(),
                        0,
                        REG_SZ,
                        val_data.as_ptr() as *const u8,
                        val_bytes,
                    );
                    RegCloseKey(hkey);
                }
            }
        }
        Ok(())
    }

    pub fn find_self_window() -> Option<*mut c_void> {
        let mut st = SearchSelf {
            pid: unsafe { GetCurrentProcessId() },
            hwnd: std::ptr::null_mut(),
        };
        unsafe {
            EnumWindows(enum_self_cb, (&mut st as *mut SearchSelf) as isize);
        }
        if st.hwnd.is_null() { None } else { Some(st.hwnd) }
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn RegOpenKeyExW(
            hkey: *mut c_void,
            sub_key: *const u16,
            options: u32,
            sam_desired: u32,
            phk_result: *mut *mut c_void,
        ) -> i32;
        fn RegQueryValueExW(
            hkey: *mut c_void,
            value_name: *const u16,
            reserved: *mut u32,
            lp_type: *mut u32,
            lp_data: *mut u8,
            lpcb_data: *mut u32,
        ) -> i32;
        fn RegSetValueExW(
            hkey: *mut c_void,
            value_name: *const u16,
            reserved: u32,
            dw_type: u32,
            lp_data: *const u8,
            cb_data: u32,
        ) -> i32;
        fn RegDeleteValueW(hkey: *mut c_void, value_name: *const u16) -> i32;
        fn RegCloseKey(hkey: *mut c_void) -> i32;
    }

    const HKEY_CURRENT_USER: *mut c_void = -2147483647isize as *mut c_void;
    const KEY_QUERY_VALUE: u32 = 0x0001;
    const KEY_SET_VALUE: u32 = 0x0002;
    const REG_SZ: u32 = 1;
    const ERROR_SUCCESS: i32 = 0;
    const ERROR_FILE_NOT_FOUND: i32 = 2;

    const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    const RUN_VALUE: &str = "PPSidecar";

    fn to_wide_null(s: &str) -> Vec<u16> {
        let mut v: Vec<u16> = s.encode_utf16().collect();
        v.push(0);
        v
    }

    pub fn get_run_at_startup() -> bool {
        let subkey = to_wide_null(RUN_SUBKEY);
        let name = to_wide_null(RUN_VALUE);
        let mut hkey: *mut c_void = std::ptr::null_mut();
        unsafe {
            if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_QUERY_VALUE, &mut hkey)
                != ERROR_SUCCESS
            {
                return false;
            }
            let mut size: u32 = 0;
            let status = RegQueryValueExW(
                hkey,
                name.as_ptr(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut size,
            );
            RegCloseKey(hkey);
            status == ERROR_SUCCESS && size > 0
        }
    }

    pub fn set_run_at_startup(enabled: bool) -> Result<(), String> {
        let subkey = to_wide_null(RUN_SUBKEY);
        let name = to_wide_null(RUN_VALUE);
        let mut hkey: *mut c_void = std::ptr::null_mut();
        unsafe {
            let open = RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_SET_VALUE, &mut hkey);
            if open != ERROR_SUCCESS {
                return Err(format!("Cannot open Run registry key (code {open})"));
            }
            let res = if enabled {
                let exe = std::env::current_exe().map_err(|e| {
                    RegCloseKey(hkey);
                    e.to_string()
                })?;
                let cmd = format!("\"{}\" --hidden", exe.display());
                let wide = to_wide_null(&cmd);
                let bytes = (wide.len() * 2) as u32;
                let st = RegSetValueExW(
                    hkey,
                    name.as_ptr(),
                    0,
                    REG_SZ,
                    wide.as_ptr() as *const u8,
                    bytes,
                );
                if st == ERROR_SUCCESS {
                    Ok(())
                } else {
                    Err(format!("Cannot write Run registry value (code {st})"))
                }
            } else {
                let st = RegDeleteValueW(hkey, name.as_ptr());
                if st == ERROR_SUCCESS || st == ERROR_FILE_NOT_FOUND {
                    Ok(())
                } else {
                    Err(format!("Cannot remove Run registry value (code {st})"))
                }
            };
            RegCloseKey(hkey);
            res
        }
    }

    pub fn open_external_url(url: &str) -> Result<(), String> {
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return Err("Only HTTP(S) links are supported".into());
        }
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("rundll32.exe")
            .args(["url.dll,FileProtocolHandler", url])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Failed to open link: {e}"))
    }

    pub struct SingleInstanceGuard(*mut c_void);

    impl Drop for SingleInstanceGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    extern "system" {
        fn CreateMutexW(
            attrs: *mut c_void,
            initial_owner: i32,
            name: *const u16,
        ) -> *mut c_void;
        fn GetLastError() -> u32;
    }

    const ERROR_ALREADY_EXISTS: u32 = 183;

    /// Returns `Some(guard)` for the first running instance, or `None` if another
    /// instance is already active (in which case its window is brought to front).
    pub fn acquire_single_instance_lock() -> Option<SingleInstanceGuard> {
        let name = to_wide_null("Local\\ASDK.PPSidecar.SingleInstance");
        unsafe {
            let handle = CreateMutexW(std::ptr::null_mut(), 0, name.as_ptr());
            if handle.is_null() {
                return Some(SingleInstanceGuard(std::ptr::null_mut()));
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(handle);
                focus_existing_instance();
                return None;
            }
            Some(SingleInstanceGuard(handle))
        }
    }

    struct SearchOther {
        self_pid: u32,
        hwnd: *mut c_void,
    }

    extern "system" fn enum_other_self_cb(hwnd: *mut c_void, lparam: isize) -> i32 {
        unsafe {
            let st = &mut *(lparam as *mut SearchOther);
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid != st.self_pid {
                let mut buf = [0u16; 64];
                let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), 64);
                if len > 0 {
                    let os_title = OsString::from_wide(&buf[..len as usize]);
                    if os_title.to_string_lossy() == "PPSidecar" {
                        st.hwnd = hwnd;
                        return 0;
                    }
                }
            }
            1
        }
    }

    pub fn focus_existing_instance() {
        let mut st = SearchOther {
            self_pid: unsafe { GetCurrentProcessId() },
            hwnd: std::ptr::null_mut(),
        };
        unsafe {
            EnumWindows(enum_other_self_cb, (&mut st as *mut SearchOther) as isize);
        }
        if !st.hwnd.is_null() {
            focus_window(st.hwnd);
        }
    }

    #[repr(C)]
    struct OpenFileNameW {
        l_struct_size: u32,
        hwnd_owner: *mut c_void,
        h_instance: *mut c_void,
        lpstr_filter: *const u16,
        lpstr_custom_filter: *mut u16,
        n_max_cust_filter: u32,
        n_filter_index: u32,
        lpstr_file: *mut u16,
        n_max_file: u32,
        lpstr_file_title: *mut u16,
        n_max_file_title: u32,
        lpstr_initial_dir: *const u16,
        lpstr_title: *const u16,
        flags: u32,
        n_file_offset: u16,
        n_file_extension: u16,
        lpstr_def_ext: *const u16,
        l_cust_data: isize,
        lpfn_hook: *mut c_void,
        lp_template_name: *const u16,
        pv_reserved: *mut c_void,
        dw_reserved: u32,
        flags_ex: u32,
    }

    #[link(name = "comdlg32")]
    extern "system" {
        fn GetOpenFileNameW(lpofn: *mut OpenFileNameW) -> i32;
    }

    pub fn pick_exe_file(owner_hwnd: Option<*mut c_void>) -> Option<std::path::PathBuf> {
        const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
        const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
        const OFN_NOCHANGEDIR: u32 = 0x0000_0008;

        let mut file_buf = vec![0u16; 1024];
        let mut filter: Vec<u16> = "Applications (*.exe)\0*.exe\0All Files (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
        let title = to_wide_null("Select application executable");
        let mut ofn = OpenFileNameW {
            l_struct_size: std::mem::size_of::<OpenFileNameW>() as u32,
            hwnd_owner: owner_hwnd.unwrap_or(std::ptr::null_mut()),
            h_instance: std::ptr::null_mut(),
            lpstr_filter: filter.as_mut_ptr(),
            lpstr_custom_filter: std::ptr::null_mut(),
            n_max_cust_filter: 0,
            n_filter_index: 1,
            lpstr_file: file_buf.as_mut_ptr(),
            n_max_file: file_buf.len() as u32,
            lpstr_file_title: std::ptr::null_mut(),
            n_max_file_title: 0,
            lpstr_initial_dir: std::ptr::null(),
            lpstr_title: title.as_ptr(),
            flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
            n_file_offset: 0,
            n_file_extension: 0,
            lpstr_def_ext: std::ptr::null(),
            l_cust_data: 0,
            lpfn_hook: std::ptr::null_mut(),
            lp_template_name: std::ptr::null(),
            pv_reserved: std::ptr::null_mut(),
            dw_reserved: 0,
            flags_ex: 0,
        };
        if unsafe { GetOpenFileNameW(&mut ofn) } == 0 {
            return None;
        }
        let end = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
        if end == 0 {
            return None;
        }
        Some(std::path::PathBuf::from(OsString::from_wide(&file_buf[..end])))
    }

    pub fn pick_cookies_txt_file(owner_hwnd: Option<*mut c_void>) -> Option<std::path::PathBuf> {
        const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
        const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
        const OFN_NOCHANGEDIR: u32 = 0x0000_0008;

        let mut file_buf = vec![0u16; 1024];
        let mut filter: Vec<u16> = "Cookie Files (*.txt)\0*.txt\0All Files (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
        let title = to_wide_null("Import cookies.txt");
        let mut ofn = OpenFileNameW {
            l_struct_size: std::mem::size_of::<OpenFileNameW>() as u32,
            hwnd_owner: owner_hwnd.unwrap_or(std::ptr::null_mut()),
            h_instance: std::ptr::null_mut(),
            lpstr_filter: filter.as_mut_ptr(),
            lpstr_custom_filter: std::ptr::null_mut(),
            n_max_cust_filter: 0,
            n_filter_index: 1,
            lpstr_file: file_buf.as_mut_ptr(),
            n_max_file: file_buf.len() as u32,
            lpstr_file_title: std::ptr::null_mut(),
            n_max_file_title: 0,
            lpstr_initial_dir: std::ptr::null(),
            lpstr_title: title.as_ptr(),
            flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
            n_file_offset: 0,
            n_file_extension: 0,
            lpstr_def_ext: std::ptr::null(),
            l_cust_data: 0,
            lpfn_hook: std::ptr::null_mut(),
            lp_template_name: std::ptr::null(),
            pv_reserved: std::ptr::null_mut(),
            dw_reserved: 0,
            flags_ex: 0,
        };
        let ok = unsafe { GetOpenFileNameW(&mut ofn) };
        if ok == 0 {
            return None;
        }
        let end = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
        if end == 0 {
            return None;
        }
        Some(std::path::PathBuf::from(OsString::from_wide(&file_buf[..end])))
    }

    pub fn pick_image_file(owner_hwnd: Option<*mut c_void>) -> Option<std::path::PathBuf> {
        const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
        const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
        const OFN_NOCHANGEDIR: u32 = 0x0000_0008;

        let mut file_buf = vec![0u16; 1024];
        let mut filter: Vec<u16> =
            "Images (*.png;*.jpg;*.jpeg;*.webp;*.bmp)\0*.png;*.jpg;*.jpeg;*.webp;*.bmp\0All Files (*.*)\0*.*\0\0"
                .encode_utf16()
                .collect();
        let title = to_wide_null("Select image");
        let mut ofn = OpenFileNameW {
            l_struct_size: std::mem::size_of::<OpenFileNameW>() as u32,
            hwnd_owner: owner_hwnd.unwrap_or(std::ptr::null_mut()),
            h_instance: std::ptr::null_mut(),
            lpstr_filter: filter.as_mut_ptr(),
            lpstr_custom_filter: std::ptr::null_mut(),
            n_max_cust_filter: 0,
            n_filter_index: 1,
            lpstr_file: file_buf.as_mut_ptr(),
            n_max_file: file_buf.len() as u32,
            lpstr_file_title: std::ptr::null_mut(),
            n_max_file_title: 0,
            lpstr_initial_dir: std::ptr::null(),
            lpstr_title: title.as_ptr(),
            flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
            n_file_offset: 0,
            n_file_extension: 0,
            lpstr_def_ext: std::ptr::null(),
            l_cust_data: 0,
            lpfn_hook: std::ptr::null_mut(),
            lp_template_name: std::ptr::null(),
            pv_reserved: std::ptr::null_mut(),
            dw_reserved: 0,
            flags_ex: 0,
        };
        if unsafe { GetOpenFileNameW(&mut ofn) } == 0 {
            return None;
        }
        let end = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
        if end == 0 {
            return None;
        }
        Some(std::path::PathBuf::from(OsString::from_wide(&file_buf[..end])))
    }

    pub fn pick_video_files(owner_hwnd: Option<*mut c_void>) -> Vec<std::path::PathBuf> {
        const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
        const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
        const OFN_NOCHANGEDIR: u32 = 0x0000_0008;
        const OFN_ALLOWMULTISELECT: u32 = 0x0000_0200;
        const OFN_EXPLORER: u32 = 0x0008_0000;

        let mut file_buf = vec![0u16; 16384];
        let mut filter: Vec<u16> =
            "Video & Audio (*.mp4;*.mov;*.mkv;*.avi;*.webm;*.m4v;*.wmv;*.flv;*.gif;*.mp3;*.wav)\0*.mp4;*.mov;*.mkv;*.avi;*.webm;*.m4v;*.wmv;*.flv;*.gif;*.mp3;*.wav\0All Files (*.*)\0*.*\0\0"
                .encode_utf16()
                .collect();
        let title = to_wide_null("Select media");
        let mut ofn = OpenFileNameW {
            l_struct_size: std::mem::size_of::<OpenFileNameW>() as u32,
            hwnd_owner: owner_hwnd.unwrap_or(std::ptr::null_mut()),
            h_instance: std::ptr::null_mut(),
            lpstr_filter: filter.as_mut_ptr(),
            lpstr_custom_filter: std::ptr::null_mut(),
            n_max_cust_filter: 0,
            n_filter_index: 1,
            lpstr_file: file_buf.as_mut_ptr(),
            n_max_file: file_buf.len() as u32,
            lpstr_file_title: std::ptr::null_mut(),
            n_max_file_title: 0,
            lpstr_initial_dir: std::ptr::null(),
            lpstr_title: title.as_ptr(),
            flags: OFN_FILEMUSTEXIST
                | OFN_PATHMUSTEXIST
                | OFN_NOCHANGEDIR
                | OFN_ALLOWMULTISELECT
                | OFN_EXPLORER,
            n_file_offset: 0,
            n_file_extension: 0,
            lpstr_def_ext: std::ptr::null(),
            l_cust_data: 0,
            lpfn_hook: std::ptr::null_mut(),
            lp_template_name: std::ptr::null(),
            pv_reserved: std::ptr::null_mut(),
            dw_reserved: 0,
            flags_ex: 0,
        };
        if unsafe { GetOpenFileNameW(&mut ofn) } == 0 {
            return Vec::new();
        }
        // Parse single or null-separated multi-select buffer.
        let mut parts: Vec<String> = Vec::new();
        let mut start = 0usize;
        while start < file_buf.len() {
            if file_buf[start] == 0 {
                break;
            }
            let end = file_buf[start..]
                .iter()
                .position(|&c| c == 0)
                .map(|o| start + o)
                .unwrap_or(file_buf.len());
            parts.push(OsString::from_wide(&file_buf[start..end]).to_string_lossy().to_string());
            start = end + 1;
        }
        if parts.is_empty() {
            Vec::new()
        } else if parts.len() == 1 {
            vec![std::path::PathBuf::from(&parts[0])]
        } else {
            let dir = std::path::PathBuf::from(&parts[0]);
            parts[1..].iter().map(|f| dir.join(f)).collect()
        }
    }

    #[repr(C)]
    struct BrowseInfoW {
        hwnd_owner: *mut c_void,
        pidl_root: *mut c_void,
        psz_display_name: *mut u16,
        lpsz_title: *const u16,
        ul_flags: u32,
        lpfn: *mut c_void,
        l_param: isize,
        i_image: i32,
    }

    #[link(name = "shell32")]
    extern "system" {
        fn SHBrowseForFolderW(lpbi: *mut BrowseInfoW) -> *mut c_void;
        fn SHGetPathFromIDListW(pidl: *const c_void, psz_path: *mut u16) -> i32;
    }

    #[link(name = "ole32")]
    extern "system" {
        fn CoTaskMemFree(pv: *mut c_void);
    }

    pub fn pick_folder(owner_hwnd: Option<*mut c_void>, title: &str) -> Option<std::path::PathBuf> {
        const BIF_RETURNONLYFSDIRS: u32 = 0x0001;
        const BIF_NEWDIALOGSTYLE: u32 = 0x0040;
        const BIF_NONEWFOLDERBUTTON: u32 = 0x0200;

        let mut display = vec![0u16; 260];
        let title_w = to_wide_null(title);
        let mut bi = BrowseInfoW {
            hwnd_owner: owner_hwnd.unwrap_or(std::ptr::null_mut()),
            pidl_root: std::ptr::null_mut(),
            psz_display_name: display.as_mut_ptr(),
            lpsz_title: title_w.as_ptr(),
            ul_flags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE | BIF_NONEWFOLDERBUTTON,
            lpfn: std::ptr::null_mut(),
            l_param: 0,
            i_image: 0,
        };
        let pidl = unsafe { SHBrowseForFolderW(&mut bi) };
        if pidl.is_null() {
            return None;
        }
        let mut path_buf = vec![0u16; 1024];
        let ok = unsafe { SHGetPathFromIDListW(pidl, path_buf.as_mut_ptr()) };
        unsafe { CoTaskMemFree(pidl) };
        if ok == 0 {
            return None;
        }
        let end = path_buf.iter().position(|&c| c == 0).unwrap_or(path_buf.len());
        if end == 0 {
            return None;
        }
        Some(std::path::PathBuf::from(OsString::from_wide(&path_buf[..end])))
    }

    pub fn install_user_font(src: &std::path::Path, display_name: &str) -> Result<(), String> {
        let local = std::env::var_os("LOCALAPPDATA")
            .ok_or_else(|| "LOCALAPPDATA unavailable".to_string())?;
        let fonts_dir = std::path::PathBuf::from(local)
            .join("Microsoft")
            .join("Windows")
            .join("Fonts");
        std::fs::create_dir_all(&fonts_dir).map_err(|e| e.to_string())?;
        let file_name = src
            .file_name()
            .ok_or_else(|| "Invalid font filename".to_string())?;
        let dst = fonts_dir.join(file_name);
        std::fs::copy(src, &dst).map_err(|e| e.to_string())?;

        const REG_OPTION_NON_VOLATILE: u32 = 0;
        extern "system" {
            #[link_name = "RegCreateKeyExW"]
            fn reg_create_key_ex_w(
                hkey: *mut c_void,
                sub_key: *const u16,
                reserved: u32,
                class: *const u16,
                options: u32,
                sam_desired: u32,
                security_attrs: *mut c_void,
                phk_result: *mut *mut c_void,
                disposition: *mut u32,
            ) -> i32;
            fn PostMessageW(hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> i32;
        }
        #[link(name = "gdi32")]
        extern "system" {
            fn AddFontResourceW(name: *const u16) -> i32;
        }

        let sub = to_wide_null("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Fonts");
        let val_name = to_wide_null(display_name);
        let dst_wide = to_wide_null(&dst.to_string_lossy());
        let mut hkey: *mut c_void = std::ptr::null_mut();
        unsafe {
            let st = reg_create_key_ex_w(
                HKEY_CURRENT_USER,
                sub.as_ptr(),
                0,
                std::ptr::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                std::ptr::null_mut(),
                &mut hkey,
                std::ptr::null_mut(),
            );
            if st != ERROR_SUCCESS {
                return Err(format!("Registry error ({st})"));
            }
            let st2 = RegSetValueExW(
                hkey,
                val_name.as_ptr(),
                0,
                REG_SZ,
                dst_wide.as_ptr() as *const u8,
                (dst_wide.len() * 2) as u32,
            );
            RegCloseKey(hkey);
            if st2 != ERROR_SUCCESS {
                return Err(format!("Font register error ({st2})"));
            }
            let _ = AddFontResourceW(dst_wide.as_ptr());
            const HWND_BROADCAST: *mut c_void = 0xffffisize as *mut c_void;
            const WM_FONTCHANGE: u32 = 0x001D;
            let _ = PostMessageW(HWND_BROADCAST, WM_FONTCHANGE, 0, 0);
        }
        Ok(())
    }

    /// Rasterizes a text sample in an in-memory TTF/OTF font using Windows GDI grayscale
    /// antialiasing (`ANTIALIASED_QUALITY`), returning crisp white-on-transparent straight RGBA
    /// PNG bytes along with the pixel `(width, height)`. Never touches system font tables.
    pub fn render_font_preview_png(
        font_bytes: &[u8],
        family_name: &str,
        sample_text: &str,
        font_px: i32,
        weight: u16,
        italic: bool,
    ) -> Result<(Vec<u8>, u32, u32), String> {
        #[repr(C)]
        struct BitmapInfoHeader {
            bi_size: u32,
            bi_width: i32,
            bi_height: i32,
            bi_planes: u16,
            bi_bit_count: u16,
            bi_compression: u32,
            bi_size_image: u32,
            bi_x_pels_per_meter: i32,
            bi_y_pels_per_meter: i32,
            bi_clr_used: u32,
            bi_clr_important: u32,
        }
        #[repr(C)]
        struct BitmapInfo {
            bmi_header: BitmapInfoHeader,
            bmi_colors: [u32; 1],
        }
        #[repr(C)]
        struct GdiSize {
            cx: i32,
            cy: i32,
        }
        #[link(name = "gdi32")]
        extern "system" {
            fn AddFontMemResourceEx(
                pb_font: *const c_void,
                cb_font: u32,
                pdv: *mut c_void,
                pc_fonts: *mut u32,
            ) -> *mut c_void;
            fn RemoveFontMemResourceEx(h: *mut c_void) -> i32;
            fn CreateCompatibleDC(hdc: *mut c_void) -> *mut c_void;
            fn DeleteDC(hdc: *mut c_void) -> i32;
            fn CreateDIBSection(
                hdc: *mut c_void,
                pbmi: *const BitmapInfo,
                usage: u32,
                ppv_bits: *mut *mut c_void,
                hsection: *mut c_void,
                offset: u32,
            ) -> *mut c_void;
            fn SelectObject(hdc: *mut c_void, h: *mut c_void) -> *mut c_void;
            fn DeleteObject(ho: *mut c_void) -> i32;
            fn CreateFontW(
                c_height: i32,
                c_width: i32,
                c_escapement: i32,
                c_orientation: i32,
                c_weight: i32,
                b_italic: u32,
                b_underline: u32,
                b_strike_out: u32,
                i_char_set: u32,
                i_out_precision: u32,
                i_clip_precision: u32,
                i_quality: u32,
                i_pitch_and_family: u32,
                psz_face_name: *const u16,
            ) -> *mut c_void;
            fn SetTextColor(hdc: *mut c_void, color: u32) -> u32;
            fn SetBkMode(hdc: *mut c_void, mode: i32) -> i32;
            fn GetTextExtentPoint32W(
                hdc: *mut c_void,
                lp_string: *const u16,
                c: i32,
                psizl: *mut GdiSize,
            ) -> i32;
            fn ExtTextOutW(
                hdc: *mut c_void,
                x: i32,
                y: i32,
                options: u32,
                lprect: *const c_void,
                lp_string: *const u16,
                c: u32,
                lp_dx: *const i32,
            ) -> i32;
        }

        if font_bytes.is_empty() || sample_text.is_empty() {
            return Err("Empty font or text".into());
        }
        let px = font_px.clamp(12, 160);
        let text_w: Vec<u16> = sample_text.encode_utf16().collect();
        let face_w = to_wide_null(family_name);

        unsafe {
            let mut count: u32 = 0;
            let mem_handle = AddFontMemResourceEx(
                font_bytes.as_ptr() as *const c_void,
                font_bytes.len() as u32,
                std::ptr::null_mut(),
                &mut count,
            );
            if mem_handle.is_null() {
                return Err("Failed to load font preview".into());
            }

            let hdc = CreateCompatibleDC(std::ptr::null_mut());
            if hdc.is_null() {
                let _ = RemoveFontMemResourceEx(mem_handle);
                return Err("Failed to create DC".into());
            }

            const ANTIALIASED_QUALITY: u32 = 4;
            const TRANSPARENT: i32 = 1;
            const DEFAULT_CHARSET: u32 = 1;
            const OUT_TT_ONLY_PRECIS: u32 = 7;

            let hfont = CreateFontW(
                -px,
                0,
                0,
                0,
                weight as i32,
                u32::from(italic),
                0,
                0,
                DEFAULT_CHARSET,
                OUT_TT_ONLY_PRECIS,
                0,
                ANTIALIASED_QUALITY,
                0,
                face_w.as_ptr(),
            );
            if hfont.is_null() {
                let _ = DeleteDC(hdc);
                let _ = RemoveFontMemResourceEx(mem_handle);
                return Err("Failed to create font".into());
            }
            let old_font = SelectObject(hdc, hfont);

            let mut sz = GdiSize { cx: 0, cy: 0 };
            let _ = GetTextExtentPoint32W(hdc, text_w.as_ptr(), text_w.len() as i32, &mut sz);
            let pad_x = (px / 3).max(12);
            let pad_y = (px / 2).max(16);
            let w = (sz.cx + pad_x * 2).clamp(32, 1600) as usize;
            let h = (sz.cy.max(px) + pad_y * 2).clamp(24, 360) as usize;

            let bmi = BitmapInfo {
                bmi_header: BitmapInfoHeader {
                    bi_size: std::mem::size_of::<BitmapInfoHeader>() as u32,
                    bi_width: w as i32,
                    bi_height: -(h as i32), // top-down DIB
                    bi_planes: 1,
                    bi_bit_count: 32,
                    bi_compression: 0, // BI_RGB
                    bi_size_image: (w * h * 4) as u32,
                    bi_x_pels_per_meter: 0,
                    bi_y_pels_per_meter: 0,
                    bi_clr_used: 0,
                    bi_clr_important: 0,
                },
                bmi_colors: [0],
            };

            let mut bits_ptr: *mut c_void = std::ptr::null_mut();
            let hbmp = CreateDIBSection(
                hdc,
                &bmi,
                0, // DIB_RGB_COLORS
                &mut bits_ptr,
                std::ptr::null_mut(),
                0,
            );
            if hbmp.is_null() || bits_ptr.is_null() {
                SelectObject(hdc, old_font);
                let _ = DeleteObject(hfont);
                let _ = DeleteDC(hdc);
                let _ = RemoveFontMemResourceEx(mem_handle);
                return Err("Failed to allocate bitmap".into());
            }

            let old_bmp = SelectObject(hdc, hbmp);
            let pixels = std::slice::from_raw_parts_mut(bits_ptr as *mut u8, w * h * 4);
            pixels.fill(0);

            let _ = SetBkMode(hdc, TRANSPARENT);
            let _ = SetTextColor(hdc, 0x00FF_FFFF); // white
            let _ = ExtTextOutW(
                hdc,
                pad_x,
                pad_y,
                0,
                std::ptr::null(),
                text_w.as_ptr(),
                text_w.len() as u32,
                std::ptr::null(),
            );

            // Compute tight bounding box of inked pixels.
            let mut min_x = w;
            let mut max_x = 0usize;
            let mut min_y = h;
            let mut max_y = 0usize;
            for y in 0..h {
                let row_off = y * w * 4;
                for x in 0..w {
                    let i = row_off + x * 4;
                    let cov = pixels[i].max(pixels[i + 1]).max(pixels[i + 2]);
                    if cov > 2 {
                        if x < min_x { min_x = x; }
                        if x > max_x { max_x = x; }
                        if y < min_y { min_y = y; }
                        if y > max_y { max_y = y; }
                    }
                }
            }

            let res = if min_x > max_x || min_y > max_y {
                Err("Empty font render".into())
            } else {
                let m_x = 2usize;
                let m_y = 2usize;
                let cx0 = min_x.saturating_sub(m_x);
                let cx1 = (max_x + 1 + m_x).min(w);
                let cy0 = min_y.saturating_sub(m_y);
                let cy1 = (max_y + 1 + m_y).min(h);
                let out_w = (cx1 - cx0) as u32;
                let out_h = (cy1 - cy0) as u32;

                let mut rgba = Vec::with_capacity((out_w * out_h * 4) as usize);
                for y in cy0..cy1 {
                    let row_off = y * w * 4;
                    for x in cx0..cx1 {
                        let i = row_off + x * 4;
                        let cov = pixels[i].max(pixels[i + 1]).max(pixels[i + 2]);
                        rgba.push(255);
                        rgba.push(255);
                        rgba.push(255);
                        rgba.push(cov);
                    }
                }

                let mut png_bytes = Vec::new();
                let mut enc = png::Encoder::new(&mut png_bytes, out_w, out_h);
                enc.set_color(png::ColorType::Rgba);
                enc.set_depth(png::BitDepth::Eight);
                match enc.write_header().and_then(|mut wr| wr.write_image_data(&rgba)) {
                    Ok(()) => Ok((png_bytes, out_w, out_h)),
                    Err(e) => Err(format!("PNG encode error: {e}")),
                }
            };

            SelectObject(hdc, old_bmp);
            SelectObject(hdc, old_font);
            let _ = DeleteObject(hbmp);
            let _ = DeleteObject(hfont);
            let _ = DeleteDC(hdc);
            let _ = RemoveFontMemResourceEx(mem_handle);
            res
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::ffi::c_void;
    pub fn set_corner_preference_round(_: *mut c_void) {}
    pub fn foreground_exe_name() -> Option<String> { None }
    pub fn cursor_pos() -> Option<(i32, i32)> { None }
    pub fn is_valid_window(_: *mut c_void) -> bool { false }
    pub fn is_valid_visible_window(_: *mut c_void) -> bool { false }
    pub fn is_window_visible(_: *mut c_void) -> bool { true }
    pub fn set_window_visible(_: *mut c_void, _: bool) {}
    pub fn focus_window(_: *mut c_void) {}
    pub fn set_always_on_top(_: *mut c_void, _: bool) {}
    pub fn window_dpi_scale(_: *mut c_void) -> f64 { 1.0 }
    pub fn window_rect(_: *mut c_void) -> Option<(i32, i32, i32, i32)> { None }
    pub fn extended_window_rect(_: *mut c_void) -> Option<(i32, i32, i32, i32)> { None }
    pub fn monitor_rect(_: *mut c_void) -> Option<(i32, i32, i32, i32)> { None }
    pub fn set_window_rect(_: *mut c_void, _: i32, _: i32, _: i32, _: i32) {}
    pub fn is_minimized(_: *mut c_void) -> bool { false }
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum HostApp {
        PremierePro,
        AfterEffects,
        DaVinciResolve,
    }
    impl HostApp {
        #[allow(dead_code)]
        pub fn label(self) -> &'static str { "Premiere Pro" }
    }
    #[derive(Debug, Clone)]
    pub struct TargetAppMatch {
        pub name: String,
        #[allow(dead_code)]
        pub exe: String,
        pub hwnd: *mut c_void,
    }
    #[derive(Debug, Clone)]
    pub struct RunningApp {
        pub name: String,
        pub exe: String,
        pub title: String,
        pub exe_path: String,
    }
    pub fn find_target_window(_: &[crate::config::TargetApp]) -> Option<TargetAppMatch> { None }
    pub fn list_running_apps() -> Vec<RunningApp> { Vec::new() }
    pub fn extract_exe_icon_png(_: &str, _: &[RunningApp]) -> Option<Vec<u8>> { None }
    pub fn pick_exe_file(_: Option<*mut c_void>) -> Option<std::path::PathBuf> { None }
    pub fn find_host_window() -> Option<(HostApp, *mut c_void)> { None }
    pub fn find_premiere_window() -> Option<*mut c_void> { None }
    pub fn is_any_host_installed() -> bool { false }
    pub fn copy_text_to_clipboard(_: &str) -> Result<(), String> { Ok(()) }
    pub fn paste_text_from_clipboard() -> Option<String> { None }
    pub fn find_self_window() -> Option<*mut c_void> { None }
    pub fn get_run_at_startup() -> bool { false }
    pub fn set_window_icon_from_ico(_: *mut c_void, _: &[u8]) {}
    pub fn is_premiere_installed() -> bool { false }
    pub fn enable_csxs_player_debug_mode() -> Result<(), String> { Ok(()) }
    pub fn set_run_at_startup(_: bool) -> Result<(), String> { Ok(()) }
    pub fn open_external_url(_: &str) -> Result<(), String> { Ok(()) }
    pub struct SingleInstanceGuard;
    pub fn acquire_single_instance_lock() -> Option<SingleInstanceGuard> { Some(SingleInstanceGuard) }
    pub fn focus_existing_instance() {}
    pub fn pick_cookies_txt_file(_: Option<*mut c_void>) -> Option<std::path::PathBuf> { None }
    pub fn pick_image_file(_: Option<*mut c_void>) -> Option<std::path::PathBuf> { None }
    pub fn pick_video_files(_: Option<*mut c_void>) -> Vec<std::path::PathBuf> { Vec::new() }
    pub fn pick_folder(_: Option<*mut c_void>, _: &str) -> Option<std::path::PathBuf> { None }
    pub fn install_user_font(_: &std::path::Path, _: &str) -> Result<(), String> {
        Err("Windows only".into())
    }
    pub fn render_font_preview_png(
        _: &[u8],
        _: &str,
        _: &str,
        _: i32,
        _: u16,
        _: bool,
    ) -> Result<(Vec<u8>, u32, u32), String> {
        Err("Windows only".into())
    }
}

pub use imp::*;
