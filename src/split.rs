//! Flexible split view state and layout geometry.
//! Supports:
//! - Single-pane mode (`SplitMode::Off`, default with zero overhead)
//! - Markdown live preview split (`SplitMode::MarkdownLive`)
//! - Synchronized dual-viewport of one tab (`SplitMode::SameDoc`)
//! - Multi-pane layouts up to 4 panes (`SplitMode::Multi`):
//!   `Columns`, `Rows`, `Grid` (2x2), `Bsp` (binary space partitioning), and `MainStack`.

use crate::session::SplitSnap;

pub const MIN_RATIO: f32 = 0.20;
pub const MAX_RATIO: f32 = 0.80;
pub const DEFAULT_RATIO: f32 = 0.50;
/// A handle the user did not move. `split_span_1d` gives it 1/remaining panes,
/// so untouched panes share their span equally; Bsp and MainStack clamp it to
/// DEFAULT_RATIO.
pub const AUTO_RATIO: f32 = f32::NAN;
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

impl SplitLayout {
    const NAMES: [(SplitLayout, &'static str); 5] =
        [(Self::Columns, "columns"), (Self::Rows, "rows"), (Self::Grid, "grid"), (Self::Bsp, "bsp"), (Self::MainStack, "main")];

    /// The name in the session file.
    pub fn name(self) -> &'static str {
        Self::NAMES.iter().find(|(l, _)| *l == self).map_or("columns", |(_, n)| n)
    }

    pub fn from_name(name: &str) -> Option<SplitLayout> {
        Self::NAMES.iter().find(|(_, n)| *n == name).map(|(l, _)| *l)
    }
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
            ratios: [AUTO_RATIO; 4],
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

    #[cfg(test)]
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

    /// The split for the session file, None when it is off.
    pub fn snapshot(&self) -> Option<SplitSnap> {
        let mode = match &self.mode {
            SplitMode::Off => return None,
            SplitMode::MarkdownLive => "markdown",
            SplitMode::SameDoc => "same",
            SplitMode::Multi { layout, .. } => layout.name(),
        };
        let ratios = self.ratios.iter().chain([&self.ratio]).map(|r| if r.is_finite() { (r * 10_000.0).round() as i32 } else { -1 }).collect();
        Some(SplitSnap { mode: mode.into(), panes: self.panes().to_vec(), active_pane: self.active_pane(), ratios })
    }

    /// The handle positions of `snapshot`, for the mode that is on now.
    pub fn restore_ratios(&mut self, saved: &[i32]) {
        let [ratios @ .., two] = saved else { return };
        for (r, &v) in self.ratios.iter_mut().zip(ratios) {
            *r = if v < 0 { AUTO_RATIO } else { Self::clamp_ratio(v as f32 / 10_000.0) };
        }
        self.ratio = Self::clamp_ratio(*two as f32 / 10_000.0);
    }

    /// Back to the default sizes. Each handle gets AUTO_RATIO, so n panes in a
    /// row share the span equally (1/3 each for 3, not 1/2, 1/4, 1/4).
    pub fn reset_ratios(&mut self, layout: SplitLayout) {
        self.ratios = [AUTO_RATIO; 4];
        if layout == SplitLayout::MainStack {
            self.ratios[0] = MAIN_PANE_RATIO;
        }
        self.ratio = Self::clamp_ratio(self.ratios[0]);
    }

    /// Reset one handle to its default size (double-click on the handle).
    pub fn reset_handle_ratio(&mut self, index: usize) {
        let main = index == 0 && self.layout_kind() == Some(SplitLayout::MainStack);
        if index < self.ratios.len() {
            self.ratios[index] = if main { MAIN_PANE_RATIO } else { AUTO_RATIO };
        }
        if index == 0 {
            self.ratio = Self::clamp_ratio(self.ratios[0]);
        }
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
    /// Each tab shows in one pane at most: one Edit control cannot fill two
    /// panes, and a repeat leaves the other pane blank. A repeated tab is
    /// dropped (the first one stays). Fewer than 2 distinct tabs turns split off.
    /// The active pane follows its tab when a repeat before it is dropped.
    pub fn set_multi_layout(&mut self, layout: SplitLayout, panes: Vec<usize>, active_pane: usize) {
        let active_tab = panes.get(active_pane).copied();
        let mut unique: Vec<usize> = Vec::with_capacity(MAX_PANES);
        for t in panes {
            if !unique.contains(&t) {
                unique.push(t);
            }
        }
        unique.truncate(MAX_PANES);
        if unique.len() < 2 {
            self.mode = SplitMode::Off;
            return;
        }
        // A new layout or a new pane count makes the old sizes meaningless.
        let reset = self.layout_kind() != Some(layout) || self.panes().len() != unique.len();
        if reset {
            self.reset_ratios(layout);
        }
        let active = active_tab.and_then(|t| unique.iter().position(|&u| u == t)).unwrap_or(active_pane).min(unique.len() - 1);
        self.mode = SplitMode::Multi { layout, panes: unique, active_pane: active };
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
                    let keep = panes[*active_pane];
                    // The remaining panes share the space again.
                    if let Some(layout) = self.layout_kind() {
                        self.reset_ratios(layout);
                    }
                    Some(keep)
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
                let dropped = updated.len() != panes.len();
                *panes = updated;
                if *active_pane >= panes.len() {
                    *active_pane = panes.len() - 1;
                }
                if !panes.contains(&new_cur) {
                    panes[*active_pane] = new_cur;
                }
                if dropped {
                    if let Some(layout) = self.layout_kind() {
                        self.reset_ratios(layout);
                    }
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
            let _ = prev_cur;
            if let Some(pos) = panes.iter().position(|&t| t == new_cur) {
                // The tab strip shows the active pane's tab: bring new_cur into
                // the active pane and move that pane's tab to where new_cur was.
                // A swap of two entries keeps each tab in one pane only.
                panes.swap(pos, *active_pane);
            } else {
                panes[*active_pane] = new_cur;
            }
        }
    }

    pub fn close(&mut self) {
        self.mode = SplitMode::Off;
    }
}

/// The header strip of a split pane at 96 DPI: the file name and the x.
pub const PANE_HEADER_H: i32 = 28;
/// The frame around each split pane at 96 DPI: accent on the active pane.
pub const PANE_FRAME: i32 = 2;
/// The x button of a pane header at 96 DPI (square).
pub const PANE_CLOSE_W: i32 = 24;

/// The parts of one split pane: the header strip, its x button, and the
/// place of the editor or viewer. The frame is the pane minus the header and the content.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct PaneChrome {
    pub pane: PaneRect,
    pub header: PaneRect,
    pub close: PaneRect,
    pub content: PaneRect,
}

/// The parts of pane `pane` for a header of `header_h`, a frame of `frame`
/// and an x of `close_w` (all physical pixels). Each part stays inside the
/// pane, also when the pane is smaller than the header.
pub fn pane_chrome(pane: PaneRect, header_h: i32, frame: i32, close_w: i32) -> PaneChrome {
    let f = frame.max(0).min(pane.width() / 2).min(pane.height() / 2);
    let left = pane.left + f;
    let right = (pane.right - f).max(left);
    let top = pane.top + f;
    let hb = (top + header_h.max(0)).min(pane.bottom - f).max(top);
    let header = PaneRect::new(left, top, right, hb);
    let cw = close_w.max(0).min(header.width()).min(header.height());
    let margin = (header.height() - cw) / 2;
    let cr = (header.right - margin).max(header.left);
    let close = PaneRect::new((cr - cw).max(header.left), header.top + margin, cr, header.top + margin + cw);
    let content = PaneRect::new(left, hb, right, (pane.bottom - f).max(hb));
    PaneChrome { pane, header, close, content }
}

/// The part of a pane header under a point.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HeaderPart {
    /// The file name and the free room: a click activates the pane.
    Title,
    /// The x: a click closes the pane (never the tab).
    Close,
}

