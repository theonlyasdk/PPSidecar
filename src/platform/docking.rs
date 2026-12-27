use crate::config::DockMode;
use std::time::{Duration, Instant};

pub const STRIP_WIDTH: i32 = 42;
pub const STRIP_HEIGHT: i32 = 42;
pub const EDGE_OVERHANG: i32 = 12;
pub const SLIDE_ANIM_MS: f64 = 240.0;
pub const DEFAULT_EXPANDED_WIDTH: i32 = 460;
pub const MIN_EXPANDED_WIDTH: i32 = 360;
pub const MAX_EXPANDED_WIDTH: i32 = 820;
pub const DEFAULT_EXPANDED_HEIGHT: i32 = 300;
pub const MIN_EXPANDED_HEIGHT: i32 = 220;
pub const MAX_EXPANDED_HEIGHT: i32 = 640;

#[derive(Debug, Default)]
pub struct DockRuntime {
    pub last_rect: Option<(i32, i32, i32, i32)>,
    pub last_vis_rect: Option<(i32, i32, i32, i32)>,
    pub leave_since: Option<Instant>,
    pub self_hidden_by_ppro_min: bool,
    pub last_set_at: Option<Instant>,
}

pub fn ease_out_cubic(t: f64) -> f64 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv
}

pub type RectTuple = (i32, i32, i32, i32);

/// Computes `(window_rect_xywh, visible_rect_ltrb, has_edge_overhang)` in physical desktop pixels
/// for all 4 dock edges (`Left`, `Right`, `Top`, `Bottom`).
/// `has_target_app` controls whether a 34px titlebar inset is reserved on Left/Right docking.
pub fn compute_dock_rect_4edge(
    host_rect: RectTuple,
    monitor_rect: Option<RectTuple>,
    scale: f64,
    mode: DockMode,
    logical_expanded_width: i32,
    logical_expanded_height: i32,
    expand_progress: f64,
    has_target_app: bool,
) -> Option<(RectTuple, RectTuple, bool)> {
    if mode == DockMode::Off {
        return None;
    }
    let (l, t, r, b) = host_rect;
    let p = expand_progress.clamp(0.0, 1.0);

    match mode {
        DockMode::Left | DockMode::Right => {
            let top_inset = if has_target_app {
                (34.0 * scale).round() as i32
            } else {
                0
            };
            let min_h = (260.0 * scale).round() as i32;
            let strip_px = ((STRIP_WIDTH as f64) * scale).round() as i32;
            let margin_px = (80.0 * scale).round() as i32;
            let exp_px = ((logical_expanded_width as f64) * scale).round() as i32;

            let edge_flush = match (mode, monitor_rect) {
                (DockMode::Right, Some((_, _, mr, _))) => (mr - r).abs() <= 8,
                (DockMode::Left, Some((ml, _, _, _))) => (l - ml).abs() <= 8,
                _ => false,
            };
            let overhang_px = if edge_flush {
                ((EDGE_OVERHANG as f64) * scale).round() as i32
            } else {
                0
            };

            let y = t + top_inset;
            let h = (b - y).max(min_h);
            let max_vis_w = (r - l - margin_px).max(strip_px);
            let full_vis_w = exp_px.min(max_vis_w);

            let cur_vis_w = (strip_px as f64 + (full_vis_w - strip_px) as f64 * p).round() as i32;
            let win_w = if p <= 0.001 {
                strip_px + overhang_px
            } else {
                full_vis_w + overhang_px
            };

            let (x, vis_l, vis_r) = if mode == DockMode::Left {
                let wx = l + cur_vis_w - win_w;
                (wx, l, l + cur_vis_w)
            } else {
                let wx = r - cur_vis_w;
                (wx, r - cur_vis_w, r)
            };

            Some(((x, y, win_w, h), (vis_l, y, vis_r, y + h), edge_flush))
        }
        DockMode::Top | DockMode::Bottom => {
            let top_inset = if has_target_app && mode == DockMode::Top {
                (34.0 * scale).round() as i32
            } else {
                0
            };
            let min_w = (320.0 * scale).round() as i32;
            let strip_px = ((STRIP_HEIGHT as f64) * scale).round() as i32;
            let margin_px = (80.0 * scale).round() as i32;
            let exp_px = ((logical_expanded_height as f64) * scale).round() as i32;

            let avail_t = t + top_inset;
            let w = (r - l).max(min_w);
            let max_vis_h = (b - avail_t - margin_px).max(strip_px);
            let full_vis_h = exp_px.min(max_vis_h);

            let cur_vis_h = (strip_px as f64 + (full_vis_h - strip_px) as f64 * p).round() as i32;
            let win_h = if p <= 0.001 {
                strip_px
            } else {
                full_vis_h
            };

            let (y, vis_t, vis_b) = if mode == DockMode::Top {
                (avail_t, avail_t, avail_t + cur_vis_h)
            } else {
                let wy = b - cur_vis_h;
                (wy, wy, b)
            };

            Some(((l, y, w, win_h), (l, vis_t, l + w, vis_b), false))
        }
        DockMode::Off => None,
    }
}

