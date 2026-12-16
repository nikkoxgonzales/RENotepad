//! Vertical side-by-side split view state and layout geometry.
//! Supports (a) Markdown live preview split (raw editor left, live RichEdit
//! preview right) and (b) split-screen editing of two tabs side by side.
//! Single-pane mode (`SplitMode::Off`) is the default with zero overhead.

pub const MIN_RATIO: f32 = 0.20;
pub const MAX_RATIO: f32 = 0.80;
pub const DEFAULT_RATIO: f32 = 0.50;
pub const MIN_PANE_PX: i32 = 160;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SplitMode {
    #[default]
    Off,
    /// Left: active tab's raw editor; Right: live-updating Markdown RichEdit preview.
    MarkdownLive,
    /// Left: active tab; Right: another open tab's editor.
    Tabs { secondary: usize },
    /// Left and right panes edit synchronized viewports of the active tab.
    SameDoc,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SplitGeometry {
    /// (x, width) of the left pane.
    pub left: (i32, i32),
    /// (x, width) of the vertical draggable splitter.
    pub splitter: (i32, i32),
    /// (x, width) of the right pane.
    pub right: (i32, i32),
}

#[derive(Clone, Copy, Debug)]
pub struct SplitState {
    pub mode: SplitMode,
    pub ratio: f32,
}

impl Default for SplitState {
    fn default() -> Self {
        Self { mode: SplitMode::Off, ratio: DEFAULT_RATIO }
    }
}

impl SplitState {
    pub fn is_open(&self) -> bool {
        self.mode != SplitMode::Off
    }

    pub fn is_markdown_live(&self) -> bool {
        self.mode == SplitMode::MarkdownLive
    }

    pub fn is_same_doc(&self) -> bool {
        self.mode == SplitMode::SameDoc
    }

    pub fn is_split_editor(&self) -> bool {
        matches!(self.mode, SplitMode::Tabs { .. } | SplitMode::SameDoc)
    }

    pub fn secondary_tab(&self) -> Option<usize> {
        match self.mode {
            SplitMode::Tabs { secondary } => Some(secondary),
            _ => None,
        }
    }

    pub fn clamp_ratio(ratio: f32) -> f32 {
        if ratio.is_nan() {
            DEFAULT_RATIO
        } else {
            ratio.clamp(MIN_RATIO, MAX_RATIO)
        }
    }

    pub fn set_ratio(&mut self, ratio: f32) {
        self.ratio = Self::clamp_ratio(ratio);
    }

    /// Compute a clamped split ratio from a horizontal drag position `cursor_x`.
    pub fn ratio_from_x(area_left: i32, area_width: i32, splitter_w: i32, min_pane: i32, cursor_x: i32) -> f32 {
        let usable = (area_width - splitter_w).max(1);
        let min_p = min_pane.max(1).min(usable / 2);
        let left_px = (cursor_x - area_left - splitter_w / 2).clamp(min_p, usable - min_p);
        Self::clamp_ratio(left_px as f32 / usable as f32)
    }

    /// Compute exact non-overlapping horizontal geometry for left, splitter, and right panes.
    /// Returns `None` when split mode is off or when the window is too narrow for two panes.
    pub fn compute_layout(
        &self,
        area_left: i32,
        area_width: i32,
        splitter_w: i32,
        min_pane: i32,
    ) -> Option<SplitGeometry> {
        if !self.is_open() {
            return None;
        }
        let sw = splitter_w.max(1);
        let min_p = min_pane.max(1);
        if area_width < min_p * 2 + sw {
            return None;
        }
        let usable = area_width - sw;
        let raw_left = (usable as f32 * Self::clamp_ratio(self.ratio)).round() as i32;
        let left_w = raw_left.clamp(min_p, usable - min_p);
        let right_w = usable - left_w;
        let split_x = area_left + left_w;
        let right_x = split_x + sw;
        Some(SplitGeometry {
            left: (area_left, left_w),
            splitter: (split_x, sw),
            right: (right_x, right_w),
        })
    }

    /// Toggle Markdown live preview split. Returns true if now active.
    pub fn toggle_markdown_live(&mut self) -> bool {
        if self.mode == SplitMode::MarkdownLive {
            self.mode = SplitMode::Off;
            false
        } else {
            self.mode = SplitMode::MarkdownLive;
            true
        }
    }

    /// Toggle side-by-side split editor. With 2+ tabs, opens another tab on the
    /// right; with 1 tab, opens a synchronized second viewport of the same document.
    pub fn toggle_tab_split(&mut self, cur: usize, tab_count: usize) -> bool {
        if self.is_split_editor() {
            self.mode = SplitMode::Off;
            return false;
        }
        if tab_count == 0 {
            self.mode = SplitMode::Off;
            return false;
        }
        if tab_count == 1 {
            self.mode = SplitMode::SameDoc;
            return true;
        }
        let secondary = if cur + 1 < tab_count { cur + 1 } else { cur - 1 };
        self.mode = SplitMode::Tabs { secondary };
        true
    }

    /// Keep split state consistent after closing tab `closed`.
    pub fn on_tab_closed(&mut self, closed: usize, remaining: usize, new_cur: usize) {
        if let SplitMode::Tabs { secondary } = self.mode {
            if remaining < 2 || secondary == closed {
                self.mode = SplitMode::Off;
            } else {
                let adjusted = if closed < secondary { secondary - 1 } else { secondary };
                if adjusted >= remaining || adjusted == new_cur {
                    self.mode = SplitMode::Off;
                } else {
                    self.mode = SplitMode::Tabs { secondary: adjusted };
                }
            }
        }
    }

    /// Keep split state consistent when the active tab switches to `new_cur`.
    pub fn on_active_tab_changed(&mut self, prev_cur: usize, new_cur: usize, tab_count: usize) {
        if let SplitMode::Tabs { secondary } = self.mode {
            if tab_count < 2 {
                self.mode = SplitMode::Off;
            } else if secondary == new_cur {
                let replacement = if prev_cur < tab_count && prev_cur != new_cur {
                    prev_cur
                } else if new_cur + 1 < tab_count {
                    new_cur + 1
                } else {
                    new_cur - 1
                };
                self.mode = SplitMode::Tabs { secondary: replacement };
            }
        }
    }

    pub fn close(&mut self) {
        self.mode = SplitMode::Off;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_mode_returns_none() {
        let s = SplitState::default();
        assert!(!s.is_open());
        assert_eq!(s.compute_layout(0, 1200, 5, MIN_PANE_PX), None);
    }

    #[test]
    fn layout_tiles_exact_area_and_collapses_when_narrow() {
        let mut s = SplitState::default();
        s.toggle_markdown_live();
        assert!(s.is_markdown_live());

        let g = s.compute_layout(200, 1005, 5, 160).expect("fits");
        assert_eq!(g.left, (200, 500));
        assert_eq!(g.splitter, (700, 5));
        assert_eq!(g.right, (705, 500));
        assert_eq!(g.left.0 + g.left.1 + g.splitter.1 + g.right.1, 200 + 1005);

        s.set_ratio(0.25);
        let g2 = s.compute_layout(0, 1005, 5, 160).expect("fits");
        assert_eq!(g2.left, (0, 250));
        assert_eq!(g2.splitter, (250, 5));
        assert_eq!(g2.right, (255, 750));

        // Too narrow (< 2*160 + 5 = 325) collapses cleanly.
        assert_eq!(s.compute_layout(0, 324, 5, 160), None);
    }

    #[test]
    fn splitter_clamping_respects_ratio_and_min_pane() {
        assert_eq!(SplitState::clamp_ratio(-1.0), MIN_RATIO);
        assert_eq!(SplitState::clamp_ratio(2.5), MAX_RATIO);
        assert_eq!(SplitState::clamp_ratio(f32::NAN), DEFAULT_RATIO);

        let low = SplitState::ratio_from_x(100, 1005, 5, 160, 0);
        assert!((low - MIN_RATIO).abs() < 1e-5);
        let high = SplitState::ratio_from_x(100, 1005, 5, 160, 5000);
        assert!((high - MAX_RATIO).abs() < 1e-5);
        let mid = SplitState::ratio_from_x(100, 1005, 5, 160, 602);
        assert!((mid - 0.50).abs() < 0.01);
    }

    #[test]
    fn state_transitions_markdown_and_tabs() {
        let mut s = SplitState::default();
        // Single tab enters SameDoc dual-viewport split mode, and toggles off cleanly.
        assert!(s.toggle_tab_split(0, 1));
        assert!(s.is_same_doc());
        assert!(s.is_split_editor());
        assert!(!s.toggle_tab_split(0, 1));
        assert!(!s.is_open());

        assert!(s.toggle_tab_split(0, 3));
        assert_eq!(s.secondary_tab(), Some(1));

        // Switching active tab to 1 swaps secondary to previous active tab (0).
        s.on_active_tab_changed(0, 1, 3);
        assert_eq!(s.secondary_tab(), Some(0));

        // Closing tab 2 leaves secondary=0 intact.
        s.on_tab_closed(2, 2, 1);
        assert_eq!(s.secondary_tab(), Some(0));

        // Closing secondary tab closes split mode cleanly.
        s.on_tab_closed(0, 1, 0);
        assert!(!s.is_open());

        // Toggle Markdown live on and off.
        assert!(s.toggle_markdown_live());
        assert!(s.is_markdown_live());
        assert!(!s.toggle_markdown_live());
        assert!(!s.is_open());
    }

    #[test]
    fn ratio_and_layout_clamping_boundaries() {
        // Non-zero area_left and even splitter_w verify exact center calculation.
        let r = SplitState::ratio_from_x(100, 1010, 10, 160, 355);
        assert!((r - 0.25).abs() < 1e-5, "got {r}");

        // Narrow area where min_pane > usable / 2 clamps to 0.50 on both sides.
        let r_narrow_lo = SplitState::ratio_from_x(50, 210, 10, 150, 50);
        let r_narrow_hi = SplitState::ratio_from_x(50, 210, 10, 150, 300);
        assert!((r_narrow_lo - 0.50).abs() < 1e-5, "got {r_narrow_lo}");
        assert!((r_narrow_hi - 0.50).abs() < 1e-5, "got {r_narrow_hi}");

        // Large min_pane caps right side below MAX_RATIO (usable=1000, usable-min_p=700 => 0.70).
        let r_right = SplitState::ratio_from_x(100, 1010, 10, 300, 1200);
        assert!((r_right - 0.70).abs() < 1e-5, "got {r_right}");

        // Exact minimum width (2*160 + 5 = 325) fits cleanly.
        let mut s = SplitState::default();
        assert!(!s.is_markdown_live());
        assert!(!s.is_same_doc());
        s.toggle_markdown_live();
        assert!(!s.is_same_doc());
        let exact = s.compute_layout(0, 325, 5, 160).expect("exact min width fits");
        assert_eq!(exact.left, (0, 160));
        assert_eq!(exact.splitter, (160, 5));
        assert_eq!(exact.right, (165, 160));

        // High ratio is clamped by usable - min_p (usable=400, min_p=150 => left_w=250).
        s.set_ratio(0.80);
        let clamped = s.compute_layout(0, 410, 10, 150).expect("fits");
        assert_eq!(clamped.left, (0, 250));
        assert_eq!(clamped.right, (260, 150));

        s.close();
        assert!(!s.is_open());
        assert!(!s.is_markdown_live());
    }

    #[test]
    fn tab_split_selection_close_and_active_change_edges() {
        let mut s = SplitState::default();
        // toggle_tab_split picks cur + 1 when available, else cur - 1.
        assert!(s.toggle_tab_split(0, 2));
        assert!(!s.is_same_doc());
        assert!(!s.is_markdown_live());
        assert_eq!(s.secondary_tab(), Some(1));
        s.close();

        assert!(s.toggle_tab_split(1, 2));
        assert_eq!(s.secondary_tab(), Some(0));
        s.close();

        assert!(s.toggle_tab_split(1, 3));
        assert_eq!(s.secondary_tab(), Some(2));
        s.close();

        assert!(s.toggle_tab_split(2, 3));
        assert_eq!(s.secondary_tab(), Some(1));

        // on_tab_closed: closing a tab before secondary shifts secondary down by 1.
        s.close();
        assert!(s.toggle_tab_split(1, 3)); // secondary = 2
        s.on_tab_closed(0, 3, 0);
        assert_eq!(s.secondary_tab(), Some(1));

        // on_tab_closed: closing when shifted secondary collides with new_cur turns split off.
        s.close();
        assert!(s.toggle_tab_split(1, 3)); // secondary = 2
        s.on_tab_closed(0, 2, 1); // adjusted=1 == new_cur=1
        assert!(!s.is_open());

        // on_tab_closed: remaining < 2 closes split even when closed != secondary.
        s.toggle_tab_split(0, 2); // secondary = 1
        s.on_tab_closed(0, 1, 0);
        assert!(!s.is_open());

        // on_active_tab_changed: tab_count < 2 closes split.
        s.toggle_tab_split(0, 2);
        s.on_active_tab_changed(0, 0, 1);
        assert!(!s.is_open());

        // on_active_tab_changed: prev_cur == tab_count falls back to neighbor (new_cur - 1).
        s.toggle_tab_split(0, 2); // secondary = 1
        s.on_active_tab_changed(2, 1, 2);
        assert_eq!(s.secondary_tab(), Some(0));

        // on_active_tab_changed: prev_cur == new_cur with room ahead picks new_cur + 1.
        s.close();
        s.toggle_tab_split(0, 3); // secondary = 1
        s.on_active_tab_changed(1, 1, 3);
        assert_eq!(s.secondary_tab(), Some(2));

        // on_active_tab_changed: prev_cur == new_cur at last tab picks new_cur - 1.
        s.on_active_tab_changed(2, 2, 3);
        assert_eq!(s.secondary_tab(), Some(1));
    }
}
