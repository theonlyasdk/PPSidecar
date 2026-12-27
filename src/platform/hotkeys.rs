use crate::config::ShortcutAction;
use std::collections::HashMap;
use std::sync::mpsc;

#[derive(Debug, Clone)]
pub enum HotkeyCommand {
    Update(HashMap<ShortcutAction, String>),
    Shutdown,
}

#[derive(Debug, Clone)]
pub enum HotkeyEvent {
    Triggered(ShortcutAction),
    RegisterFailed {
        action: ShortcutAction,
        chord: String,
    },
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::ffi::c_void;
    use std::thread;

    const WM_HOTKEY: u32 = 0x0312;
    const WM_APP_RELOAD: u32 = 0x8000 + 42;
    const WM_QUIT: u32 = 0x0012;

    const MOD_ALT: u32 = 0x0001;
    const MOD_CONTROL: u32 = 0x0002;
    const MOD_SHIFT: u32 = 0x0004;
    const MOD_WIN: u32 = 0x0008;
    const MOD_NOREPEAT: u32 = 0x4000;

    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    struct Msg {
        hwnd: *mut c_void,
        message: u32,
        wparam: usize,
        lparam: isize,
        time: u32,
        pt: Point,
        l_private: u32,
    }

    #[link(name = "user32")]
    extern "system" {
        fn RegisterHotKey(hwnd: *mut c_void, id: i32, fs_modifiers: u32, vk: u32) -> i32;
        fn UnregisterHotKey(hwnd: *mut c_void, id: i32) -> i32;
        fn GetMessageW(msg: *mut Msg, hwnd: *mut c_void, min: u32, max: u32) -> i32;
        fn PeekMessageW(
            msg: *mut Msg,
            hwnd: *mut c_void,
            min: u32,
            max: u32,
            remove: u32,
        ) -> i32;
        fn PostThreadMessageW(id_thread: u32, msg: u32, wparam: usize, lparam: isize) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentThreadId() -> u32;
    }

    pub fn parse_chord_win32(chord: &str) -> Option<(u32, u32)> {
        let trimmed = chord.trim().to_lowercase();
        if trimmed.is_empty() {
            return None;
        }
        let mut mods = MOD_NOREPEAT;
        let mut key_part: Option<&str> = None;
        for part in trimmed.split('+').map(str::trim).filter(|p| !p.is_empty()) {
            match part {
                "ctrl" | "control" => mods |= MOD_CONTROL,
                "alt" | "option" => mods |= MOD_ALT,
                "shift" => mods |= MOD_SHIFT,
                "win" | "super" | "meta" | "cmd" => mods |= MOD_WIN,
                other => key_part = Some(other),
            }
        }
        let k = key_part?;
        let vk = match k {
            "space" => 0x20,
            "tab" => 0x09,
            "enter" | "return" => 0x0D,
            "esc" | "escape" => 0x1B,
            "backspace" => 0x08,
            "delete" | "del" => 0x2E,
            "insert" | "ins" => 0x2D,
            "home" => 0x24,
            "end" => 0x23,
            "pageup" | "pgup" => 0x21,
            "pagedown" | "pgdn" => 0x22,
            "left" => 0x25,
            "up" => 0x26,
            "right" => 0x27,
            "down" => 0x28,
            "," | "comma" => 0xBC,
            "." | "period" => 0xBE,
            "/" | "slash" => 0xBF,
            ";" | "semicolon" => 0xBA,
            "'" | "quote" => 0xDE,
            "[" | "bracketleft" => 0xDB,
            "]" | "bracketright" => 0xDD,
            "\\" | "backslash" => 0xDC,
            "-" | "minus" => 0xBD,
            "=" | "equal" => 0xBB,
            "`" | "backtick" | "grave" => 0xC0,
            s if s.starts_with('f') && s.len() >= 2 => {
                let n: u32 = s[1..].parse().ok()?;
                if (1..=24).contains(&n) {
                    0x70 + (n - 1)
                } else {
                    return None;
                }
            }
            s if s.len() == 1 => {
                let ch = s.chars().next()?.to_ascii_uppercase();
                if ch.is_ascii_uppercase() || ch.is_ascii_digit() {
                    ch as u32
                } else {
                    return None;
                }
            }
            _ => return None,
        };
        let is_fn = (0x70..=0x87).contains(&vk);
        if !is_fn && (mods & (MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_WIN)) == 0 {
            return None;
        }
        Some((mods, vk))
    }

    pub struct HotkeyManager {
        tx: mpsc::Sender<HotkeyCommand>,
        thread_id: u32,
    }

