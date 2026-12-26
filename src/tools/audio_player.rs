use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaybackStatus {
    Idle,
    Playing,
    Paused,
}

#[derive(Debug, Clone)]
pub struct PlaybackSnapshot {
    pub active_id: Option<String>,
    pub status: PlaybackStatus,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub updated_at: Instant,
    pub error: Option<String>,
    pub ended_naturally: bool,
}

impl Default for PlaybackSnapshot {
    fn default() -> Self {
        Self {
            active_id: None,
            status: PlaybackStatus::Idle,
            position_ms: 0,
            duration_ms: 0,
            updated_at: Instant::now(),
            error: None,
            ended_naturally: false,
        }
    }
}

impl PlaybackSnapshot {
    /// Returns a smoothly interpolated playback position in milliseconds for 60fps UI updates.
    pub fn display_position_ms(&self) -> u64 {
        if self.status != PlaybackStatus::Playing {
            return self.position_ms;
        }
        let elapsed = self.updated_at.elapsed().as_millis() as u64;
        let est = self.position_ms.saturating_add(elapsed);
        if self.duration_ms > 0 {
            est.min(self.duration_ms)
        } else {
            est
        }
    }

    pub fn progress_frac(&self) -> f32 {
        if self.active_id.is_none() || self.duration_ms == 0 {
            return 0.0;
        }
        (self.display_position_ms() as f32 / self.duration_ms as f32).clamp(0.0, 1.0)
    }

    pub fn is_playing(&self, id: &str) -> bool {
        self.status == PlaybackStatus::Playing && self.active_id.as_deref() == Some(id)
    }

    pub fn is_active(&self, id: &str) -> bool {
        self.status != PlaybackStatus::Idle && self.active_id.as_deref() == Some(id)
    }
}

enum AudioCmd {
    Play {
        id: String,
        path: PathBuf,
        hint_duration_ms: Option<u64>,
    },
    Pause,
    Resume,
    Stop,
    Shutdown,
}

#[derive(Clone)]
pub struct AudioPlayer {
    tx: mpsc::Sender<AudioCmd>,
    snap: Arc<Mutex<PlaybackSnapshot>>,
}

impl AudioPlayer {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel::<AudioCmd>();
        let snap = Arc::new(Mutex::new(PlaybackSnapshot::default()));
        let snap_bg = snap.clone();

        #[cfg(windows)]
        let _ = std::thread::Builder::new()
            .name("ppsidecar-audio".into())
            .spawn(move || win_audio_loop(rx, snap_bg));

        #[cfg(not(windows))]
        let _ = std::thread::Builder::new()
            .name("ppsidecar-audio".into())
            .spawn(move || noop_audio_loop(rx, snap_bg));

        Self { tx, snap }
    }

    pub fn play(&self, id: String, path: PathBuf, hint_duration_ms: Option<u64>) {
        let _ = self.tx.send(AudioCmd::Play {
            id,
            path,
            hint_duration_ms,
        });
    }

    pub fn pause(&self) {
        let _ = self.tx.send(AudioCmd::Pause);
    }

    pub fn resume(&self) {
        let _ = self.tx.send(AudioCmd::Resume);
    }

    pub fn stop(&self) {
        let _ = self.tx.send(AudioCmd::Stop);
    }

    pub fn snapshot(&self) -> PlaybackSnapshot {
        self.snap.lock().map(|g| g.clone()).unwrap_or_default()
    }
}