/// Backward-compatible helper assuming a target app window is docked.
#[allow(dead_code)]
pub fn compute_dock_rect_with_monitor(
    ppro_rect: RectTuple,
    monitor_rect: Option<RectTuple>,
    scale: f64,
    mode: DockMode,
    logical_expanded_width: i32,
    expand_progress: f64,
) -> Option<(RectTuple, RectTuple, bool)> {
    compute_dock_rect_4edge(
        ppro_rect,
        monitor_rect,
        scale,
        mode,
        logical_expanded_width,
        DEFAULT_EXPANDED_HEIGHT,
        expand_progress,
        true,
    )
}

#[cfg(test)]
pub fn compute_dock_rect(
    ppro_rect: RectTuple,
    scale: f64,
    mode: DockMode,
    logical_expanded_width: i32,
    expand_progress: f64,
) -> Option<(RectTuple, RectTuple)> {
    compute_dock_rect_with_monitor(
        ppro_rect,
        Some(ppro_rect),
        scale,
        mode,
        logical_expanded_width,
        expand_progress,
    )
    .map(|(w, v, _)| (w, v))
}

pub struct SlideAnimator {
    pub cur: f64,
    start_val: f64,
    target: f64,
    start_at: Option<Instant>,
}

impl SlideAnimator {
    pub fn new(collapsed: bool) -> Self {
        let v = if collapsed { 0.0 } else { 1.0 };
        Self {
            cur: v,
            start_val: v,
            target: v,
            start_at: None,
        }
    }

    pub fn is_animating(&self) -> bool {
        self.start_at.is_some()
    }

    pub fn reset_expanded(&mut self) {
        self.start_at = None;
        self.cur = 1.0;
        self.target = 1.0;
    }

    pub fn step(&mut self, collapsed: bool) -> f64 {
        let want_target = if collapsed { 0.0 } else { 1.0 };
        if (want_target - self.target).abs() > 0.001 {
            self.target = want_target;
            self.start_val = self.cur;
            self.start_at = Some(Instant::now());
        }
        if let Some(ts) = self.start_at {
            let raw_t = (ts.elapsed().as_secs_f64() * 1000.0) / SLIDE_ANIM_MS;
            if raw_t >= 1.0 {
                self.cur = self.target;
                self.start_at = None;
            } else {
                let eased = ease_out_cubic(raw_t);
                self.cur = self.start_val + (self.target - self.start_val) * eased;
            }
        }
        self.cur
    }
}

