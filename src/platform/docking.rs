use crate::config::DockMode;
use std::time::{Duration, Instant};

pub const STRIP_WIDTH: i32 = 32;
pub const EDGE_OVERHANG: i32 = 12;
pub const SLIDE_ANIM_MS: f64 = 240.0;
pub const DEFAULT_EXPANDED_WIDTH: i32 = 460;
pub const MIN_EXPANDED_WIDTH: i32 = 360;
pub const MAX_EXPANDED_WIDTH: i32 = 820;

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

/// Computes `(window_rect_xywh, visible_rect_ltrb)` in physical desktop pixels.
/// Keeps the native window at `expanded_width + EDGE_OVERHANG` so content never reflows
/// while sliding; only the on-screen portion moves into/out of Premiere's edge.
pub fn compute_dock_rect(
    ppro_rect: RectTuple,
    scale: f64,
    mode: DockMode,
    logical_expanded_width: i32,
    expand_progress: f64,
) -> Option<(RectTuple, RectTuple)> {
    if mode == DockMode::Off {
        return None;
    }
    let (l, t, r, b) = ppro_rect;
    let top_inset = (34.0 * scale).round() as i32;
    let min_h = (260.0 * scale).round() as i32;
    let strip_px = ((STRIP_WIDTH as f64) * scale).round() as i32;
    let overhang_px = ((EDGE_OVERHANG as f64) * scale).round() as i32;
    let margin_px = (80.0 * scale).round() as i32;
    let exp_px = ((logical_expanded_width as f64) * scale).round() as i32;

    let y = t + top_inset;
    let h = (b - y).max(min_h);
    let max_vis_w = (r - l - margin_px).max(strip_px);
    let full_vis_w = exp_px.min(max_vis_w);
    let win_w = full_vis_w + overhang_px;

    let p = expand_progress.clamp(0.0, 1.0);
    let cur_vis_w = (strip_px as f64 + (full_vis_w - strip_px) as f64 * p).round() as i32;

    let (x, vis_l, vis_r) = if mode == DockMode::Left {
        let wx = l + cur_vis_w - win_w;
        (wx, l, l + cur_vis_w)
    } else {
        let wx = r - cur_vis_w;
        (wx, r - cur_vis_w, r)
    };

    Some(((x, y, win_w, h), (vis_l, y, vis_r, y + h)))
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
        assert_eq!(win_l.2, 460 + EDGE_OVERHANG);
    }

    #[test]
    fn hover_collapse_hysteresis() {
        let mut rt = DockRuntime::default();
        assert_eq!(update_hover_collapse(&mut rt, true, true, false), Some(false));
        assert_eq!(update_hover_collapse(&mut rt, false, false, true), None);
        assert!(rt.leave_since.is_none());
    }
}