impl Default for AudioPlayer {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for AudioPlayer {
    fn drop(&mut self) {
        let _ = self.tx.send(AudioCmd::Shutdown);
    }
}

#[cfg(not(windows))]
fn noop_audio_loop(rx: mpsc::Receiver<AudioCmd>, snap: Arc<Mutex<PlaybackSnapshot>>) {
    while let Ok(cmd) = rx.recv() {
        match cmd {
            AudioCmd::Shutdown => break,
            AudioCmd::Stop => {
                if let Ok(mut g) = snap.lock() {
                    *g = PlaybackSnapshot::default();
                }
            }
            _ => {}
        }
    }
}

#[cfg(windows)]
fn win_audio_loop(rx: mpsc::Receiver<AudioCmd>, snap: Arc<Mutex<PlaybackSnapshot>>) {
    use std::ffi::c_void;

    #[link(name = "winmm")]
    extern "system" {
        fn mciSendStringW(
            cmd: *const u16,
            ret: *mut u16,
            ret_len: u32,
            cb: *mut c_void,
        ) -> u32;
    }

    fn send_mci(cmd: &str) -> (u32, String) {
        let wide: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
        let mut buf = [0u16; 256];
        let code = unsafe {
            mciSendStringW(
                wide.as_ptr(),
                buf.as_mut_ptr(),
                buf.len() as u32,
                std::ptr::null_mut(),
            )
        };
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let out = String::from_utf16_lossy(&buf[..end]).trim().to_string();
        (code, out)
    }

    const ALIAS: &str = "ppsfx_player";
    let mut is_open = false;
    let mut active_id: Option<String> = None;
    let mut status = PlaybackStatus::Idle;
    let mut duration_ms: u64 = 0;
    let mut high_water_ms: u64 = 0;

    let close_current = |open: &mut bool| {
        if *open {
            let _ = send_mci(&format!("stop {ALIAS}"));
            let _ = send_mci(&format!("close {ALIAS}"));
            *open = false;
        }
    };

    // Strip ID3v2 header into a reusable temp MP3 when WinMM MCI fails with error 277
    // on MP3 files containing large embedded APIC cover art (e.g. yt-dlp --embed-thumbnail).
    let make_stripped_mp3 = |src: &std::path::Path| -> Option<PathBuf> {
        let bytes = std::fs::read(src).ok()?;
        let mut start = 0usize;
        if bytes.len() >= 10 && &bytes[0..3] == b"ID3" {
            let flags = bytes[5];
            let sz = ((bytes[6] as usize & 0x7f) << 21)
                | ((bytes[7] as usize & 0x7f) << 14)
                | ((bytes[8] as usize & 0x7f) << 7)
                | (bytes[9] as usize & 0x7f);
            let footer = if (flags & 0x10) != 0 { 10 } else { 0 };
            start = 10usize.saturating_add(sz).saturating_add(footer).min(bytes.len());
        }
        let mut end = bytes.len();
        if end >= start + 128 && &bytes[end - 128..end - 125] == b"TAG" {
            end -= 128;
        }
        if end <= start + 128 {
            return None;
        }
        let tmp = std::env::temp_dir().join("ppsidecar_preview.mp3");
        std::fs::write(&tmp, &bytes[start..end]).ok()?;
        Some(tmp)
    };

    // Transcode exotic containers (opus/flac/m4a) to a temp WAV via shared ffmpeg if MCI fails.
    let make_ffmpeg_wav = |src: &std::path::Path| -> Option<PathBuf> {
        use std::os::windows::process::CommandExt;
        let ff = crate::cache::shared_bin_dir().join("ffmpeg.exe");
        let ff_cmd = if ff.is_file() {
            ff.to_string_lossy().to_string()
        } else {
            "ffmpeg".to_string()
        };
        let tmp = std::env::temp_dir().join("ppsidecar_preview.wav");
        let st = std::process::Command::new(ff_cmd)
            .args([
                "-v",
                "quiet",
                "-y",
                "-i",
                &src.to_string_lossy(),
                "-vn",
                "-ac",
                "2",
                "-ar",
                "44100",
                &tmp.to_string_lossy(),
            ])
            .creation_flags(0x0800_0000)
            .status()
            .ok()?;
        (st.success() && tmp.is_file()).then_some(tmp)
    };

    let set_snap = |snap: &Arc<Mutex<PlaybackSnapshot>>,
                    id: Option<String>,
                    st: PlaybackStatus,
                    pos: u64,
                    dur: u64,
                    err: Option<String>,
                    ended_naturally: bool| {
        if let Ok(mut g) = snap.lock() {
            g.active_id = id;
            g.status = st;
            g.position_ms = pos;
            g.duration_ms = dur;
            g.updated_at = Instant::now();
            g.error = err;
            g.ended_naturally = ended_naturally;
        }
    };

    loop {
        let cmd_opt = if status == PlaybackStatus::Playing {
            match rx.recv_timeout(Duration::from_millis(45)) {
                Ok(c) => Some(c),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match rx.recv() {
                Ok(c) => Some(c),
                Err(_) => break,
            }
        };

        if let Some(cmd) = cmd_opt {
            match cmd {
                AudioCmd::Shutdown => {
                    close_current(&mut is_open);
                    break;
                }
                AudioCmd::Stop => {
                    close_current(&mut is_open);
                    active_id = None;
                    status = PlaybackStatus::Idle;
                    duration_ms = 0;
                    high_water_ms = 0;
                    set_snap(&snap, None, PlaybackStatus::Idle, 0, 0, None, false);
                }
                AudioCmd::Pause => {
                    if is_open && status == PlaybackStatus::Playing {
                        let _ = send_mci(&format!("pause {ALIAS}"));
                        let pos = send_mci(&format!("status {ALIAS} position"))
                            .1
                            .parse::<u64>()
                            .unwrap_or(0)
                            .min(if duration_ms > 0 { duration_ms } else { u64::MAX });
                        status = PlaybackStatus::Paused;
                        set_snap(
                            &snap,
                            active_id.clone(),
                            status.clone(),
                            pos,
                            duration_ms,
                            None,
                            false,
                        );
                    }
                }
                AudioCmd::Resume => {
                    if is_open && status == PlaybackStatus::Paused {
                        let (code, _) = send_mci(&format!("resume {ALIAS}"));
                        let pos = send_mci(&format!("status {ALIAS} position"))
                            .1
                            .parse::<u64>()
                            .unwrap_or(0)
                            .min(if duration_ms > 0 { duration_ms } else { u64::MAX });
                        if code == 0 {
                            status = PlaybackStatus::Playing;
                            set_snap(
                                &snap,
                                active_id.clone(),
                                status.clone(),
                                pos,
                                duration_ms,
                                None,
                                false,
                            );
                        } else {
                            let (c2, _) = send_mci(&format!("play {ALIAS} from {pos}"));
                            if c2 == 0 {
                                status = PlaybackStatus::Playing;
                                set_snap(
                                    &snap,
                                    active_id.clone(),
                                    status.clone(),
                                    pos,
                                    duration_ms,
                                    None,
                                    false,
                                );
                            }
                        }
                    }
                }
                AudioCmd::Play {
                    id,
                    path,
                    hint_duration_ms,
                } => {
                    close_current(&mut is_open);
                    high_water_ms = 0;
                    let ext = path
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();

                    let try_open = |p: &std::path::Path, p_ext: &str| -> u32 {
                        let p_str = p.to_string_lossy().replace('"', "");
                        let cmd = if matches!(p_ext, "mp3" | "m4a" | "wma" | "aac") {
                            format!("open \"{p_str}\" type mpegvideo alias {ALIAS}")
                        } else if p_ext == "wav" {
                            format!("open \"{p_str}\" type waveaudio alias {ALIAS}")
                        } else {
                            format!("open \"{p_str}\" alias {ALIAS}")
                        };
                        let (mut code, _) = send_mci(&cmd);
                        if code != 0 {
                            let (c2, _) = send_mci(&format!("open \"{p_str}\" alias {ALIAS}"));
                            code = c2;
                        }
                        code
                    };

                    let mut code = try_open(&path, &ext);
                    let mut used_fallback = false;
                    // Fallback 1: strip embedded ID3v2 cover art (fixes MCI error 277 on yt-dlp MP3s).
                    if code != 0 && ext == "mp3" {
                        if let Some(stripped) = make_stripped_mp3(&path) {
                            code = try_open(&stripped, "mp3");
                            used_fallback = code == 0;
                        }
                    }
                    // Fallback 2: transcode unsupported container (opus/flac/m4a) to temp WAV via ffmpeg.
                    if code != 0 && matches!(ext.as_str(), "mp3" | "m4a" | "opus" | "flac" | "ogg" | "webm" | "aac") {
                        if let Some(wav) = make_ffmpeg_wav(&path) {
                            code = try_open(&wav, "wav");
                            used_fallback = code == 0;
                        }
                    }

                    if code != 0 {
                        active_id = None;
                        status = PlaybackStatus::Idle;
                        duration_ms = 0;
                        set_snap(
                            &snap,
                            None,
                            PlaybackStatus::Idle,
                            0,
                            0,
                            Some("Cannot play audio format".into()),
                            false,
                        );
                        continue;
                    }
                    is_open = true;
                    let _ = send_mci(&format!("set {ALIAS} time format milliseconds"));
                    let mci_len = send_mci(&format!("status {ALIAS} length"))
                        .1
                        .parse::<u64>()
                        .unwrap_or(0);
                    // Prefer the exact frame-walked hint duration because WinMM MCI wildly
                    // over-reports VBR MP3 lengths (often 2x the real duration).
                    duration_ms = match hint_duration_ms.filter(|&d| d > 0) {
                        Some(hint) => {
                            if used_fallback && ext != "mp3" && mci_len > 0 {
                                mci_len
                            } else {
                                hint
                            }
                        }
                        None => mci_len,
                    };
                    let (play_code, _) = send_mci(&format!("play {ALIAS} from 0"));
                    if play_code != 0 {
                        close_current(&mut is_open);
                        active_id = None;
                        status = PlaybackStatus::Idle;
                        duration_ms = 0;
                        set_snap(
                            &snap,
                            None,
                            PlaybackStatus::Idle,
                            0,
                            0,
                            Some("Playback failed".into()),
                            false,
                        );
                        continue;
                    }
                    active_id = Some(id);
                    status = PlaybackStatus::Playing;
                    set_snap(
                        &snap,
                        active_id.clone(),
                        PlaybackStatus::Playing,
                        0,
                        duration_ms,
                        None,
                        false,
                    );
                }
            }
        } else if is_open && status == PlaybackStatus::Playing {
            let (_, mode) = send_mci(&format!("status {ALIAS} mode"));
            let pos = send_mci(&format!("status {ALIAS} position"))
                .1
                .parse::<u64>()
                .unwrap_or(0);
            if mode == "stopped" || (duration_ms > 0 && pos >= duration_ms) {
                let final_dur = duration_ms;
                close_current(&mut is_open);
                active_id = None;
                status = PlaybackStatus::Idle;
                duration_ms = 0;
                high_water_ms = 0;
                set_snap(
                    &snap,
                    None,
                    PlaybackStatus::Idle,
                    final_dur,
                    final_dur,
                    None,
                    true,
                );
            } else {
                // Clamp monotonically so MCI buffer-drain jitter near EOF never makes the
                // playhead jump backward or stutter.
                let clamped_raw = if duration_ms > 0 { pos.min(duration_ms) } else { pos };
                let monotonic_pos = clamped_raw.max(high_water_ms);
                high_water_ms = monotonic_pos;
                set_snap(
                    &snap,
                    active_id.clone(),
                    PlaybackStatus::Playing,
                    monotonic_pos,
                    duration_ms,
                    None,
                    false,
                );
            }
        }
    }
}