pub fn update_hover_collapse(
    rt: &mut DockRuntime,
    is_collapsed_now: bool,
    inside: bool,
    busy: bool,
) -> Option<bool> {
    if is_collapsed_now {
        if inside {
            rt.last_rect = None;
            rt.leave_since = None;
            return Some(false);
        }
        return None;
    }
    if inside || busy {
        rt.leave_since = None;
        return None;
    }
    match rt.leave_since {
        None => {
            rt.leave_since = Some(Instant::now());
            None
        }
        Some(ts) if ts.elapsed() >= Duration::from_millis(420) => {
            rt.last_rect = None;
            rt.leave_since = None;
            Some(true)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_right_and_left_dock_rects() {
        let ppro = (100, 0, 1920, 1080);
        let (win_r, vis_r) = compute_dock_rect(ppro, 1.0, DockMode::Right, 460, 1.0).unwrap();
        assert_eq!(win_r, (1920 - 460, 34, 460 + EDGE_OVERHANG, 1080 - 34));
        assert_eq!(vis_r, (1920 - 460, 34, 1920, 1080));

        let (win_l, vis_l) = compute_dock_rect(ppro, 1.0, DockMode::Left, 460, 0.0).unwrap();
        assert_eq!(vis_l, (100, 34, 100 + STRIP_WIDTH, 1080));
        assert_eq!(win_l.2, STRIP_WIDTH + EDGE_OVERHANG);

        // Floating host window (not flush with monitor edge) gets zero overhang & exact strip width
        let mon = (0, 0, 2560, 1440);
        let float_host = (400, 100, 1800, 1100);
        let (win_f, _, flush_f) =
            compute_dock_rect_with_monitor(float_host, Some(mon), 1.0, DockMode::Right, 460, 1.0)
                .unwrap();
        assert!(!flush_f);
        assert_eq!(win_f.2, 460);
        let (win_fc, _, flush_fc) =
            compute_dock_rect_with_monitor(float_host, Some(mon), 1.0, DockMode::Right, 460, 0.0)
                .unwrap();
        assert!(!flush_fc);
        assert_eq!(win_fc.2, STRIP_WIDTH);
    }

    #[test]
    fn computes_top_bottom_and_standalone_monitor_dock_rects() {
        let mon = (0, 0, 1920, 1032);
        // Standalone Right dock spans full work-area height (no 34px titlebar inset)
        let (win_sr, vis_sr, flush_sr) =
            compute_dock_rect_4edge(mon, Some(mon), 1.0, DockMode::Right, 460, 300, 1.0, false)
                .unwrap();
        assert!(flush_sr);
        assert_eq!(win_sr.1, 0);
        assert_eq!(win_sr.3, 1032);
        assert_eq!(vis_sr, (1920 - 460, 0, 1920, 1032));

        // Standalone Top dock spans full width at y=0
        let (win_t, vis_t, flush_t) =
            compute_dock_rect_4edge(mon, Some(mon), 1.0, DockMode::Top, 460, 300, 1.0, false)
                .unwrap();
        assert!(!flush_t);
        assert_eq!(win_t, (0, 0, 1920, 300));
        assert_eq!(vis_t, (0, 0, 1920, 300));

        // Standalone Top collapsed shrinks to STRIP_HEIGHT
        let (win_tc, vis_tc, _) =
            compute_dock_rect_4edge(mon, Some(mon), 1.0, DockMode::Top, 460, 300, 0.0, false)
                .unwrap();
        assert_eq!(win_tc, (0, 0, 1920, STRIP_HEIGHT));
        assert_eq!(vis_tc, (0, 0, 1920, STRIP_HEIGHT));

        // Standalone Bottom dock anchors to bottom edge of work area
        let (win_b, vis_b, _) =
            compute_dock_rect_4edge(mon, Some(mon), 1.0, DockMode::Bottom, 460, 300, 1.0, false)
                .unwrap();
        assert_eq!(win_b, (0, 1032 - 300, 1920, 300));
        assert_eq!(vis_b, (0, 1032 - 300, 1920, 1032));
    }

    #[test]
    fn hover_collapse_hysteresis() {
        let mut rt = DockRuntime::default();
        assert_eq!(update_hover_collapse(&mut rt, true, true, false), Some(false));
        assert_eq!(update_hover_collapse(&mut rt, false, false, true), None);
        assert!(rt.leave_since.is_none());
    }
}
