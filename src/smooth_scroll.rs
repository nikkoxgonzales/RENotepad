//! Optional smooth scrolling for WM_MOUSEWHEEL on editor and preview panes.
//! Uses a short cubic ease-out animation timer tuned for high-refresh-rate monitors.

use std::time::Instant;
use windows_sys::Win32::Foundation::HWND;

/// Timer interval in milliseconds (~125 Hz for fluid high-refresh-rate displays).
pub const SMOOTH_SCROLL_INTERVAL_MS: u32 = 8;
/// Default ease-out duration in milliseconds.
pub const DEFAULT_DURATION_MS: f64 = 140.0;
/// Standard Windows mouse-wheel notch delta (WHEEL_DELTA).
pub const WHEEL_DELTA_F64: f64 = 120.0;

/// Cubic ease-out curve: fast initial response, smooth deceleration into target.
pub fn ease_out_cubic(t: f64) -> f64 {
    let clamped = t.clamp(0.0, 1.0);
    let inv = 1.0 - clamped;
    1.0 - inv * inv * inv
}

/// Convert a Win32 WM_MOUSEWHEEL delta into signed scroll units (positive = down).
/// In line mode (Win32 EDIT), returns lines. In pixel mode (RichEdit preview),
/// returns pixels scaled by `pixels_per_line`.
pub fn wheel_delta_to_steps(
    wheel_delta: i16,
    lines_per_notch: u32,
    pixels_per_line: f64,
    is_pixel_mode: bool,
) -> f64 {
    if wheel_delta == 0 || lines_per_notch == 0 {
        return 0.0;
    }
    let notches = -(wheel_delta as f64) / WHEEL_DELTA_F64;
    let lines = notches * (lines_per_notch as f64);
    if is_pixel_mode {
        lines * pixels_per_line.max(1.0)
    } else {
        lines
    }
}

/// Pure, Win32-independent smooth-scroll interpolation state machine.
#[derive(Clone, Debug)]
pub struct ScrollAnim {
    active: bool,
    start_pos: f64,
    current_pos: f64,
    target_pos: f64,
    elapsed_ms: f64,
    duration_ms: f64,
    min_pos: f64,
    max_pos: f64,
}

impl Default for ScrollAnim {
    fn default() -> Self {
        Self::new(DEFAULT_DURATION_MS)
    }
}

impl ScrollAnim {
    pub fn new(duration_ms: f64) -> Self {
        Self {
            active: false,
            start_pos: 0.0,
            current_pos: 0.0,
            target_pos: 0.0,
            elapsed_ms: 0.0,
            duration_ms: duration_ms.max(1.0),
            min_pos: 0.0,
            max_pos: 0.0,
        }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    #[cfg(test)]
    pub fn current_pos(&self) -> f64 {
        self.current_pos
    }

    #[cfg(test)]
    pub fn target_pos(&self) -> f64 {
        self.target_pos
    }

    /// Start a new ease-out animation or accumulate additional wheel delta onto
    /// an in-flight animation, clamping the target to `[min_pos, max_pos]`.
    pub fn start_or_accumulate(&mut self, current_actual: f64, delta: f64, min_pos: f64, max_pos: f64) {
        let lo = min_pos.min(max_pos);
        let hi = max_pos.max(min_pos);
        self.min_pos = lo;
        self.max_pos = hi;

        let clamped_actual = current_actual.clamp(lo, hi);
        let base_target = if self.active { self.target_pos.clamp(lo, hi) } else { clamped_actual };
        let new_target = (base_target + delta).clamp(lo, hi);

        if !self.active {
            self.current_pos = clamped_actual;
        }
        self.start_pos = self.current_pos.clamp(lo, hi);
        self.target_pos = new_target;
        self.elapsed_ms = 0.0;
        self.active = (self.target_pos - self.current_pos).abs() >= 0.01;
    }

    /// Advance the animation by `dt_ms` milliseconds. Returns `Some(position)`
    /// while stepping (including the final settled position), or `None` if idle.
    pub fn step(&mut self, dt_ms: f64) -> Option<f64> {
        if !self.active {
            return None;
        }
        let dt = dt_ms.max(0.0);
        self.elapsed_ms += dt;
        let t = (self.elapsed_ms / self.duration_ms).clamp(0.0, 1.0);
        let eased = ease_out_cubic(t);
        let next = (self.start_pos + (self.target_pos - self.start_pos) * eased).clamp(self.min_pos, self.max_pos);
        self.current_pos = next;
        if t >= 1.0 || (self.target_pos - next).abs() < 0.05 {
            self.current_pos = self.target_pos;
            self.active = false;
        }
        Some(self.current_pos)
    }

    /// Immediately stop any active animation.
    pub fn cancel(&mut self) {
        self.active = false;
        self.elapsed_ms = 0.0;
    }
}

/// Window-bound wrapper tracking the active scroll target HWND and wall-clock dt.
pub struct SmoothScroller {
    hwnd: HWND,
    is_pixel_mode: bool,
    anim: ScrollAnim,
    last_tick: Option<Instant>,
}

impl Default for SmoothScroller {
    fn default() -> Self {
        Self {
            hwnd: std::ptr::null_mut(),
            is_pixel_mode: false,
            anim: ScrollAnim::default(),
            last_tick: None,
        }
    }
}

impl SmoothScroller {
    pub fn is_active(&self) -> bool {
        self.anim.is_active() && !self.hwnd.is_null()
    }