/// The pane header and its part under (x, y), if any.
pub fn hit_header(chromes: &[PaneChrome], x: i32, y: i32) -> Option<(usize, HeaderPart)> {
    chromes.iter().enumerate().find_map(|(i, c)| {
        if c.close.contains(x, y) {
            Some((i, HeaderPart::Close))
        } else if c.header.contains(x, y) {
            Some((i, HeaderPart::Title))
        } else {
            None
        }
    })
}

/// The hover and press state of the pane headers.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct HeaderState {
    /// The header part under the pointer.
    pub hover: Option<(usize, HeaderPart)>,
    /// The x that the left button went down on.
    pub pressed: Option<usize>,
    /// A close preview that does not come from the pointer: the menu item
    /// *Close active split pane* is selected (keyboard), or the test hook.
    pub held: Option<usize>,
}

impl HeaderState {
    /// The pane that shows the red "Closes this pane" preview now.
    pub fn red_preview(&self) -> Option<usize> {
        match self.hover {
            Some((i, HeaderPart::Close)) => Some(i),
            _ => self.pressed.or(self.held),
        }
    }

    /// Forget each pane at or after `count` (the pane list got shorter).
    pub fn clamp(&mut self, count: usize) {
        if self.hover.is_some_and(|(i, _)| i >= count) {
            self.hover = None;
        }
        if self.pressed.is_some_and(|i| i >= count) {
            self.pressed = None;
        }
        if self.held.is_some_and(|i| i >= count) {
            self.held = None;
        }
    }
}

