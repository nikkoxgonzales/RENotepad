//! Optional smooth scrolling for WM_MOUSEWHEEL on editor and preview panes.
//!
//! Pacing: one step per display frame. A worker thread calls `DwmFlush`, which
//! blocks until the Desktop Window Manager's next composition (the display's
//! vertical blank), and posts one frame message to the UI thread. A WM_TIMER
//! fires at about 15.6 ms, not in step with the display, so the steps landed
//! unevenly on a 120 or 200 Hz monitor. `DwmFlush` works on Windows 10 and 11
//! (the compositor clock of DirectComposition needs Windows 11). The worker runs
//! only while an animation runs: when idle it waits on a condition variable
//! and uses no CPU. It posts a frame only after the UI thread took the last
//! one, so a busy UI thread never gets a queue of frames.
//!
//! The position is a function of the time since the animation started (cubic
//! ease-out over `DEFAULT_DURATION_MS`), so 60, 144 and 200 Hz move the same
//! distance in each millisecond; a faster display only shows more steps.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::HWND;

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

/// The start slope of `ease_out_cubic`, and the steepest one that never overshoots.
const FULL_SLOPE: f64 = 3.0;

/// The cubic from 0 to 1 that starts with `slope` (0 to `FULL_SLOPE`) and ends
/// at rest. With `FULL_SLOPE` it is `ease_out_cubic`.
fn ease_from_slope(t: f64, slope: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    ease_out_cubic(t) - (FULL_SLOPE - slope) * t * (1.0 - t) * (1.0 - t)
}

/// Convert a Win32 WM_MOUSEWHEEL delta into signed scroll units (positive = down).
/// In line mode (Win32 EDIT), returns lines. In pixel mode (RichEdit preview),
/// returns pixels scaled by `pixels_per_line`. A delta under 120 (a
/// high-resolution wheel or a precision touchpad) gives its part of a notch.
pub fn wheel_delta_to_steps(wheel_delta: i16, lines_per_notch: u32, pixels_per_line: f64, is_pixel_mode: bool) -> f64 {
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
    /// The start slope of the curve (`ease_from_slope`).
    slope: f64,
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
            slope: FULL_SLOPE,
        }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    #[cfg(test)]
    pub fn current_pos(&self) -> f64 {
        self.current_pos
    }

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
        self.slope = FULL_SLOPE;
        self.active = (self.target_pos - self.current_pos).abs() >= 0.01;
    }

    /// Go to `target`. An animation in progress keeps its speed, so repeated
    /// calls (a held key, a touchpad) move evenly and not in pulses.
    pub fn glide_to(&mut self, current_actual: f64, target: f64, min_pos: f64, max_pos: f64) {
        let speed = self.active.then(|| self.speed());
        let from = if self.active { self.current_pos } else { current_actual };
        self.active = false;
        self.start_or_accumulate(from, target - from.clamp(min_pos, max_pos), min_pos, max_pos);
        if let (Some(v), true) = (speed, self.active) {
            self.slope = (v * self.duration_ms / (self.target_pos - self.start_pos)).clamp(0.0, FULL_SLOPE);
        }
    }

    /// The speed now, in units per millisecond.
    fn speed(&self) -> f64 {
        let t = (self.elapsed_ms / self.duration_ms).clamp(0.0, 1.0);
        let slope_now = (1.0 - t) * (self.slope * (1.0 - 3.0 * t) + 6.0 * t);
        (self.target_pos - self.start_pos) * slope_now / self.duration_ms
    }

    /// Advance the animation by `dt_ms` milliseconds of real time. Returns
    /// `Some(position)` while stepping (including the final settled position),
    /// or `None` if idle. The position depends only on the sum of the steps.
    pub fn step(&mut self, dt_ms: f64) -> Option<f64> {
        if !self.active {
            return None;
        }
        self.elapsed_ms += dt_ms.max(0.0);
        let t = (self.elapsed_ms / self.duration_ms).clamp(0.0, 1.0);
        let eased = ease_from_slope(t, self.slope);
        let next = (self.start_pos + (self.target_pos - self.start_pos) * eased).clamp(self.min_pos, self.max_pos);
        self.current_pos = next;
        if t >= 1.0 || (self.target_pos - next).abs() < 0.05 {
            self.current_pos = self.target_pos;
            self.active = false;
        }
        Some(self.current_pos)
    }

    /// The content moved by `by` under the animation: go on from there.
    fn shift(&mut self, by: f64) {
        self.start_pos += by;
        self.current_pos += by;
        self.target_pos += by;
        self.min_pos = self.min_pos.min(self.target_pos);
        self.max_pos = self.max_pos.max(self.target_pos);
    }

    /// Immediately stop any active animation.
    pub fn cancel(&mut self) {
        self.active = false;
        self.elapsed_ms = 0.0;
    }
}