    impl HotkeyManager {
        pub fn start(
            initial: HashMap<ShortcutAction, String>,
            on_event: impl Fn(HotkeyEvent) + Send + Sync + 'static,
        ) -> Self {
            let (tx, rx) = mpsc::channel::<HotkeyCommand>();
            let (tid_tx, tid_rx) = mpsc::channel::<u32>();

            thread::spawn(move || unsafe {
                let mut msg = Msg {
                    hwnd: std::ptr::null_mut(),
                    message: 0,
                    wparam: 0,
                    lparam: 0,
                    time: 0,
                    pt: Point { x: 0, y: 0 },
                    l_private: 0,
                };
                // Ensure the thread message queue exists before sending thread_id back.
                let _ = PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, 0);
                let tid = GetCurrentThreadId();
                let _ = tid_tx.send(tid);

                let mut registered: HashMap<i32, ShortcutAction> = HashMap::new();
                let apply_map = |map: &HashMap<ShortcutAction, String>,
                                 registered: &mut HashMap<i32, ShortcutAction>| {
                    for id in registered.keys().copied() {
                        let _ = UnregisterHotKey(std::ptr::null_mut(), id);
                    }
                    registered.clear();
                    let mut next_id = 1i32;
                    for (action, chord) in map {
                        let trimmed = chord.trim();
                        if trimmed.is_empty() {
                            continue;
                        }
                        if let Some((mods, vk)) = parse_chord_win32(trimmed) {
                            let ok = RegisterHotKey(std::ptr::null_mut(), next_id, mods, vk);
                            if ok != 0 {
                                registered.insert(next_id, *action);
                            } else {
                                on_event(HotkeyEvent::RegisterFailed {
                                    action: *action,
                                    chord: trimmed.to_string(),
                                });
                            }
                            next_id += 1;
                        }
                    }
                };

                apply_map(&initial, &mut registered);

                loop {
                    let ret = GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0);
                    if ret <= 0 || msg.message == WM_QUIT {
                        break;
                    }
                    if msg.message == WM_HOTKEY {
                        let id = msg.wparam as i32;
                        if let Some(action) = registered.get(&id).copied() {
                            on_event(HotkeyEvent::Triggered(action));
                        }
                    } else if msg.message == WM_APP_RELOAD {
                        let mut shutdown = false;
                        while let Ok(cmd) = rx.try_recv() {
                            match cmd {
                                HotkeyCommand::Update(map) => apply_map(&map, &mut registered),
                                HotkeyCommand::Shutdown => {
                                    shutdown = true;
                                    break;
                                }
                            }
                        }
                        if shutdown {
                            break;
                        }
                    }
                }

                for id in registered.keys().copied() {
                    let _ = UnregisterHotKey(std::ptr::null_mut(), id);
                }
            });

            let thread_id = tid_rx.recv().unwrap_or(0);
            Self { tx, thread_id }
        }

        pub fn update(&self, map: HashMap<ShortcutAction, String>) {
            let _ = self.tx.send(HotkeyCommand::Update(map));
            if self.thread_id != 0 {
                unsafe {
                    let _ = PostThreadMessageW(self.thread_id, WM_APP_RELOAD, 0, 0);
                }
            }
        }
    }

    impl Drop for HotkeyManager {
        fn drop(&mut self) {
            let _ = self.tx.send(HotkeyCommand::Shutdown);
            if self.thread_id != 0 {
                unsafe {
                    let _ = PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0);
                }
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    pub struct HotkeyManager;
    impl HotkeyManager {
        pub fn start(
            _initial: HashMap<ShortcutAction, String>,
            _on_event: impl Fn(HotkeyEvent) + Send + Sync + 'static,
        ) -> Self {
            Self
        }
        pub fn update(&self, _map: HashMap<ShortcutAction, String>) {}
    }
    pub fn parse_chord_win32(_chord: &str) -> Option<(u32, u32)> {
        None
    }
}

pub use imp::HotkeyManager;

#[cfg(test)]
mod tests {
    use super::imp::parse_chord_win32;

    #[test]
    fn parses_global_hotkey_chords() {
        assert_eq!(parse_chord_win32("ctrl+shift+d"), Some((0x4006, b'D' as u32)));
        assert_eq!(parse_chord_win32("ctrl+alt+f5"), Some((0x4003, 0x74)));
        assert_eq!(parse_chord_win32("f12"), Some((0x4000, 0x7B)));
        assert_eq!(parse_chord_win32("ctrl+,"), Some((0x4002, 0xBC)));
        assert_eq!(parse_chord_win32("a"), None);
        assert_eq!(parse_chord_win32(""), None);
    }
}
