//! Flexible split view state and layout geometry.
//! Supports:
//! - Single-pane mode (`SplitMode::Off`, default with zero overhead)
//! - Markdown live preview split (`SplitMode::MarkdownLive`)
//! - Synchronized dual-viewport of one tab (`SplitMode::SameDoc`)
//! - Multi-pane layouts up to 4 panes (`SplitMode::Multi`):
//!   `Columns`, `Rows`, `Grid` (2x2), `Bsp` (binary space partitioning), and `MainStack`.

pub const MIN_RATIO: f32 = 0.20;
pub const MAX_RATIO: f32 = 0.80;
pub const DEFAULT_RATIO: f32 = 0.50;
pub const MAIN_PANE_RATIO: f32 = 1.65 / 2.65;
pub const MIN_PANE_PX: i32 = 160;
pub const MAX_PANES: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SplitLayout {
    #[default]
    Columns,
    Rows,
    Grid,
    Bsp,
    MainStack,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SplitAxis {
    Vertical,
    Horizontal,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct PaneRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl PaneRect {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self { left, top, right, bottom }
    }

    pub const fn width(&self) -> i32 {
        self.right - self.left
    }

    pub const fn height(&self) -> i32 {
        self.bottom - self.top
    }

    pub const fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ResizeHandle {
    pub axis: SplitAxis,
    pub ratio_index: usize,
    pub rect: PaneRect,
    /// Pixel span along the split axis within which `ratio_index` interpolates.
    pub local_start: i32,
    pub local_end: i32,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct MultiSplitGeometry {
    pub panes: Vec<PaneRect>,
    pub handles: Vec<ResizeHandle>,
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub enum SplitMode {
    #[default]
    Off,
    /// Left: active tab's raw editor; Right: live-updating Markdown RichEdit preview.
    MarkdownLive,
    /// Left and right panes edit synchronized viewports of the active tab.
    SameDoc,
    /// Multi-pane layout (2..=4 panes) showing open tabs according to `layout`.
    Multi {
        layout: SplitLayout,
        panes: Vec<usize>,
        active_pane: usize,
    },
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

#[derive(Clone, Debug)]
pub struct SplitState {
    pub mode: SplitMode,
    pub ratio: f32,
    pub ratios: [f32; 4],
}

impl Default for SplitState {
    fn default() -> Self {
        Self {
            mode: SplitMode::Off,
            ratio: DEFAULT_RATIO,
            ratios: [DEFAULT_RATIO; 4],
        }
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

    pub fn is_multi(&self) -> bool {
        matches!(self.mode, SplitMode::Multi { .. })
    }

    pub fn is_split_editor(&self) -> bool {
        matches!(self.mode, SplitMode::Multi { .. } | SplitMode::SameDoc)
    }

    pub fn layout_kind(&self) -> Option<SplitLayout> {
        match &self.mode {
            SplitMode::Multi { layout, .. } => Some(*layout),
            _ => None,
        }
    }

    pub fn pane_count(&self) -> usize {
        match &self.mode {
            SplitMode::Off => 1,
            SplitMode::MarkdownLive | SplitMode::SameDoc => 2,
            SplitMode::Multi { panes, .. } => panes.len(),
        }
    }

    pub fn panes(&self) -> &[usize] {
        match &self.mode {
            SplitMode::Multi { panes, .. } => panes,
            _ => &[],
        }
    }

    pub fn active_pane(&self) -> usize {
        match &self.mode {
            SplitMode::Multi { active_pane, .. } => *active_pane,
            _ => 0,
        }
    }

    pub fn secondary_tab(&self) -> Option<usize> {
        match &self.mode {
            SplitMode::Multi { panes, .. } if panes.len() >= 2 => Some(panes[1]),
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

    #[cfg(test)]
    pub fn set_ratio(&mut self, ratio: f32) {
        let r = Self::clamp_ratio(ratio);
        self.ratio = r;
        self.ratios[0] = r;
    }

    pub fn set_handle_ratio(&mut self, index: usize, ratio: f32) {
        let r = Self::clamp_ratio(ratio);
        if index < self.ratios.len() {
            self.ratios[index] = r;
        }
        if index == 0 {
            self.ratio = r;
        }
    }

    pub fn reset_ratios(&mut self, layout: SplitLayout) {
        self.ratios = [DEFAULT_RATIO; 4];
        if layout == SplitLayout::MainStack {
            self.ratios[0] = MAIN_PANE_RATIO;
        }
        self.ratio = self.ratios[0];
    }

    /// Compute a clamped split ratio from a horizontal drag position `cursor_x`.
    pub fn ratio_from_x(area_left: i32, area_width: i32, splitter_w: i32, min_pane: i32, cursor_x: i32) -> f32 {
        let usable = (area_width - splitter_w).max(1);
        let min_p = min_pane.max(1).min(usable / 2);
        let left_px = (cursor_x - area_left - splitter_w / 2).clamp(min_p, usable - min_p);
        Self::clamp_ratio(left_px as f32 / usable as f32)
    }

    /// Compute a clamped split ratio along a handle's local pixel span.
    pub fn ratio_from_handle(handle: &ResizeHandle, splitter_w: i32, min_pane: i32, cursor_x: i32, cursor_y: i32) -> f32 {
        let pos = match handle.axis {
            SplitAxis::Vertical => cursor_x,
            SplitAxis::Horizontal => cursor_y,
        };
        Self::ratio_from_x(handle.local_start, handle.local_end - handle.local_start, splitter_w, min_pane, pos)
    }

    /// Compute exact non-overlapping horizontal geometry for 2-pane modes (MarkdownLive / SameDoc).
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

    /// Compute full 2D geometry (panes + draggable handles) for any active split mode.
    pub fn compute_multi_layout(
        &self,
        area: PaneRect,
        splitter_w: i32,
        min_pane: i32,
    ) -> Option<MultiSplitGeometry> {
        let sw = splitter_w.max(1);
        let min_p = min_pane.max(40);
        match &self.mode {
            SplitMode::Off => None,
            SplitMode::MarkdownLive | SplitMode::SameDoc => {
                let g = self.compute_layout(area.left, area.width(), sw, min_p)?;
                Some(MultiSplitGeometry {
                    panes: vec![
                        PaneRect::new(g.left.0, area.top, g.left.0 + g.left.1, area.bottom),
                        PaneRect::new(g.right.0, area.top, g.right.0 + g.right.1, area.bottom),
                    ],
                    handles: vec![ResizeHandle {
                        axis: SplitAxis::Vertical,
                        ratio_index: 0,
                        rect: PaneRect::new(g.splitter.0, area.top, g.splitter.0 + g.splitter.1, area.bottom),
                        local_start: area.left,
                        local_end: area.right,
                    }],
                })
            }
            SplitMode::Multi { layout, panes, .. } => {
                let n = panes.len().clamp(2, MAX_PANES);
                compute_layout_for(*layout, n, &self.ratios, area, sw, min_p)
            }
        }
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
    /// right in `Columns` layout; with 1 tab, opens a synchronized second viewport.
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
        self.reset_ratios(SplitLayout::Columns);
        self.mode = SplitMode::Multi {
            layout: SplitLayout::Columns,
            panes: vec![cur, secondary],
            active_pane: 0,
        };
        true
    }

    /// Activate a specific Nanobot split layout with the given tab indices (2..=4).
    pub fn set_multi_layout(&mut self, layout: SplitLayout, panes: Vec<usize>, active_pane: usize) {
        let panes: Vec<usize> = panes.into_iter().take(MAX_PANES).collect();
        if panes.len() < 2 {
            self.mode = SplitMode::Off;
            return;
        }
        let reset = self.layout_kind() != Some(layout);
        if reset {
            self.reset_ratios(layout);
        }
        let active = active_pane.min(panes.len() - 1);
        self.mode = SplitMode::Multi { layout, panes, active_pane: active };
    }

    /// Set which pane is currently active (if in multi-pane mode).
    pub fn set_active_pane(&mut self, pane: usize) {
        if let SplitMode::Multi { panes, active_pane, .. } = &mut self.mode {
            if pane < panes.len() {
                *active_pane = pane;
            }
        }
    }

    /// Remove the active split pane; turns split off if fewer than 2 panes remain.
    pub fn close_active_pane(&mut self) -> Option<usize> {
        let active = self.active_pane();
        self.close_pane(active)
    }

    /// Remove a specific split pane by index; turns split off if fewer than 2 panes remain.
    /// Never closes the underlying tab; returns the tab index that should remain active.
    pub fn close_pane(&mut self, pane: usize) -> Option<usize> {
        match &mut self.mode {
            SplitMode::Off => None,
            SplitMode::MarkdownLive | SplitMode::SameDoc => {
                self.mode = SplitMode::Off;
                None
            }
            SplitMode::Multi { panes, active_pane, .. } => {
                if pane >= panes.len() {
                    return None;
                }
                if panes.len() <= 2 {
                    let keep = if pane == 0 { panes[1] } else { panes[0] };
                    self.mode = SplitMode::Off;
                    Some(keep)
                } else {
                    panes.remove(pane);
                    if pane < *active_pane {
                        *active_pane -= 1;
                    } else if *active_pane >= panes.len() {
                        *active_pane = panes.len() - 1;
                    }
                    Some(panes[*active_pane])
                }
            }
        }
    }

    /// Keep split state consistent after closing tab `closed`.
    pub fn on_tab_closed(&mut self, closed: usize, remaining: usize, new_cur: usize) {
        if let SplitMode::Multi { panes, active_pane, .. } = &mut self.mode {
            if remaining < 2 {
                self.mode = SplitMode::Off;
                return;
            }
            let mut updated = Vec::with_capacity(panes.len());
            for &t in panes.iter() {
                if t == closed {
                    continue;
                }
                let adj = if closed < t { t - 1 } else { t };
                if adj < remaining && !updated.contains(&adj) {
                    updated.push(adj);
                }
            }
            if updated.len() < 2 {
                self.mode = SplitMode::Off;
            } else {
                *panes = updated;
                if *active_pane >= panes.len() {
                    *active_pane = panes.len() - 1;
                }
                if !panes.contains(&new_cur) {
                    panes[*active_pane] = new_cur;
                }
            }
        }
    }

    /// Keep split state consistent when the active tab switches to `new_cur`.
    pub fn on_active_tab_changed(&mut self, prev_cur: usize, new_cur: usize, tab_count: usize) {
        if let SplitMode::Multi { panes, active_pane, .. } = &mut self.mode {
            if tab_count < 2 {
                self.mode = SplitMode::Off;
                return;
            }
            if let Some(pos) = panes.iter().position(|&t| t == new_cur) {
                if pos != *active_pane {
                    // Swap active pane and the pane holding new_cur when switching tabs via tab strip.
                    let replacement = if prev_cur < tab_count && prev_cur != new_cur {
                        prev_cur
                    } else if new_cur + 1 < tab_count && !panes.contains(&(new_cur + 1)) {
                        new_cur + 1
                    } else if new_cur > 0 && !panes.contains(&(new_cur - 1)) {
                        new_cur - 1
                    } else {
                        panes[*active_pane]
                    };
                    panes[pos] = replacement;
                    panes[*active_pane] = new_cur;
                }
            } else {
                panes[*active_pane] = new_cur;
            }
        }
    }

    pub fn close(&mut self) {
        self.mode = SplitMode::Off;
    }
}

type Span1dResult = (Vec<(i32, i32)>, Vec<(i32, usize, i32, i32)>);

fn split_span_1d(start: i32, end: i32, count: usize, ratios: &[f32], ratio_offset: usize, sw: i32, min_p: i32) -> Option<Span1dResult> {
    let total = end - start;
    let total_sw = sw * (count as i32 - 1);
    let min_eff = min_p.min(((total - total_sw) / count as i32).max(1));
    if total < count as i32 * 24 + total_sw {
        return None;
    }
    let mut segs = Vec::with_capacity(count);
    let mut splits = Vec::with_capacity(count - 1);
    let mut cur = start;
    for i in 0..count - 1 {
        let rem = count - i;
        let r_idx = ratio_offset + i;
        let fallback = 1.0 / rem as f32;
        let raw_ratio = ratios.get(r_idx).copied().unwrap_or(fallback);
        let ratio = if raw_ratio.is_nan() { fallback } else { raw_ratio.clamp(0.15, 0.85) };
        let avail = end - cur - sw * (rem as i32 - 1);
        let max_here = (avail - min_eff * (rem as i32 - 1)).max(min_eff);
        let len = ((avail as f32 * ratio).round() as i32).clamp(min_eff, max_here);
        let seg_end = cur + len;
        segs.push((cur, seg_end));
        splits.push((seg_end, r_idx, cur, end - sw * (rem as i32 - 2)));
        cur = seg_end + sw;
    }
    segs.push((cur, end));
    Some((segs, splits))
}

fn compute_layout_for(
    layout: SplitLayout,
    count: usize,
    ratios: &[f32; 4],
    area: PaneRect,
    sw: i32,
    min_p: i32,
) -> Option<MultiSplitGeometry> {
    let min_x = min_p.min((area.width() / 2).max(24));
    let min_y = (min_p / 2).max(60).min((area.height() / 2).max(24));
    match layout {
        SplitLayout::Columns => {
            let (segs, splits) = split_span_1d(area.left, area.right, count, ratios, 0, sw, min_x)?;
            let panes = segs.into_iter().map(|(l, r)| PaneRect::new(l, area.top, r, area.bottom)).collect();
            let handles = splits
                .into_iter()
                .map(|(x, r_idx, ls, le)| ResizeHandle {
                    axis: SplitAxis::Vertical,
                    ratio_index: r_idx,
                    rect: PaneRect::new(x, area.top, x + sw, area.bottom),
                    local_start: ls,
                    local_end: le,
                })
                .collect();
            Some(MultiSplitGeometry { panes, handles })
        }
        SplitLayout::Rows => {
            let (segs, splits) = split_span_1d(area.top, area.bottom, count, ratios, 0, sw, min_y)?;
            let panes = segs.into_iter().map(|(t, b)| PaneRect::new(area.left, t, area.right, b)).collect();
            let handles = splits
                .into_iter()
                .map(|(y, r_idx, ls, le)| ResizeHandle {
                    axis: SplitAxis::Horizontal,
                    ratio_index: r_idx,
                    rect: PaneRect::new(area.left, y, area.right, y + sw),
                    local_start: ls,
                    local_end: le,
                })
                .collect();
            Some(MultiSplitGeometry { panes, handles })
        }
        SplitLayout::Grid => {
            if count == 2 {
                return compute_layout_for(SplitLayout::Columns, 2, ratios, area, sw, min_p);
            }
            let (cols, col_splits) = split_span_1d(area.left, area.right, 2, ratios, 0, sw, min_x)?;
            let (rows, row_splits) = split_span_1d(area.top, area.bottom, 2, ratios, 1, sw, min_y)?;
            let mut panes = Vec::with_capacity(count);
            if count == 3 {
                panes.push(PaneRect::new(cols[0].0, rows[0].0, cols[0].1, rows[0].1));
                panes.push(PaneRect::new(cols[1].0, rows[0].0, cols[1].1, rows[0].1));
                panes.push(PaneRect::new(area.left, rows[1].0, area.right, rows[1].1));
            } else {
                for &(rt, rb) in &rows {
                    for &(cl, cr) in &cols {
                        panes.push(PaneRect::new(cl, rt, cr, rb));
                    }
                }
            }
            let mut handles = Vec::new();
            for (x, r_idx, ls, le) in col_splits {
                let h_bot = if count == 3 { rows[0].1 } else { area.bottom };
                handles.push(ResizeHandle {
                    axis: SplitAxis::Vertical,
                    ratio_index: r_idx,
                    rect: PaneRect::new(x, area.top, x + sw, h_bot),
                    local_start: ls,
                    local_end: le,
                });
            }
            for (y, r_idx, ls, le) in row_splits {
                handles.push(ResizeHandle {
                    axis: SplitAxis::Horizontal,
                    ratio_index: r_idx,
                    rect: PaneRect::new(area.left, y, area.right, y + sw),
                    local_start: ls,
                    local_end: le,
                });
            }
            Some(MultiSplitGeometry { panes, handles })
        }
        SplitLayout::MainStack => {
            let main_r = SplitState::clamp_ratio(ratios[0]);
            let usable_w = area.width() - sw;
            if usable_w < min_x * 2 {
                return None;
            }
            let main_w = ((usable_w as f32 * main_r).round() as i32).clamp(min_x, usable_w - min_x);
            let split_x = area.left + main_w;
            let right_left = split_x + sw;
            let mut panes = Vec::with_capacity(count);
            panes.push(PaneRect::new(area.left, area.top, split_x, area.bottom));
            let mut handles = vec![ResizeHandle {
                axis: SplitAxis::Vertical,
                ratio_index: 0,
                rect: PaneRect::new(split_x, area.top, right_left, area.bottom),
                local_start: area.left,
                local_end: area.right,
            }];
            let stack_n = count - 1;
            if stack_n == 1 {
                panes.push(PaneRect::new(right_left, area.top, area.right, area.bottom));
            } else {
                let (segs, splits) = split_span_1d(area.top, area.bottom, stack_n, ratios, 1, sw, min_y)?;
                for (t, b) in segs {
                    panes.push(PaneRect::new(right_left, t, area.right, b));
                }
                for (y, r_idx, ls, le) in splits {
                    handles.push(ResizeHandle {
                        axis: SplitAxis::Horizontal,
                        ratio_index: r_idx,
                        rect: PaneRect::new(right_left, y, area.right, y + sw),
                        local_start: ls,
                        local_end: le,
                    });
                }
            }
            Some(MultiSplitGeometry { panes, handles })
        }
        SplitLayout::Bsp => {
            let mut cells = vec![area];
            let mut handles = Vec::new();
            for pane_idx in 1..count {
                let leaf = cells.pop()?;
                let r_idx = pane_idx - 1;
                let ratio = SplitState::clamp_ratio(ratios[r_idx.min(3)]);
                if pane_idx % 2 == 1 {
                    let usable = leaf.width() - sw;
                    if usable < 48 {
                        return None;
                    }
                    let m = min_x.min(usable / 2);
                    let w1 = ((usable as f32 * ratio).round() as i32).clamp(m, usable - m);
                    let sx = leaf.left + w1;
                    cells.push(PaneRect::new(leaf.left, leaf.top, sx, leaf.bottom));
                    cells.push(PaneRect::new(sx + sw, leaf.top, leaf.right, leaf.bottom));
                    handles.push(ResizeHandle {
                        axis: SplitAxis::Vertical,
                        ratio_index: r_idx,
                        rect: PaneRect::new(sx, leaf.top, sx + sw, leaf.bottom),
                        local_start: leaf.left,
                        local_end: leaf.right,
                    });
                } else {
                    let usable = leaf.height() - sw;
                    if usable < 48 {
                        return None;
                    }
                    let m = min_y.min(usable / 2);
                    let h1 = ((usable as f32 * ratio).round() as i32).clamp(m, usable - m);
                    let sy = leaf.top + h1;
                    cells.push(PaneRect::new(leaf.left, leaf.top, leaf.right, sy));
                    cells.push(PaneRect::new(leaf.left, sy + sw, leaf.right, leaf.bottom));
                    handles.push(ResizeHandle {
                        axis: SplitAxis::Horizontal,
                        ratio_index: r_idx,
                        rect: PaneRect::new(leaf.left, sy, leaf.right, sy + sw),
                        local_start: leaf.top,
                        local_end: leaf.bottom,
                    });
                }
            }
            Some(MultiSplitGeometry { panes: cells, handles })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rects_overlap(a: PaneRect, b: PaneRect) -> bool {
        a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
    }

    #[test]
    fn off_mode_returns_none() {
        let s = SplitState::default();
        assert!(!s.is_open());
        assert_eq!(s.compute_layout(0, 1200, 5, MIN_PANE_PX), None);
        assert_eq!(s.compute_multi_layout(PaneRect::new(0, 0, 1200, 800), 5, MIN_PANE_PX), None);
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

        assert_eq!(s.compute_layout(0, 324, 5, 160), None);
    }

    #[test]
    fn all_five_nanobot_layouts_produce_non_overlapping_panes_and_handles() {
        let area = PaneRect::new(100, 80, 1300, 880);
        for layout in [
            SplitLayout::Columns,
            SplitLayout::Rows,
            SplitLayout::Grid,
            SplitLayout::Bsp,
            SplitLayout::MainStack,
        ] {
            for count in 2..=MAX_PANES {
                let mut s = SplitState::default();
                s.set_multi_layout(layout, (0..count).collect(), 0);
                let geo = s.compute_multi_layout(area, 5, MIN_PANE_PX).expect("layout fits");
                assert_eq!(geo.panes.len(), count, "{layout:?} n={count}");
                assert!(!geo.handles.is_empty(), "{layout:?} n={count} has handles");
                for (i, &p) in geo.panes.iter().enumerate() {
                    assert!(p.width() > 0 && p.height() > 0, "{layout:?} pane {i} empty");
                    assert!(p.left >= area.left && p.right <= area.right);
                    assert!(p.top >= area.top && p.bottom <= area.bottom);
                    for (j, &q) in geo.panes.iter().enumerate().skip(i + 1) {
                        assert!(!rects_overlap(p, q), "{layout:?} panes {i} and {j} overlap");
                    }
                }
            }
        }
    }

    #[test]
    fn state_transitions_markdown_and_tabs() {
        let mut s = SplitState::default();
        assert!(s.toggle_tab_split(0, 1));
        assert!(s.is_same_doc());
        assert!(s.is_split_editor());
        assert!(!s.toggle_tab_split(0, 1));
        assert!(!s.is_open());

        assert!(s.toggle_tab_split(0, 3));
        assert_eq!(s.secondary_tab(), Some(1));

        s.on_active_tab_changed(0, 1, 3);
        assert_eq!(s.secondary_tab(), Some(0));

        s.on_tab_closed(2, 2, 1);
        assert_eq!(s.secondary_tab(), Some(0));

        s.on_tab_closed(0, 1, 0);
        assert!(!s.is_open());

        assert!(s.toggle_markdown_live());
        assert!(s.is_markdown_live());
        assert!(!s.toggle_markdown_live());
        assert!(!s.is_open());
    }

    #[test]
    fn close_active_pane_and_ratio_clamping() {
        let mut s = SplitState::default();
        s.set_multi_layout(SplitLayout::Grid, vec![0, 1, 2, 3], 2);
        assert_eq!(s.pane_count(), 4);
        assert_eq!(s.close_active_pane(), Some(3));
        assert_eq!(s.pane_count(), 3);
        assert_eq!(s.close_active_pane(), Some(1));
        assert_eq!(s.pane_count(), 2);
        assert_eq!(s.close_active_pane(), Some(0));
        assert!(!s.is_open());

        assert_eq!(SplitState::clamp_ratio(-1.0), MIN_RATIO);
        assert_eq!(SplitState::clamp_ratio(2.5), MAX_RATIO);
        assert_eq!(SplitState::clamp_ratio(f32::NAN), DEFAULT_RATIO);
    }

    #[test]
    fn close_specific_pane_preserves_other_panes_and_exits_at_two() {
        let mut s = SplitState::default();
        // 3 panes: [0, 1, 2], active = 2. Close pane 0 -> [1, 2], active shifts to 1 (tab 2).
        s.set_multi_layout(SplitLayout::Columns, vec![0, 1, 2], 2);
        assert_eq!(s.close_pane(0), Some(2));
        assert_eq!(s.panes(), &[1, 2]);
        assert_eq!(s.active_pane(), 1);
        // Close pane 1 (tab 2) -> exits split, keeps tab 1.
        assert_eq!(s.close_pane(1), Some(1));
        assert!(!s.is_open());
        // Out-of-bounds pane returns None.
        s.set_multi_layout(SplitLayout::Rows, vec![0, 1], 0);
        assert_eq!(s.close_pane(5), None);
        assert!(s.is_open());
        // Closing pane 0 in 2-pane mode keeps pane 1.
        assert_eq!(s.close_pane(0), Some(1));
        assert!(!s.is_open());
        // MarkdownLive closes cleanly.
        s.toggle_markdown_live();
        assert!(s.is_markdown_live());
        assert_eq!(s.close_pane(1), None);
        assert!(!s.is_open());
    }
}