/// The part of a position that the control could not show: an EDIT control
/// scrolls in whole lines and RichEdit in whole pixels. Small wheel deltas add
/// up in it, so 4 deltas of 30 scroll as far as one notch of 120.
pub fn shown_and_rest(pos: f64) -> (i32, f64) {
    let shown = pos.round();
    (shown as i32, pos - shown)
}

/// Window-bound wrapper tracking the active scroll target HWND and wall-clock dt.
pub struct SmoothScroller {
    hwnd: HWND,
    is_pixel_mode: bool,
    anim: ScrollAnim,
    last_tick: Option<Instant>,
    /// The rest of the last settled target (`shown_and_rest`), for `hwnd`.
    rest: f64,
}

impl Default for SmoothScroller {
    fn default() -> Self {
        Self { hwnd: std::ptr::null_mut(), is_pixel_mode: false, anim: ScrollAnim::default(), last_tick: None, rest: 0.0 }
    }
}

impl SmoothScroller {
    pub fn is_active(&self) -> bool {
        self.anim.is_active() && !self.hwnd.is_null()
    }

    pub fn start_or_accumulate(&mut self, hwnd: HWND, is_pixel_mode: bool, current_actual: f64, delta: f64, min_pos: f64, max_pos: f64) -> bool {
        if self.hwnd != hwnd || self.is_pixel_mode != is_pixel_mode {
            self.anim.cancel();
            self.hwnd = hwnd;
            self.is_pixel_mode = is_pixel_mode;
            self.last_tick = None;
            self.rest = 0.0;
        }
        // An idle start adds the part of a line (or pixel) that the last small
        // deltas left; an active one adds to its target, which keeps it.
        let delta = if self.anim.is_active() { delta } else { delta + self.rest };
        self.rest = 0.0;
        self.anim.start_or_accumulate(current_actual, delta, min_pos, max_pos);
        if self.anim.is_active() {
            if self.last_tick.is_none() {
                self.last_tick = Some(Instant::now());
            }
            true
        } else {
            // Too small to start: keep it for the next delta.
            self.rest = shown_and_rest(self.anim.target_pos()).1;
            self.last_tick = None;
            false
        }
    }

    /// Advance by the real time since the last frame. Returns
    /// `Some((hwnd, is_pixel_mode, new_pos, still_active))`.
    pub fn step_now(&mut self) -> Option<(HWND, bool, f64, bool)> {
        if !self.is_active() {
            return None;
        }
        let now = Instant::now();
        // Real time, so a slow frame moves further; 100 ms at most after a stall.
        let dt_ms = self.last_tick.map_or(0.0, |prev| now.saturating_duration_since(prev).as_secs_f64() * 1000.0).min(100.0);
        self.last_tick = Some(now);
        let pos = self.anim.step(dt_ms)?;
        let still_active = self.anim.is_active();
        if !still_active {
            self.last_tick = None;
            self.rest = shown_and_rest(self.anim.target_pos()).1;
        }
        Some((self.hwnd, self.is_pixel_mode, pos, still_active))
    }

    /// Go to the target at once, for small wheel deltas with smooth scrolling off.
    pub fn finish_now(&mut self) -> Option<(HWND, bool, f64)> {
        if !self.is_active() {
            return None;
        }
        let pos = self.anim.step(f64::INFINITY)?;
        self.last_tick = None;
        self.rest = shown_and_rest(pos).1;
        Some((self.hwnd, self.is_pixel_mode, pos))
    }

    /// The view `hwnd` scrolled by `by` for another reason (a re-render of the
    /// preview): an animation in progress goes on from the new position.
    pub fn view_moved(&mut self, hwnd: HWND, by: i32) {
        if self.hwnd == hwnd && self.is_active() {
            self.anim.shift(f64::from(by));
        }
    }

    pub fn cancel(&mut self) {
        self.anim.cancel();
        self.hwnd = std::ptr::null_mut();
        self.last_tick = None;
        self.rest = 0.0;
    }
}

/// What the frame thread does.
struct ClockState {
    target: usize,
    msg: u32,
    running: bool,
}

struct Shared {
    state: Mutex<ClockState>,
    wake: Condvar,
    /// A frame message is in the queue and the UI thread has not taken it.
    posted: AtomicBool,
}