    pub fn start_or_accumulate(
        &mut self,
        hwnd: HWND,
        is_pixel_mode: bool,
        current_actual: f64,
        delta: f64,
        min_pos: f64,
        max_pos: f64,
    ) -> bool {
        if self.hwnd != hwnd || self.is_pixel_mode != is_pixel_mode {
            self.anim.cancel();
            self.hwnd = hwnd;
            self.is_pixel_mode = is_pixel_mode;
            self.last_tick = None;
        }
        self.anim.start_or_accumulate(current_actual, delta, min_pos, max_pos);
        if self.anim.is_active() {
            self.last_tick = Some(Instant::now());
            true
        } else {
            self.last_tick = None;
            false
        }
    }

    /// Advance using elapsed wall-clock time since last tick.
    /// Returns `Some((hwnd, is_pixel_mode, new_pos, still_active))`.
    pub fn step_now(&mut self) -> Option<(HWND, bool, f64, bool)> {
        if !self.is_active() {
            return None;
        }
        let now = Instant::now();
        let dt_ms = self
            .last_tick
            .map(|prev| now.saturating_duration_since(prev).as_secs_f64() * 1000.0)
            .unwrap_or(SMOOTH_SCROLL_INTERVAL_MS as f64)
            .clamp(1.0, 50.0);
        self.last_tick = Some(now);
        let pos = self.anim.step(dt_ms)?;
        let still_active = self.anim.is_active();
        if !still_active {
            self.last_tick = None;
        }
        Some((self.hwnd, self.is_pixel_mode, pos, still_active))
    }

    pub fn cancel(&mut self) {
        self.anim.cancel();
        self.hwnd = std::ptr::null_mut();
        self.last_tick = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ease_out_cubic_bounds_and_deceleration() {
        assert!((ease_out_cubic(-0.5) - 0.0).abs() < 1e-9);
        assert!((ease_out_cubic(0.0) - 0.0).abs() < 1e-9);
        assert!((ease_out_cubic(1.0) - 1.0).abs() < 1e-9);
        assert!((ease_out_cubic(2.0) - 1.0).abs() < 1e-9);

        // Ease-out advances faster in the first half than the second half.
        let mid = ease_out_cubic(0.5);
        assert!(mid > 0.8 && mid < 0.95, "expected ~0.875, got {mid}");
        assert!(ease_out_cubic(0.25) < mid);
        assert!(mid < ease_out_cubic(0.75));
    }

    #[test]
    fn wheel_delta_conversion_lines_and_pixels() {
        // Negative delta scrolls down (positive offset); positive scrolls up.
        assert!((wheel_delta_to_steps(-120, 3, 20.0, false) - 3.0).abs() < 1e-9);
        assert!((wheel_delta_to_steps(120, 3, 20.0, false) + 3.0).abs() < 1e-9);
        assert!((wheel_delta_to_steps(-60, 3, 20.0, false) - 1.5).abs() < 1e-9);
        assert!((wheel_delta_to_steps(-120, 3, 20.0, true) - 60.0).abs() < 1e-9);
        assert!((wheel_delta_to_steps(0, 3, 20.0, false) - 0.0).abs() < 1e-9);
        assert!((wheel_delta_to_steps(-120, 0, 20.0, false) - 0.0).abs() < 1e-9);
    }

    #[test]
    fn scroll_anim_produces_progressive_eased_positions_and_settles() {
        let mut anim = ScrollAnim::new(140.0);
        anim.start_or_accumulate(0.0, 9.0, 0.0, 100.0);
        assert!(anim.is_active());
        assert!((anim.target_pos() - 9.0).abs() < 1e-9);

        let mut samples = Vec::new();
        while anim.is_active() {
            if let Some(p) = anim.step(16.0) {
                samples.push(p);
            }
        }
        assert!(samples.len() >= 4, "expected progressive steps, got {samples:?}");
        // Strictly non-decreasing and settles cleanly at exact target.
        for w in samples.windows(2) {
            assert!(w[1] >= w[0], "non-monotonic step: {samples:?}");
        }
        assert!((samples.last().copied().unwrap_or(0.0) - 9.0).abs() < 1e-9);
        assert!(!anim.is_active());
        assert!(anim.step(16.0).is_none());
    }

    #[test]
    fn scroll_anim_clamps_to_bounds_and_accumulates_rapid_notches() {
        let mut anim = ScrollAnim::new(140.0);
        // Rapidly accumulate 3 downward notches of 6 lines each toward max 15.
        anim.start_or_accumulate(0.0, 6.0, 0.0, 15.0);
        let p1 = anim.step(16.0).unwrap();
        assert!(p1 > 0.0 && p1 < 6.0);
        anim.start_or_accumulate(p1, 6.0, 0.0, 15.0);
        assert!((anim.target_pos() - 12.0).abs() < 1e-9);
        anim.start_or_accumulate(anim.current_pos(), 6.0, 0.0, 15.0);
        // Clamped to max 15.0 rather than 18.0.
        assert!((anim.target_pos() - 15.0).abs() < 1e-9);

        while anim.is_active() {
            anim.step(16.0);
        }
        assert!((anim.current_pos() - 15.0).abs() < 1e-9);

        // Scrolling up past 0 clamps cleanly to 0.0.
        anim.start_or_accumulate(15.0, -50.0, 0.0, 15.0);
        assert!((anim.target_pos() - 0.0).abs() < 1e-9);
        while anim.is_active() {
            anim.step(16.0);
        }
        assert!((anim.current_pos() - 0.0).abs() < 1e-9);
    }

    #[test]
    fn scroll_anim_cancel_stops_immediately() {
        let mut anim = ScrollAnim::new(140.0);
        anim.start_or_accumulate(10.0, 12.0, 0.0, 100.0);
        assert!(anim.is_active());
        anim.cancel();
        assert!(!anim.is_active());
        assert!(anim.step(16.0).is_none());
    }
}