/// Where a dragged file or tab opens.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DropTarget {
    /// Split pane i: the file opens in that pane.
    Pane(usize),
    /// No split: the whole editor area; the file opens as today (open_path).
    Editor,
}

/// The drop target under client point (x, y). `panes` holds the split panes
/// (empty with no split), `editor` the editor area right of the folder pane
/// and above the status bar, `client_w` the client width. The title bar and
/// the menu bar (above `editor.top`) count as the active pane, as before.
/// The folder pane, the status bar, a split handle and the outside are no target.
pub fn drop_target(x: i32, y: i32, panes: &[PaneRect], active: usize, editor: PaneRect, client_w: i32) -> Option<DropTarget> {
    let in_top_bars = y >= 0 && y < editor.top && x >= 0 && x < client_w;
    if panes.is_empty() {
        return (in_top_bars || editor.contains(x, y)).then_some(DropTarget::Editor);
    }
    if let Some(i) = panes.iter().position(|p| p.contains(x, y)) {
        return Some(DropTarget::Pane(i));
    }
    in_top_bars.then_some(DropTarget::Pane(active.min(panes.len() - 1)))
}

/// Where the folder pane's *Display in split view* puts tab `opened`.
/// `start` is the current pane list (or the active tab alone when split is
/// off). `slot` is the chosen pane (0-based), None for a new pane. Returns the
/// new pane list and the pane that shows `opened`. Each tab shows in one pane
/// at most. Missing panes before `slot` fill with other tabs (`prefer` first);
/// with no other tab the pane goes at the end. Fewer than 2 entries = no split.
pub fn place_in_pane(start: Vec<usize>, opened: usize, slot: Option<usize>, tab_count: usize, prefer: usize) -> (Vec<usize>, usize) {
    let mut panes: Vec<usize> = Vec::with_capacity(MAX_PANES);
    for t in start {
        if t < tab_count && !panes.contains(&t) && panes.len() < MAX_PANES {
            panes.push(t);
        }
    }
    let other = |panes: &[usize]| {
        let ok = |t: usize| t < tab_count && t != opened && !panes.contains(&t);
        if ok(prefer) { Some(prefer) } else { (0..tab_count).find(|&t| ok(t)) }
    };
    let existing = panes.iter().position(|&t| t == opened);
    let mut target = match slot {
        Some(s) => {
            let s = s.min(MAX_PANES - 1);
            match existing {
                Some(e) if s < panes.len() => {
                    panes.swap(e, s);
                    s
                }
                Some(e) => {
                    panes.remove(e);
                    panes.push(opened);
                    panes.len() - 1
                }
                None if s < panes.len() => {
                    panes[s] = opened;
                    s
                }
                None => {
                    while panes.len() < s {
                        match other(&panes) {
                            Some(t) => panes.push(t),
                            None => break,
                        }
                    }
                    panes.push(opened);
                    panes.len() - 1
                }
            }
        }
        None => match existing {
            Some(e) => e,
            None if panes.len() < MAX_PANES => {
                panes.push(opened);
                panes.len() - 1
            }
            None => {
                let last = panes.len() - 1;
                panes[last] = opened;
                last
            }
        },
    };
    if panes.len() < 2 {
        if let Some(t) = other(&panes) {
            if slot.is_some_and(|s| s > 0) {
                panes.insert(0, t);
                target += 1;
            } else {
                panes.push(t);
            }
        }
    }
    (panes, target)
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

    /// The session keeps the layout, the panes and the moved handles.
    #[test]
    fn snapshot_names_and_ratios_roundtrip() {
        let mut s = SplitState::default();
        assert_eq!(s.snapshot(), None);
        for (l, name) in SplitLayout::NAMES {
            assert_eq!(SplitLayout::from_name(name), Some(l));
            s.set_multi_layout(l, vec![2, 0], 1);
            s.set_handle_ratio(0, 0.3);
            let snap = s.snapshot().unwrap();
            assert_eq!((snap.mode.as_str(), &snap.panes[..], snap.active_pane), (name, &[2, 0][..], 1));
            let mut t = SplitState::default();
            t.set_multi_layout(l, snap.panes.clone(), 1);
            t.restore_ratios(&snap.ratios);
            assert!((t.ratios[0] - 0.3).abs() < 1e-3 && t.ratios[1].is_nan() && (t.ratio - 0.3).abs() < 1e-3);
        }
        assert_eq!(SplitLayout::from_name("later"), None);
    }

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
    fn a_tab_shows_in_one_pane_at_most() {
        // The folder pane's "Display in split view" built [a, a] with one tab
        // open: one Edit cannot fill two panes, so the other pane stayed blank.
        let mut s = SplitState::default();
        s.set_multi_layout(SplitLayout::Columns, vec![0, 0], 1);
        assert!(!s.is_open(), "one distinct tab is no split");
        s.set_multi_layout(SplitLayout::Columns, vec![0, 1, 1, 1], 3);
        assert_eq!(s.panes(), &[0, 1]);
        assert_eq!(s.active_pane(), 1, "the active pane follows its tab");
        s.set_multi_layout(SplitLayout::Grid, vec![2, 0, 2, 1, 3], 0);
        assert_eq!(s.panes(), &[2, 0, 1, 3]);
        assert_eq!(s.active_pane(), 0);
        // Tab strip switches only swap: never a repeat.
        s.on_active_tab_changed(2, 1, 4);
        assert_eq!(s.panes(), &[1, 0, 2, 3]);
        s.on_active_tab_changed(1, 3, 5);
        assert_eq!(s.panes(), &[3, 0, 2, 1]);
        s.on_active_tab_changed(3, 4, 5);
        assert_eq!(s.panes(), &[4, 0, 2, 1]);
        let mut seen = s.panes().to_vec();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), 4);
    }

    #[test]
    fn display_in_split_view_places_each_tab_once() {
        let unique = |v: &[usize]| { let mut w = v.to_vec(); w.sort_unstable(); w.dedup(); w.len() == v.len() };
        // One Untitled (0) kept as partner, a.txt opened as tab 1, "Pane 2".
        assert_eq!(place_in_pane(vec![0], 1, Some(1), 2, 0), (vec![0, 1], 1));
        // "Pane 1" with the same start: opened goes left, partner right.
        assert_eq!(place_in_pane(vec![0], 1, Some(0), 2, 0), (vec![1, 0], 0));
        // "Pane 4" with only 2 tabs: no repeats, the pane goes at the end.
        assert_eq!(place_in_pane(vec![0, 1], 1, Some(3), 2, 0), (vec![0, 1], 1));
        assert_eq!(place_in_pane(vec![0], 1, Some(3), 2, 0), (vec![0, 1], 1));
        // "Pane 4" with 4 tabs: fills with other tabs, prev first.
        let (p, t) = place_in_pane(vec![2], 3, Some(3), 4, 2);
        assert_eq!((p.clone(), t), (vec![2, 0, 1, 3], 3));
        assert!(unique(&p));
        // A tab already in a pane moves (swap), it does not repeat.
        assert_eq!(place_in_pane(vec![0, 1, 2], 0, Some(2), 3, 0), (vec![2, 1, 0], 2));
        // Replace the tab of an existing pane.
        assert_eq!(place_in_pane(vec![0, 1, 2], 3, Some(1), 4, 0), (vec![0, 3, 2], 1));
        // New pane: appends up to 4, then replaces the last.
        assert_eq!(place_in_pane(vec![0, 1], 2, None, 3, 0), (vec![0, 1, 2], 2));
        assert_eq!(place_in_pane(vec![0, 1, 2, 3], 4, None, 5, 0), (vec![0, 1, 2, 4], 3));
        // New pane for a tab already shown: focus it, no repeat.
        assert_eq!(place_in_pane(vec![0, 1], 1, None, 2, 0), (vec![0, 1], 1));
        // Repeats and stale tabs in the start list are dropped.
        let (p, _) = place_in_pane(vec![0, 0, 9, 1], 2, Some(3), 3, 0);
        assert!(unique(&p) && p.iter().all(|&t| t < 3), "{p:?}");
        // Only one tab in the window: no partner, no split.
        assert_eq!(place_in_pane(vec![0], 0, Some(1), 1, 0).0.len(), 1);
        // Every result keeps each tab in one pane.
        for n in 1..=6usize {
            for opened in 0..n {
                for slot in [None, Some(0), Some(1), Some(2), Some(3), Some(7)] {
                    for start in [vec![], vec![0], vec![0, 1], vec![1, 0, 2], vec![3, 2, 1, 0]] {
                        let (p, t) = place_in_pane(start.clone(), opened, slot, n, 0);
                        assert!(unique(&p) && p.len() <= MAX_PANES && p.iter().all(|&x| x < n), "{start:?} {opened} {slot:?} {n}: {p:?}");
                        assert_eq!(p.get(t), Some(&opened), "{start:?} {opened} {slot:?} {n}: {p:?} {t}");
                    }
                }
            }
        }
    }

    #[test]
    fn untouched_panes_share_their_span_equally() {
        // v0.22.0 gave 3 columns 50/25/25 and 4 columns 50/25/12.5/12.5.
        let area = PaneRect::new(0, 0, 1205, 800);
        for layout in [SplitLayout::Columns, SplitLayout::Rows] {
            for n in 2..=MAX_PANES {
                let mut s = SplitState::default();
                s.set_multi_layout(layout, (0..n).collect(), 0);
                let g = s.compute_multi_layout(area, 5, MIN_PANE_PX).expect("fits");
                let sizes: Vec<i32> = g.panes.iter().map(|p| if layout == SplitLayout::Columns { p.width() } else { p.height() }).collect();
                let (lo, hi) = (*sizes.iter().min().unwrap(), *sizes.iter().max().unwrap());
                assert!(hi - lo <= 2, "{layout:?} n={n}: {sizes:?}");
            }
        }
        // Adding a pane to a 2-pane split with a dragged handle resets to equal.
        let mut s = SplitState::default();
        s.set_multi_layout(SplitLayout::Columns, vec![0, 1], 0);
        s.set_handle_ratio(0, 0.7);
        s.set_multi_layout(SplitLayout::Columns, vec![0, 1, 2], 2);
        let g = s.compute_multi_layout(area, 5, MIN_PANE_PX).expect("fits");
        let w: Vec<i32> = g.panes.iter().map(PaneRect::width).collect();
        assert!(w.iter().max().unwrap() - w.iter().min().unwrap() <= 2, "{w:?}");
        // Same count, same layout: the dragged size stays.
        s.set_handle_ratio(0, 0.6);
        s.set_multi_layout(SplitLayout::Columns, vec![2, 1, 0], 0);
        assert!((s.ratios[0] - 0.6).abs() < 1e-6);
        // Closing a pane gives the rest equal space again.
        s.close_pane(0);
        let g = s.compute_multi_layout(area, 5, MIN_PANE_PX).expect("fits");
        assert!((g.panes[0].width() - g.panes[1].width()).abs() <= 1);
        // Double-click reset of one handle goes back to auto.
        s.set_multi_layout(SplitLayout::Columns, vec![0, 1, 2], 0);
        s.set_handle_ratio(0, 0.7);
        s.reset_handle_ratio(0);
        assert!(s.ratios[0].is_nan());
        s.set_multi_layout(SplitLayout::MainStack, vec![0, 1, 2], 0);
        s.set_handle_ratio(0, 0.3);
        s.reset_handle_ratio(0);
        assert!((s.ratios[0] - MAIN_PANE_RATIO).abs() < 1e-6);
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

    #[test]
    fn pane_header_parts_stay_inside_and_hit_the_right_pane() {
        let mut s = SplitState::default();
        s.set_multi_layout(SplitLayout::Grid, vec![0, 1, 2, 3], 0);
        let g = s.compute_multi_layout(PaneRect::new(0, 80, 1200, 800), 5, MIN_PANE_PX).expect("fits");
        let ch: Vec<PaneChrome> = g.panes.iter().map(|&p| pane_chrome(p, PANE_HEADER_H, PANE_FRAME, PANE_CLOSE_W)).collect();
        for c in &ch {
            let inside = |r: &PaneRect| r.left >= c.pane.left && r.right <= c.pane.right && r.top >= c.pane.top && r.bottom <= c.pane.bottom;
            assert!(inside(&c.header) && inside(&c.close) && inside(&c.content), "{c:?}");
            assert_eq!(c.header.height(), PANE_HEADER_H);
            assert_eq!(c.content.top, c.header.bottom, "the content starts under the header");
            assert_eq!(c.content.left - c.pane.left, PANE_FRAME, "a frame at the left");
            assert_eq!(c.pane.bottom - c.content.bottom, PANE_FRAME, "a frame at the bottom");
            assert_eq!((c.close.width(), c.close.height()), (PANE_CLOSE_W, PANE_CLOSE_W));
            assert_eq!(c.header.right - c.close.right, (PANE_HEADER_H - PANE_CLOSE_W) / 2, "the x sits at the right end");
        }
        // The middle of each x hits that pane's Close; the left end of each header its Title.
        for (i, c) in ch.iter().enumerate() {
            let (cx, cy) = ((c.close.left + c.close.right) / 2, (c.close.top + c.close.bottom) / 2);
            assert_eq!(hit_header(&ch, cx, cy), Some((i, HeaderPart::Close)));
            assert_eq!(hit_header(&ch, c.header.left + 4, cy), Some((i, HeaderPart::Title)));
            // The edges: the last pixel row of the header is still the header; the content is not.
            assert_eq!(hit_header(&ch, c.header.left + 4, c.header.bottom - 1), Some((i, HeaderPart::Title)));
            assert_eq!(hit_header(&ch, c.header.left + 4, c.header.bottom), None);
            assert_eq!(hit_header(&ch, c.close.right, cy), Some((i, HeaderPart::Title)), "right of the x is the title strip");
            assert_eq!(hit_header(&ch, c.pane.left, cy), None, "the frame is no header");
        }
        // A pane lower than the header: every part stays inside, the content is empty.
        let tiny = pane_chrome(PaneRect::new(10, 10, 60, 25), 28, 2, 24);
        assert_eq!(tiny.header.bottom, 23);
        assert_eq!(tiny.content.height(), 0);
        assert!(tiny.close.right <= tiny.header.right && tiny.close.bottom <= tiny.header.bottom);
        // DPI 144: everything scales, the hit test still finds the x.
        let big = pane_chrome(PaneRect::new(0, 0, 600, 400), 42, 3, 36);
        assert_eq!(hit_header(&[big], big.close.left, big.close.top), Some((0, HeaderPart::Close)));
        assert_eq!(hit_header(&[big], big.close.left - 1, big.close.top), Some((0, HeaderPart::Title)));
    }

    #[test]
    fn red_preview_follows_the_x_hover_press_and_menu() {
        let mut h = HeaderState::default();
        assert_eq!(h.red_preview(), None);
        h.hover = Some((2, HeaderPart::Title));
        assert_eq!(h.red_preview(), None, "the title strip shows no preview");
        h.hover = Some((2, HeaderPart::Close));
        assert_eq!(h.red_preview(), Some(2));
        h.pressed = Some(2);
        h.hover = None;
        assert_eq!(h.red_preview(), Some(2), "a pressed x keeps its preview");
        h.pressed = None;
        h.held = Some(0);
        assert_eq!(h.red_preview(), Some(0), "the menu item previews the active pane");
        h.hover = Some((3, HeaderPart::Close));
        assert_eq!(h.red_preview(), Some(3), "the pointer wins over the menu");
        h.clamp(3);
        assert_eq!((h.hover, h.held), (None, Some(0)), "a closed pane drops out");
        assert_eq!(h.red_preview(), Some(0));
        h.clamp(0);
        assert_eq!(h, HeaderState::default());
    }

    #[test]
    fn drop_target_per_point() {
        let editor = PaneRect::new(250, 80, 1200, 770); // right of a folder pane, above the status bar
        let client_w = 1200;
        // No split: the whole editor area, and the title and menu bars.
        assert_eq!(drop_target(700, 400, &[], 0, editor, client_w), Some(DropTarget::Editor));
        assert_eq!(drop_target(700, 10, &[], 0, editor, client_w), Some(DropTarget::Editor));
        assert_eq!(drop_target(100, 400, &[], 0, editor, client_w), None, "folder pane");
        assert_eq!(drop_target(700, 780, &[], 0, editor, client_w), None, "status bar");
        assert_eq!(drop_target(-5, 400, &[], 0, editor, client_w), None, "outside");
        assert_eq!(drop_target(1200, 10, &[], 0, editor, client_w), None, "outside at the right");
        // 2x2 grid: each pane is its own target, the handles are none.
        let mut s = SplitState::default();
        s.set_multi_layout(SplitLayout::Grid, vec![0, 1, 2, 3], 2);
        let g = s.compute_multi_layout(editor, 5, MIN_PANE_PX).expect("fits");
        for (i, p) in g.panes.iter().enumerate() {
            assert_eq!(drop_target((p.left + p.right) / 2, (p.top + p.bottom) / 2, &g.panes, 2, editor, client_w), Some(DropTarget::Pane(i)));
            assert_eq!(drop_target(p.left, p.top, &g.panes, 2, editor, client_w), Some(DropTarget::Pane(i)), "top-left pixel");
        }
        let h = g.handles[0].rect;
        assert_eq!(drop_target((h.left + h.right) / 2, (h.top + h.bottom) / 2, &g.panes, 2, editor, client_w), None, "split handle");
        assert_eq!(drop_target(700, 10, &g.panes, 2, editor, client_w), Some(DropTarget::Pane(2)), "title bar = active pane");
        assert_eq!(drop_target(100, 400, &g.panes, 2, editor, client_w), None, "folder pane");
        assert_eq!(drop_target(700, 780, &g.panes, 2, editor, client_w), None, "status bar");
        assert_eq!(drop_target(700, 10, &g.panes, 9, editor, client_w), Some(DropTarget::Pane(3)), "a stale active pane clamps");
    }

    #[test]
    fn closing_a_pane_by_its_header_keeps_every_tab() {
        // Close pane 3 of 4 (index 2): the pane list loses only that tab's pane;
        // SplitState never removes a tab, and the remaining panes keep their tabs.
        let mut s = SplitState::default();
        s.set_multi_layout(SplitLayout::Grid, vec![0, 1, 2, 3], 0);
        assert_eq!(s.close_pane(2), Some(0), "the active pane's tab stays active");
        assert_eq!(s.panes(), &[0, 1, 3]);
        assert_eq!(s.active_pane(), 0);
        // Closing the active pane makes the next one active; the closed tab is still a tab (index < count).
        s.set_multi_layout(SplitLayout::Columns, vec![4, 1, 2], 2);
        assert_eq!(s.close_pane(2), Some(1));
        assert_eq!(s.panes(), &[4, 1]);
    }
}