/// Posts `msg` to a window once each display frame while running.
#[derive(Default)]
pub struct FrameClock {
    shared: Option<Arc<Shared>>,
}

impl FrameClock {
    /// Start posting `msg` to `hwnd` each frame. Makes the thread at the first call.
    pub fn start(&mut self, hwnd: HWND, msg: u32) {
        let shared = self.shared.get_or_insert_with(|| {
            let s = Arc::new(Shared { state: Mutex::new(ClockState { target: 0, msg: 0, running: false }), wake: Condvar::new(), posted: AtomicBool::new(false) });
            let worker = Arc::clone(&s);
            // If the thread cannot start, no frame comes and the view stays where it is.
            let _ = std::thread::Builder::new().name("frame-clock".into()).spawn(move || frame_loop(&worker));
            s
        });
        let mut st = shared.state.lock().unwrap_or_else(|e| e.into_inner());
        st.target = hwnd as usize;
        st.msg = msg;
        if !st.running {
            st.running = true;
            shared.wake.notify_one();
        }
    }

    /// Stop after the frame that is in progress. The thread then waits idle.
    pub fn stop(&mut self) {
        if let Some(s) = &self.shared {
            s.state.lock().unwrap_or_else(|e| e.into_inner()).running = false;
        }
    }

    /// The UI thread took a frame message: the next frame may post again.
    pub fn frame_taken(&self) {
        if let Some(s) = &self.shared {
            s.posted.store(false, Ordering::Release);
        }
    }
}

/// Wait for the next display frame. Without composition (DwmFlush fails) or
/// when it returns at once (nothing to compose), sleep for one refresh period.
fn wait_frame(last: &mut Instant) {
    use windows_sys::Win32::Graphics::Dwm::DwmFlush;
    let ok = unsafe { DwmFlush() } >= 0;
    let now = Instant::now();
    if !ok || now.saturating_duration_since(*last) < Duration::from_millis(2) {
        std::thread::sleep(Duration::from_millis(refresh_period_ms()));
    }
    *last = Instant::now();
}

/// The DWM refresh period in whole milliseconds (4 to 50), 16 when unknown.
fn refresh_period_ms() -> u64 {
    use windows_sys::Win32::Graphics::Dwm::{DwmGetCompositionTimingInfo, DWM_TIMING_INFO};
    unsafe {
        let mut info: DWM_TIMING_INFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<DWM_TIMING_INFO>() as u32;
        if DwmGetCompositionTimingInfo(std::ptr::null_mut(), &mut info) >= 0 && info.rateRefresh.uiNumerator > 0 {
            let r = info.rateRefresh;
            (1000 * u64::from(r.uiDenominator.max(1)) / u64::from(r.uiNumerator)).clamp(4, 50)
        } else {
            16
        }
    }
}

fn frame_loop(s: &Shared) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindow, PostMessageW};
    let mut last = Instant::now();
    loop {
        let (target, msg) = {
            let mut st = s.state.lock().unwrap_or_else(|e| e.into_inner());
            while !st.running {
                st = s.wake.wait(st).unwrap_or_else(|e| e.into_inner());
            }
            (st.target, st.msg)
        };
        wait_frame(&mut last);
        let hwnd = target as HWND;
        if unsafe { IsWindow(hwnd) } == 0 {
            s.state.lock().unwrap_or_else(|e| e.into_inner()).running = false;
            continue;
        }
        if !s.posted.swap(true, Ordering::AcqRel) && unsafe { PostMessageW(hwnd, msg, 0, 0) } == 0 {
            s.posted.store(false, Ordering::Release);
        }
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
        // A precision touchpad's small deltas: a part of a notch, not a whole one, not zero.
        assert!((wheel_delta_to_steps(-8, 3, 20.0, true) - 4.0).abs() < 1e-9);
        assert!((wheel_delta_to_steps(-30, 3, 20.0, false) - 0.75).abs() < 1e-9);
    }

    /// Run an animation of `dist` with frames `frame_ms` apart; gives (time, position) of each step.
    fn run_frames(dist: f64, frame_ms: f64) -> Vec<(f64, f64)> {
        let mut anim = ScrollAnim::new(DEFAULT_DURATION_MS);
        anim.start_or_accumulate(0.0, dist, 0.0, 10_000.0);
        let (mut t, mut out) = (0.0, Vec::new());
        while let Some(p) = anim.step(frame_ms) {
            t += frame_ms;
            out.push((t, p));
        }
        out
    }

    /// 60, 144 and 200 Hz frames: on the same curve of time, one step for each
    /// frame, the same end time (within a frame) and the same place at 50 ms.
    #[test]
    fn easing_is_the_same_per_ms_at_60_144_and_200_hz() {
        let dist = 300.0;
        for hz in [60.0, 144.0, 200.0] {
            let frame = 1000.0 / hz;
            let steps = run_frames(dist, frame);
            let want = (DEFAULT_DURATION_MS / frame).ceil() as usize;
            assert!(steps.len() <= want && steps.len() + 2 >= want, "{hz} Hz: {} steps, want about {want}", steps.len());
            for &(t, p) in &steps[..steps.len() - 1] {
                let ideal = dist * ease_out_cubic(t / DEFAULT_DURATION_MS);
                assert!((p - ideal).abs() < 1e-6, "{hz} Hz at {t:.2} ms: {p} vs {ideal}");
            }
            let end = steps.last().unwrap();
            assert!((end.1 - dist).abs() < 1e-9, "{hz} Hz ends at {}", end.1);
            assert!(end.0 >= DEFAULT_DURATION_MS - 2.0 * frame && end.0 < DEFAULT_DURATION_MS + frame, "{hz} Hz ends at {} ms", end.0);
        }
        let at_50ms = |hz: f64| {
            let frame = 1000.0 / hz;
            let mut anim = ScrollAnim::new(DEFAULT_DURATION_MS);
            anim.start_or_accumulate(0.0, dist, 0.0, 10_000.0);
            let mut t = 0.0;
            while t + frame <= 50.0 + 1e-9 {
                anim.step(frame);
                t += frame;
            }
            anim.step(50.0 - t).unwrap()
        };
        let (a, b, c) = (at_50ms(60.0), at_50ms(144.0), at_50ms(200.0));
        assert!((a - b).abs() < 1e-6 && (b - c).abs() < 1e-6, "{a} {b} {c}");
        assert!((a - dist * ease_out_cubic(50.0 / DEFAULT_DURATION_MS)).abs() < 1e-6);
    }

    /// Step a scroller to its end with real frames 10 ms apart; gives the shown position.
    fn settle(s: &mut SmoothScroller, mut shown: i32) -> i32 {
        while let Some((_, _, pos, active)) = s.step_now() {
            shown = shown_and_rest(pos).0;
            if !active {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        shown
    }

    /// Small deltas are never dropped: 4 deltas of 30 in line mode (0.75 line
    /// each) scroll 3 lines, as one notch of 120 does, in whole lines; 8 deltas
    /// of 15 in pixel mode scroll one notch of pixels.
    #[test]
    fn small_deltas_accumulate_to_whole_lines() {
        let h = 1usize as HWND;
        let mut s = SmoothScroller::default();
        let mut shown = 0i32;
        for _ in 0..4 {
            let d = wheel_delta_to_steps(-30, 3, 20.0, false);
            if s.start_or_accumulate(h, false, shown as f64, d, 0.0, 100.0) {
                shown = settle(&mut s, shown);
            }
        }
        assert_eq!(shown, 3);
        let mut s = SmoothScroller::default();
        let mut px = 0i32;
        for _ in 0..8 {
            let d = wheel_delta_to_steps(-15, 3, 20.0, true);
            if s.start_or_accumulate(h, true, px as f64, d, 0.0, 1000.0) {
                px = settle(&mut s, px);
            }
        }
        assert_eq!(px, 60);
        // The same with smooth scrolling off: each step lands at once.
        let mut s = SmoothScroller::default();
        let mut seen = Vec::new();
        let mut line = 0i32;
        for _ in 0..8 {
            let d = wheel_delta_to_steps(-15, 3, 20.0, false);
            if s.start_or_accumulate(h, false, line as f64, d, 0.0, 100.0) {
                line = shown_and_rest(s.finish_now().unwrap().2).0;
            }
            assert!(!s.is_active());
            seen.push(line);
        }
        assert_eq!(line, 3, "{seen:?}");
        assert!(seen.windows(2).all(|w| (0..=1).contains(&(w[1] - w[0]))), "one line at a time: {seen:?}");
        // A delta too small to start is kept, not lost.
        let mut s = SmoothScroller::default();
        assert!(!s.start_or_accumulate(h, false, 0.0, 0.004, 0.0, 100.0));
        assert!(!s.start_or_accumulate(h, false, 0.0, 0.004, 0.0, 100.0));
        assert!(s.start_or_accumulate(h, false, 0.0, 0.004, 0.0, 100.0));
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
        anim.start_or_accumulate(0.0, 6.0, 0.0, 15.0);
        let p1 = anim.step(16.0).unwrap();
        assert!(p1 > 0.0 && p1 < 6.0);
        anim.start_or_accumulate(p1, 6.0, 0.0, 15.0);
        assert!((anim.target_pos() - 12.0).abs() < 1e-9);
        anim.start_or_accumulate(anim.current_pos(), 6.0, 0.0, 15.0);
        assert!((anim.target_pos() - 15.0).abs() < 1e-9);

        while anim.is_active() {
            anim.step(16.0);
        }
        assert!((anim.current_pos() - 15.0).abs() < 1e-9);

        anim.start_or_accumulate(15.0, -50.0, 0.0, 15.0);
        assert!((anim.target_pos() - 0.0).abs() < 1e-9);
        while anim.is_active() {
            anim.step(16.0);
        }
        assert!((anim.current_pos() - 0.0).abs() < 1e-9);
    }

    /// A held arrow key: a new target each 33 ms, 26 pixels further. After the
    /// start, each frame moves about as far as the one before.
    #[test]
    fn a_glide_with_moving_targets_is_even() {
        let mut anim = ScrollAnim::default();
        let (mut pos, mut moves) = (0.0, Vec::new());
        for ms in 0..1000 {
            if ms % 33 == 0 {
                anim.glide_to(pos, f64::from(26 * (ms / 33 + 1)), 0.0, 10_000.0);
            }
            if ms % 5 == 4 {
                let next = anim.step(5.0).unwrap();
                moves.push(next - pos);
                pos = next;
            }
        }
        let late = &moves[100..];
        let (lo, hi) = late.iter().fold((f64::MAX, 0.0f64), |(l, h), &m| (l.min(m), h.max(m)));
        assert!(lo > 0.0 && hi / lo < 1.5, "{lo} to {hi} pixels in a frame");
    }

    #[test]
    fn a_glide_back_does_not_overshoot() {
        let mut anim = ScrollAnim::default();
        anim.glide_to(0.0, 100.0, 0.0, 200.0);
        let turn = anim.step(40.0).unwrap();
        anim.glide_to(turn, 10.0, 0.0, 200.0);
        let mut last = turn;
        while let Some(p) = anim.step(5.0) {
            assert!(p <= last + 1e-9 && p >= 10.0 - 1e-9, "{p} after {last}");
            last = p;
        }
        assert_eq!(last, 10.0);
    }

    /// A re-render moves the preview's content: the rest of the scroll is the same.
    #[test]
    fn an_animation_goes_on_after_the_view_moved() {
        let h = 1usize as HWND;
        let mut s = SmoothScroller::default();
        assert!(s.start_or_accumulate(h, true, 100.0, 60.0, 0.0, 200.0));
        s.view_moved(h, 300);
        s.view_moved(2usize as HWND, 1000);
        assert_eq!(s.finish_now(), Some((h, true, 460.0)));
        assert_eq!(s.finish_now(), None);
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

    /// The frame thread posts at about the display rate while running, never
    /// queues a second frame before the first is taken, and posts nothing once stopped.
    #[test]
    fn frame_clock_posts_frames_only_while_running() {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        unsafe {
            let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
            let null = std::ptr::null_mut();
            let h = CreateWindowExW(0, class.as_ptr(), std::ptr::null(), WS_POPUP, 0, 0, 10, 10, null, null, null, std::ptr::null());
            assert!(!h.is_null());
            const MSG_FRAME: u32 = WM_APP + 99;
            let mut clock = FrameClock::default();
            clock.start(h, MSG_FRAME);
            let start = Instant::now();
            let mut frames = 0usize;
            let mut msg: MSG = std::mem::zeroed();
            while start.elapsed() < Duration::from_millis(400) {
                if PeekMessageW(&mut msg, h, MSG_FRAME, MSG_FRAME, PM_REMOVE) != 0 {
                    assert_eq!(PeekMessageW(&mut msg, h, MSG_FRAME, MSG_FRAME, PM_NOREMOVE), 0, "two frames queued");
                    clock.frame_taken();
                    frames += 1;
                } else {
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
            clock.stop();
            std::thread::sleep(Duration::from_millis(60));
            while PeekMessageW(&mut msg, h, MSG_FRAME, MSG_FRAME, PM_REMOVE) != 0 {
                clock.frame_taken();
            }
            std::thread::sleep(Duration::from_millis(150));
            let after = PeekMessageW(&mut msg, h, MSG_FRAME, MSG_FRAME, PM_REMOVE);
            DestroyWindow(h);
            // 400 ms at 30 to 500 frames a second.
            assert!((12..=200).contains(&frames), "{frames} frames");
            assert_eq!(after, 0, "a frame after stop");
        }
    }
}
