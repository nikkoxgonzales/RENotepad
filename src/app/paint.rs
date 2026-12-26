use super::*;
use crate::arrows;

/// Offscreen memory DC + bitmap pair for double-buffered syntax painting.
/// Restores the original stock bitmap before deleting the bitmap and DC.
pub(super) struct PaintBuf {
    pub(super) dc: HDC,
    bmp: HBITMAP,
    old_bmp: HGDIOBJ,
    w: i32,
    h: i32,
}

impl PaintBuf {
    pub(super) const fn empty() -> Self {
        Self {
            dc: std::ptr::null_mut(),
            bmp: std::ptr::null_mut(),
            old_bmp: std::ptr::null_mut(),
            w: 0,
            h: 0,
        }
    }

    pub(super) unsafe fn ensure(&mut self, hdc: HDC, w: i32, h: i32) -> HDC {
        if self.dc.is_null() || self.w != w || self.h != h {
            self.release();
            let dc = CreateCompatibleDC(hdc);
            if dc.is_null() {
                return std::ptr::null_mut();
            }
            let bmp = CreateCompatibleBitmap(hdc, w, h);
            if bmp.is_null() {
                DeleteDC(dc);
                return std::ptr::null_mut();
            }
            let old_bmp = SelectObject(dc, bmp);
            self.dc = dc;
            self.bmp = bmp;
            self.old_bmp = old_bmp;
            self.w = w;
            self.h = h;
        }
        self.dc
    }

    pub(super) unsafe fn release(&mut self) {
        if !self.dc.is_null() {
            if !self.old_bmp.is_null() {
                SelectObject(self.dc, self.old_bmp);
                self.old_bmp = std::ptr::null_mut();
            }
            if !self.bmp.is_null() {
                DeleteObject(self.bmp);
                self.bmp = std::ptr::null_mut();
            }
            DeleteDC(self.dc);
            self.dc = std::ptr::null_mut();
        } else if !self.bmp.is_null() {
            DeleteObject(self.bmp);
            self.bmp = std::ptr::null_mut();
        }
        self.w = 0;
        self.h = 0;
    }
}

impl Drop for PaintBuf {
    fn drop(&mut self) {
        unsafe { self.release() };
    }
}

/// Cached 1x1 premultiplied-alpha DIB + DC + border brush for smart word
/// highlights. Building these per paint cost three GDI allocations on every
/// frame; the surface is rebuilt only when the highlight color changes.
/// On OOM partial failure every handle made so far is freed.
pub(super) struct WordHlSurface {
    mem_dc: HDC,
    dib: HBITMAP,
    old_bmp: HGDIOBJ,
    bits: *mut u32,
    pixel: u32,
    has_pixel: bool,
    border: HBRUSH,
    border_col: u32,
}

impl WordHlSurface {
    pub(super) const fn empty() -> Self {
        Self {
            mem_dc: std::ptr::null_mut(),
            dib: std::ptr::null_mut(),
            old_bmp: std::ptr::null_mut(),
            bits: std::ptr::null_mut(),
            pixel: 0,
            has_pixel: false,
            border: std::ptr::null_mut(),
            border_col: 0,
        }
    }

    /// Make the 1x1 source pixel `pixel` and the border brush `border_col`
    /// ready. True when the memory DC can be painted from.
    pub(super) unsafe fn ensure(&mut self, dc: HDC, pixel: u32, border_col: u32) -> bool {
        if self.mem_dc.is_null() {
            let mem_dc = CreateCompatibleDC(dc);
            if mem_dc.is_null() {
                return false;
            }
            let bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: 1,
                    biHeight: 1,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..std::mem::zeroed()
                },
                ..std::mem::zeroed()
            };
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let dib = CreateDIBSection(mem_dc, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            if dib.is_null() || bits.is_null() {
                // Free the DIB too: on this path it may exist with bits null.
                if !dib.is_null() {
                    DeleteObject(dib);
                }
                DeleteDC(mem_dc);
                return false;
            }
            self.old_bmp = SelectObject(mem_dc, dib);
            self.mem_dc = mem_dc;
            self.dib = dib;
            self.bits = bits as *mut u32;
        }
        if !self.has_pixel || self.pixel != pixel {
            *self.bits = pixel;
            self.pixel = pixel;
            self.has_pixel = true;
        }
        if self.border.is_null() || self.border_col != border_col {
            if !self.border.is_null() {
                DeleteObject(self.border);
                self.border = std::ptr::null_mut();
            }
            self.border = CreateSolidBrush(border_col);
            self.border_col = border_col;
        }
        true
    }

    pub(super) unsafe fn release(&mut self) {
        if !self.border.is_null() {
            DeleteObject(self.border);
            self.border = std::ptr::null_mut();
        }
        self.border_col = 0;
        self.has_pixel = false;
        self.pixel = 0;
        if !self.mem_dc.is_null() {
            if !self.old_bmp.is_null() {
                SelectObject(self.mem_dc, self.old_bmp);
                self.old_bmp = std::ptr::null_mut();
            }
            if !self.dib.is_null() {
                DeleteObject(self.dib);
                self.dib = std::ptr::null_mut();
            }
            DeleteDC(self.mem_dc);
            self.mem_dc = std::ptr::null_mut();
        } else if !self.dib.is_null() {
            DeleteObject(self.dib);
            self.dib = std::ptr::null_mut();
        }
        self.bits = std::ptr::null_mut();
    }
}

impl Default for WordHlSurface {
    fn default() -> Self {
        Self::empty()
    }
}

impl WordHlSurface {
    /// The pixel of `ensure` over `r`.
    pub(super) unsafe fn blend(&self, dc: HDC, r: &RECT) {
        let bf = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        GdiAlphaBlend(dc, r.left, r.top, r.right - r.left, r.bottom - r.top, self.mem_dc, 0, 0, 1, 1, bf);
    }

    pub(super) fn border(&self) -> HBRUSH {
        self.border
    }
}

impl Drop for WordHlSurface {
    fn drop(&mut self) {
        unsafe { self.release() };
    }
}

/// Cache key for the smart-word-highlight rects: every input that decides
/// where the highlight boxes land. A matching key means the cached rects are
/// reused with zero EM_POSFROMCHAR calls; any change forces a recompute.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct WordHlKey {
    edit: usize,
    rev: u64,
    sel: (usize, usize),
    scroll: (isize, i32),
    zoom: i32,
    font: usize,
    dpi: u32,
    wrap: bool,
    /// Settings › Tab width: a tab before the word moves its box.
    tab: usize,
    view: (i32, i32, i32, i32),
}

/// How `arrow_fit` draws one arrow: the font, the glyph's width, its y offset
/// from the line top, and the width of the characters that it covers.
type ArrowFit = (HFONT, i32, i32, i32);

impl App {
    // ------------------------------------------------------------ brackets

    /// Outline the bracket at the caret and its partner. Invalidates the old
    /// and new outlines; `paint_brackets` draws them after the control paints.
    pub(super) fn update_brackets(&mut self) {
        self.sync_marks();
        let e = self.edit();
        if e.is_null() || !self.preview().is_null() {
            return;
        }
        self.update_word_highlights();
        let (s, end) = self.sel();
        let pair = if s == end { lines::match_bracket(&self.doc().shadow, s) } else { None };
        self.doc_mut().brackets = pair;
        unsafe {
            let scroll = (SendMessageW(e, EM_GETFIRSTVISIBLELINE, 0, 0), GetScrollPos(e, SB_HORZ));
            let cells = self.bracket_cells(e);
            // The caret event comes after each caret move: an outline that
            // did not change needs no paint (a paint costs about 1 ms).
            let key = |c: &[Option<RECT>; 2]| c.map(|r| r.map(|r| (r.left, r.top, r.right, r.bottom)));
            if scroll == self.bracket_scroll && key(&cells) == key(&self.bracket_rects) {
                return;
            }
            let mut old = self.bracket_rects;
            if scroll != self.bracket_scroll && old.iter().any(Option::is_some) {
                if scroll.1 != self.bracket_scroll.1 {
                    InvalidateRect(e, std::ptr::null(), 0);
                    old = [None, None];
                } else {
                    // The control scrolled the old outline along with the text.
                    // A cell is one line high.
                    for r in old.iter_mut().flatten() {
                        OffsetRect(r, 0, (self.bracket_scroll.0 - scroll.0) as i32 * (r.bottom - r.top));
                    }
                }
            }
            for r in old.iter().chain(cells.iter()).flatten() {
                InvalidateRect(e, r, 0);
            }
        }
    }

    /// The editor cells of the outlined brackets that show, in client coordinates.
    pub(super) fn bracket_cells(&self, e: HWND) -> [Option<RECT>; 2] {
        let Some((a, b)) = self.doc().brackets.filter(|_| self.layers()) else { return [None, None] };
        unsafe {
            let mut view: RECT = std::mem::zeroed();
            SendMessageW(e, EM_GETRECT, 0, &mut view as *mut RECT as isize);
            let dc = GetDC(e);
            let old = SelectObject(dc, self.font as _);
            let mut tm: TEXTMETRICW = std::mem::zeroed();
            GetTextMetricsW(dc, &mut tm);
            SelectObject(dc, old);
            ReleaseDC(e, dc);
            let zoom = self.doc().zoom.max(1);
            let line_h = (tm.tmHeight * zoom / 100).max(1);
            let pos = |i: usize| -> Option<(i32, i32)> {
                let r = SendMessageW(e, EM_POSFROMCHAR, i, 0);
                (r != -1).then_some(((r & 0xFFFF) as i16 as i32, ((r >> 16) & 0xFFFF) as i16 as i32))
            };
            let cell = |i: usize| -> Option<RECT> {
                let (x, y) = pos(i)?;
                let w = match pos(i + 1) {
                    Some((x2, y2)) if y2 == y && x2 > x => x2 - x,
                    _ => (tm.tmAveCharWidth * zoom / 100).max(1),
                };
                let r = RECT { left: x, top: y, right: x + w, bottom: y + line_h };
                (r.right > view.left && r.left < view.right && r.bottom > view.top && r.top < view.bottom).then_some(r)
            };
            [cell(a), cell(b)]
        }
    }

    /// After the editor paints: draw the bracket outlines over it, into `into`
    /// (the colored paint's memory DC), or on the screen when it is null.
    pub(super) fn paint_brackets(&mut self, e: HWND, into: HDC) {
        if e != self.edit() || !self.preview().is_null() {
            return;
        }
        let cells = self.bracket_cells(e);
        self.bracket_rects = cells;
        self.bracket_scroll = unsafe { (SendMessageW(e, EM_GETFIRSTVISIBLELINE, 0, 0), GetScrollPos(e, SB_HORZ)) };
        if cells.iter().all(Option::is_none) && self.word_hl_rects.is_empty() {
            return;
        }
        unsafe {
            let mut view: RECT = std::mem::zeroed();
            SendMessageW(e, EM_GETRECT, 0, &mut view as *mut RECT as isize);
            let dc = if into.is_null() {
                HideCaret(e);
                GetDC(e)
            } else {
                into
            };
            let saved = SaveDC(dc);
            IntersectClipRect(dc, view.left, view.top, view.right, view.bottom);
            self.paint_word_highlights(e, dc, &view);
            let brush = CreateSolidBrush(theme::palette().text_secondary);
            for r in cells.iter().flatten() {
                FrameRect(dc, r, brush);
            }
            DeleteObject(brush as _);
            RestoreDC(dc, saved);
            if into.is_null() {
                ReleaseDC(e, dc);
                ShowCaret(e);
            }
        }
    }

    // ------------------------------------------------------------ smart word highlighting

    /// The cache key for the rects the compute step would produce now:
    /// edit, doc revision, selection, scroll (first visible line and
    /// horizontal position, which matters with wrap off), zoom, font,
    /// DPI, wrap and the viewport rect. Three cheap queries, no
    /// EM_POSFROMCHAR.
    fn word_hl_key(&self, e: HWND, sel: (usize, usize)) -> WordHlKey {
        unsafe {
            let mut view: RECT = std::mem::zeroed();
            SendMessageW(e, EM_GETRECT, 0, &mut view as *mut RECT as isize);
            WordHlKey {
                edit: e as usize,
                rev: self.doc().rev,
                sel,
                scroll: (SendMessageW(e, EM_GETFIRSTVISIBLELINE, 0, 0), GetScrollPos(e, SB_HORZ)),
                zoom: self.doc().zoom,
                font: self.font as usize,
                dpi: self.dpi,
                wrap: self.settings.wrap,
                tab: self.settings.tab_width,
                view: (view.left, view.top, view.right, view.bottom),
            }
        }
    }

    /// Update Smart Word Highlighting rects and status-bar match count when a
    /// single whole word (len >= 2) is selected. Zero-allocation steady state on
    /// visible viewport lines only.
    pub(super) fn update_word_highlights(&mut self) {
        let e = self.edit();
        if e.is_null() || self.overlay_active() || self.doc().large_mode {
            return;
        }
        let (s, end) = self.sel();
        let shadow = &self.doc().shadow;
        // The marks of Find show the matches: not two kinds of marks at once.
        let marks = self.marks_on(e);
        let word = if marks { None } else { lines::selected_smart_word(shadow, s, end) };
        let key = self.word_hl_key(e, (s, end));
        if word.is_none() {
            let had_rects = !self.word_hl_rects.is_empty();
            if had_rects {
                unsafe {
                    for r in &self.word_hl_rects {
                        InvalidateRect(e, r, 0);
                    }
                }
                self.word_hl_rects.clear();
                self.word_hl_hits.clear();
            }
            self.word_hl_key = (!marks).then_some(key);
            self.word_hl_count = 0;
            if self.word_hl_msg_active {
                self.word_hl_msg_active = false;
                if !self.status.link {
                    self.status.set(status::MESSAGE, "");
                }
            }
            return;
        }
        let word = word.unwrap();
        if self.word_hl_key == Some(key) {
            return;
        }
        // The match count depends on the word only: recount when the edit,
        // the text or the selection changed, not on scroll, view or zoom.
        let recount = match self.word_hl_key {
            None => true,
            Some(k) => k.edit != key.edit || k.rev != key.rev || k.sel != key.sel,
        };
        if recount {
            let count = if shadow.len() <= 200_000 {
                lines::count_word_occurrences(shadow, word)
            } else {
                0
            };
            self.word_hl_count = count;
            if count > 0 && !self.status.link {
                let tr = i18n::tr();
                let msg = if count == 1 {
                    tr.status_word_match_one.to_string()
                } else {
                    format!("{count} {}", tr.status_word_match_many_suffix)
                };
                self.status.set(status::MESSAGE, &msg);
                self.word_hl_msg_active = true;
            }
        }
        unsafe {
            for r in &self.word_hl_rects {
                InvalidateRect(e, r, 0);
            }
        }
        self.compute_visible_word_rects(e, s, end);
        unsafe {
            for r in &self.word_hl_rects {
                InvalidateRect(e, r, 0);
            }
        }
    }

    fn compute_visible_word_rects(&mut self, e: HWND, sel_start: usize, sel_end: usize) {
        self.word_hl_key = Some(self.word_hl_key(e, (sel_start, sel_end)));
        self.word_hl_rects.clear();
        if !self.layers() {
            return;
        }
        let shadow = &self.doc().shadow;
        let Some(word) = lines::selected_smart_word(shadow, sel_start, sel_end) else { return };
        unsafe {
            let mut view: RECT = std::mem::zeroed();
            SendMessageW(e, EM_GETRECT, 0, &mut view as *mut RECT as isize);
            let dc = GetDC(e);
            let old = SelectObject(dc, self.font as _);
            let mut tm: TEXTMETRICW = std::mem::zeroed();
            GetTextMetricsW(dc, &mut tm);
            SelectObject(dc, old);
            ReleaseDC(e, dc);
            let zoom = self.doc().zoom.max(1);
            let line_h = (tm.tmHeight * zoom / 100).max(1);
            let vis_lines = ((view.bottom - view.top) / line_h + 2).max(1) as usize;
            let first_line = SendMessageW(e, EM_GETFIRSTVISIBLELINE, 0, 0).max(0) as usize;
            let total_lines = SendMessageW(e, EM_GETLINECOUNT, 0, 0).max(1) as usize;
            let start_char = SendMessageW(e, EM_LINEINDEX, first_line.min(total_lines - 1), 0).max(0) as usize;
            let end_line = (first_line + vis_lines).min(total_lines);
            let end_char = if end_line >= total_lines {
                shadow.len()
            } else {
                SendMessageW(e, EM_LINEINDEX, end_line, 0).max(start_char as isize) as usize
            };
            let shadow_ptr = shadow.as_ptr();
            let shadow_len = shadow.len();
            let word_ptr = word.as_ptr();
            let word_len = word.len();
            let shadow_slice = std::slice::from_raw_parts(shadow_ptr, shadow_len);
            let word_slice = std::slice::from_raw_parts(word_ptr, word_len);
            lines::find_word_occurrences_in_range(
                shadow_slice,
                word_slice,
                start_char,
                end_char,
                (sel_start, sel_end),
                256,
                &mut self.word_hl_hits,
            );
            let pos = |i: usize| -> Option<(i32, i32)> {
                let r = SendMessageW(e, EM_POSFROMCHAR, i, 0);
                (r != -1).then_some(((r & 0xFFFF) as i16 as i32, ((r >> 16) & 0xFFFF) as i16 as i32))
            };
            let avg_w = (tm.tmAveCharWidth * zoom / 100).max(1);
            for &(hs, he) in &self.word_hl_hits {
                let Some((x1, y1)) = pos(hs) else { continue };
                let x2 = match pos(he) {
                    Some((rx, ry)) if ry == y1 && rx > x1 => rx,
                    _ => x1 + (he - hs) as i32 * avg_w,
                };
                let r = RECT { left: x1, top: y1, right: x2, bottom: y1 + line_h };
                if r.right > view.left && r.left < view.right && r.bottom > view.top && r.top < view.bottom {
                    self.word_hl_rects.push(r);
                }
            }
        }
    }

    unsafe fn paint_word_highlights(&mut self, e: HWND, dc: HDC, view: &RECT) {
        if self.marks_on(e) {
            return;
        }
        let (s, end) = self.sel();
        if self.word_hl_key != Some(self.word_hl_key(e, (s, end))) {
            self.compute_visible_word_rects(e, s, end);
        }
        if self.word_hl_rects.is_empty() {
            return;
        }
        let dark = theme::is_dark();
        let (r_ch, g_ch, b_ch, alpha): (u8, u8, u8, u8) = if dark {
            (96, 205, 255, 58)
        } else {
            (0, 103, 192, 46)
        };
        let pr = ((r_ch as u16 * alpha as u16) / 255) as u32;
        let pg = ((g_ch as u16 * alpha as u16) / 255) as u32;
        let pb = ((b_ch as u16 * alpha as u16) / 255) as u32;
        let pixel: u32 = ((alpha as u32) << 24) | (pr << 16) | (pg << 8) | pb;
        let border_col = if dark { 0x00C89B48 } else { 0x00C06700 };
        if !self.word_hl_surf.ensure(dc, pixel, border_col) {
            return;
        }
        for r in &self.word_hl_rects {
            if r.right > view.left && r.left < view.right && r.bottom > view.top && r.top < view.bottom {
                self.word_hl_surf.blend(dc, r);
                FrameRect(dc, r, self.word_hl_surf.border);
            }
        }
    }

    // ------------------------------------------------------------ syntax colors

    /// The active editor gets colors: the setting is on, the tab shows its
    /// text (no preview), its file has a colored type (`syntax::kind`), no
    /// IME composition runs and Windows high contrast is off.
    pub(super) fn colors_on(&self) -> bool {
        self.settings.syntax && self.layers() && !self.doc().large_mode && !self.doc().image_hex_readonly && self.composing != self.edit() && !self.overlay_active() && self.syntax_kind().is_some() && !theme::high_contrast()
    }

    /// Editor `e` (a tab's editor or the split clone) shows whitespace marks:
    /// View › Show whitespace is on and its tab shows plain text (not a large
    /// file or a hex view). The active editor also needs no IME composition
    /// and no viewer over it.
    pub(super) fn whitespace_for(&self, e: HWND) -> bool {
        self.settings.show_whitespace && self.marked_doc(e).is_some()
    }

    /// The tab of editor `e`, when marks can go over its text (`whitespace_for`).
    fn marked_doc(&self, e: HWND) -> Option<&Doc> {
        if e.is_null() || !self.layers() {
            return None;
        }
        let active = e == self.edit() || e == self.split_clone_edit;
        let d = if active { self.docs.get(self.cur) } else { self.docs.iter().find(|d| d.edit == e) }?;
        if d.large_mode || d.image_hex_readonly || d.binary_readonly || self.composing == e {
            return None;
        }
        (e != self.edit() || !self.overlay_active()).then_some(d)
    }

    /// Editor `e` paints through `paint_colored`, with layers or none: with the control's
    /// own paint a frame can show the bare background between the erase and the text.
    /// The control draws an IME composition itself, and a read-only text with no layer
    /// (its background is another brush).
    pub(super) fn buffered(&self, e: HWND) -> bool {
        let read_only = unsafe { GetWindowLongW(e, GWL_STYLE) } as u32 & ES_READONLY as u32 != 0;
        self.composing != e && (!read_only || if e == self.edit() { self.overpaint_on() } else { self.marks_for(e) })
    }

    /// WM_PAINT of editor `e` is for lines that a scroll brought in, and nothing goes over them.
    /// The control draws these itself, only these and each line with its background, so no frame
    /// is bare. `paint_colored` costs a draw of the whole view. Only lines with
    /// no selection and only ASCII letters: other text (a tab, right to left, a character of
    /// another font) gets other edge pixels on the screen than in the memory bitmap.
    pub(super) unsafe fn scrolled_in(&self, e: HWND) -> bool {
        let (mut new, mut view): (RECT, RECT) = std::mem::zeroed();
        let (start, end) = dialogs::edit_sel(e);
        SendMessageW(e, EM_GETRECT, 0, &mut view as *mut RECT as isize);
        start == end
            && GetUpdateRect(e, &mut new, 0) != 0
            && new.left >= view.left
            && new.right <= view.right
            && new.top >= view.top
            && new.bottom <= view.bottom
            && (new.bottom - new.top) * 2 < view.bottom - view.top
            && !(e == self.edit() && (self.doc().brackets.is_some() || !self.word_hl_rects.is_empty() || self.colors_on()))
            && !self.marks_for(e)
            && {
                let line_at = |y: i32| {
                    let first = SendMessageW(e, EM_GETFIRSTVISIBLELINE, 0, 0) as usize;
                    // The answer has the low 16 bits of the line.
                    let r = SendMessageW(e, EM_CHARFROMPOS, 0, ((y as isize) << 16) | view.left as isize) as usize;
                    first + ((r >> 16).wrapping_sub(first) & 0xFFFF)
                };
                let start = SendMessageW(e, EM_LINEINDEX, line_at(new.top), 0) as i32;
                let end = SendMessageW(e, EM_LINEINDEX, line_at(new.bottom - 1) + 1, 0) as i32;
                with_edit_text(e, |t| {
                    let lines = t.get(start.max(0) as usize..if end < 0 { t.len() } else { end as usize });
                    lines.is_some_and(|l| l.len() < 16_384 && l.iter().all(|&c| (32..127).contains(&c) || c == 13 || c == 10))
                })
            }
    }

    /// The active editor has a layer over its text that stays: colors, whitespace marks,
    /// arrows or the marks of Find. The gray hint is not one: it comes and goes with the keys.
    pub(super) fn layers_on(&self) -> bool {
        self.colors_on() || self.marks_on(self.edit()) || self.whitespace_for(self.edit()) || self.arrows_for(self.edit())
    }

    /// The control must not draw the active editor's text by itself (`quiet`).
    pub(super) fn overpaint_on(&self) -> bool {
        hint::shown(self.edit()) || self.layers_on()
    }

    /// Editor `e` has whitespace marks, arrows, marks of Find or a gray hint to paint. This can read the
    /// visible text: ask only for a message that paints.
    pub(super) fn marks_for(&self, e: HWND) -> bool {
        hint::shown(e) || self.marks_on(e) || self.whitespace_for(e) || self.arrows_for(e)
    }

    /// View › Show arrows is on and the visible text of editor `e` has a typed
    /// arrow (`crate::arrows`). An editor with none keeps the control's own paint.
    pub(super) fn arrows_for(&self, e: HWND) -> bool {
        if !self.settings.show_arrows {
            return false;
        }
        let Some(d) = self.marked_doc(e) else { return false };
        let comment_end = d.path.as_deref().is_some_and(arrows::has_comment_end);
        unsafe {
            let mut view: RECT = std::mem::zeroed();
            SendMessageW(e, EM_GETRECT, 0, &mut view as *mut RECT as isize);
            let (mut num, mut den) = (0i32, 0i32);
            SendMessageW(e, EM_GETZOOM, &mut num as *mut i32 as usize, &mut den as *mut i32 as isize);
            if num <= 0 || den <= 0 {
                (num, den) = (1, 1);
            }
            let mut lf: LOGFONTW = std::mem::zeroed();
            GetObjectW(self.font, std::mem::size_of::<LOGFONTW>() as i32, &mut lf as *mut LOGFONTW as *mut _);
            // A line is at least as high as the font: at least the rows that show.
            let rows = (view.bottom - view.top).max(0) / scaled_height(lf.lfHeight, num, den).abs().max(1) + 2;
            let line_index = |l: usize| -> Option<usize> {
                let r = SendMessageW(e, EM_LINEINDEX, l, 0) as i32;
                (r >= 0).then_some(r as usize)
            };
            let first = SendMessageW(e, EM_GETFIRSTVISIBLELINE, 0, 0).max(0) as usize;
            let Some(from) = line_index(first) else { return false };
            let end = line_index(first + rows as usize);
            with_edit_text(e, |t| {
                let to = end.unwrap_or(t.len());
                if to.saturating_sub(from) <= syntax::MAX_LINE {
                    return arrows::next(t, from, to, comment_end).is_some();
                }
                // A very long line is in view: row by row, without it.
                let mut ls = from;
                for k in 1..=rows as usize {
                    let le = line_index(first + k).unwrap_or(t.len());
                    if le.saturating_sub(ls) <= syntax::MAX_LINE && arrows::next(t, ls, le, comment_end).is_some() {
                        return true;
                    }
                    ls = le;
                }
                false
            })
        }
    }

    /// Only arrows are painted over editor `e`, and a typed character changes no
    /// row that has one: the control can draw that row itself. This halves the
    /// time of a key in a plain file with an arrow in view (2.7 to 1.6 ms).
    /// A new arrow at the caret shows as typed. With word wrap on, a character
    /// can move other rows.
    pub(super) fn types_beside_arrows(&self, e: HWND) -> bool {
        let (s, end) = self.sel();
        if s != end || self.settings.wrap || self.marks_on(e) || self.colors_on() || self.whitespace_for(e) {
            return false;
        }
        let Some(d) = self.marked_doc(e) else { return false };
        let comment_end = d.path.as_deref().is_some_and(arrows::has_comment_end);
        let row = unsafe { SendMessageW(e, EM_LINEINDEX, SendMessageW(e, EM_LINEFROMCHAR, s, 0).max(0) as usize, 0) }.max(0) as usize;
        with_edit_text(e, |t| {
            let row = row.min(t.len());
            let near = &t[row..t.len().min(row + 4096)];
            // The end of the row, or a long row: the usual way.
            let Some(n) = near.iter().position(|&c| c == 13 || c == 10).or((near.len() < 4096).then_some(near.len())) else { return false };
            arrows::next(t, row, row + n, comment_end).is_none()
        })
    }

    /// The start of the arrow of editor `e` that the caret position `c` touches:
    /// it shows as typed while the caret is there.
    pub(super) fn arrow_at(&self, e: HWND, c: usize) -> Option<usize> {
        if !self.settings.show_arrows {
            return None;
        }
        let comment_end = self.marked_doc(e)?.path.as_deref().is_some_and(arrows::has_comment_end);
        with_edit_text(e, |t| arrows::touching(t, c, comment_end)).map(|a| a.start)
    }

    /// Repaint every editor and the split clone (a setting of their paint changed).
    pub(super) fn invalidate_editors(&self) {
        for e in self.docs.iter().map(|d| d.edit).chain(std::iter::once(self.split_clone_edit)) {
            if !e.is_null() {
                unsafe { InvalidateRect(e, std::ptr::null(), 0) };
            }
        }
    }

    /// The colored file type of the active tab, by its file name.
    pub(super) fn syntax_kind(&self) -> Option<syntax::Kind> {
        self.docs.get(self.cur).and_then(|d| d.path.as_deref()).and_then(syntax::kind)
    }

    /// The editor font at the editor's zoom. The control scales the font
    /// height by the zoom and rounds it (measured to the pixel, SYNTAX.md).
    pub(super) fn syntax_font(&mut self, e: HWND) -> HFONT {
        let (mut num, mut den) = (0i32, 0i32);
        unsafe { SendMessageW(e, EM_GETZOOM, &mut num as *mut i32 as usize, &mut den as *mut i32 as isize) };
        if num <= 0 || den <= 0 {
            (num, den) = (1, 1);
        }
        let key = (self.font as usize, num, den);
        if self.syn_font.is_null() || self.syn_key != key {
            unsafe {
                if !self.syn_font.is_null() {
                    DeleteObject(self.syn_font);
                }
                let mut lf: LOGFONTW = std::mem::zeroed();
                GetObjectW(self.font, std::mem::size_of::<LOGFONTW>() as i32, &mut lf as *mut LOGFONTW as *mut _);
                lf.lfHeight = scaled_height(lf.lfHeight, num, den);
                self.syn_font = CreateFontIndirectW(&lf);
                // The arrow font has the same size: `arrow_fit` makes it again.
                if !self.arrow_font.is_null() {
                    DeleteObject(self.arrow_font);
                    self.arrow_font = std::ptr::null_mut();
                }
            }
            self.syn_key = key;
        }
        self.syn_font
    }

    /// WM_PAINT of an editor, double-buffered: the control paints into
    /// a memory bitmap, the colors and the bracket outlines go on top, and one
    /// BitBlt puts it on the screen. So no frame shows the text plain.
    pub(super) fn paint_colored(&mut self, e: HWND) -> LRESULT {
        unsafe {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(e, &mut ps);
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(e, &mut rc);
            let (w, h) = (rc.right.max(1), rc.bottom.max(1));
            let mdc = self.paint_buf.ensure(hdc, w, h);
            if mdc.is_null() {
                EndPaint(e, &ps);
                return 0;
            }
            let p = ps.rcPaint;
            // A paint with nothing to update (an internal paint) would still
            // cost the control's whole draw.
            if p.right <= p.left || p.bottom <= p.top {
                EndPaint(e, &ps);
                return 0;
            }
            let saved = SaveDC(mdc);
            IntersectClipRect(mdc, p.left, p.top, p.right, p.bottom);
            // The control's WM_PRINTCLIENT erase leaves the 16 px inset alone
            // (EDIT has no class brush), and a new bitmap is black: fill it
            // with the brush the control paints its background with.
            let brush = SendMessageW(GetParent(e), WM_CTLCOLOREDIT, mdc as usize, e as isize) as HBRUSH;
            FillRect(mdc, &p, if brush.is_null() { GetSysColorBrush(COLOR_WINDOW) } else { brush });
            DefSubclassProc(e, WM_PRINTCLIENT, mdc as usize, (PRF_CLIENT_ | PRF_ERASEBKGND_) as isize);
            let active = e == self.edit();
            let (colors, marks, arrows) = (active && self.colors_on(), self.whitespace_for(e), self.arrows_for(e));
            if colors {
                self.paint_colors(e, mdc, &p);
            }
            if marks {
                self.paint_whitespace(e, mdc, &p);
            }
            if arrows {
                self.paint_arrows(e, mdc, &p);
            }
            self.paint_marks(e, mdc, &p);
            self.paint_hint(e, mdc);
            RestoreDC(mdc, saved);
            self.paint_brackets(e, mdc);
            BitBlt(hdc, p.left, p.top, p.right - p.left, p.bottom - p.top, mdc, p.left, p.top, SRCCOPY);
            EndPaint(e, &ps);
            if active {
                self.colored_painted = colors || marks || arrows || self.marks_on(e);
            }
        }
        0
    }

    /// Keep where the lines of editor `e` are, for `quiet`: also in a tab with no layer.
    pub(super) unsafe fn note_lines(&mut self, e: HWND) {
        let y = |line: usize| {
            let i = SendMessageW(e, EM_LINEINDEX, line, 0) as i32;
            let r = if i < 0 { -1 } else { SendMessageW(e, EM_POSFROMCHAR, i as usize, 0) as i32 };
            (r != -1).then_some((r >> 16) as i16 as i32)
        };
        let first = SendMessageW(e, EM_GETFIRSTVISIBLELINE, 0, 0) as usize;
        let mut view: RECT = std::mem::zeroed();
        SendMessageW(e, EM_GETRECT, 0, &mut view as *mut RECT as isize);
        let top = y(first).unwrap_or(view.top);
        let height = match y(first + 1) {
            Some(next) if next > top => next - top,
            _ => {
                let dc = GetDC(e);
                let old = SelectObject(dc, self.syntax_font(e));
                let mut tm: TEXTMETRICW = std::mem::zeroed();
                GetTextMetricsW(dc, &mut tm);
                SelectObject(dc, old);
                ReleaseDC(e, dc);
                tm.tmHeight.max(1)
            }
        };
        self.paint_line = (height, top);
    }

    /// View › Show whitespace: a faint arrow over each tab and a faint middle
    /// dot over each space of the lines in `clip`, over the control's paint in
    /// `dc`. The text, copy and save do not change. x comes from GDI extents
    /// from the line start (as in `paint_colors`), a tab ending at the next stop
    /// (`whitespace::marks`). Line ends get no mark. Ceiling: a visual line of
    /// more than 16,384 characters before its last space stays bare.
    pub(super) fn paint_whitespace(&mut self, e: HWND, dc: HDC, clip: &RECT) {
        let font = self.syntax_font(e);
        let (bg, fg) = if theme::high_contrast() {
            unsafe { (GetSysColor(COLOR_WINDOW), GetSysColor(COLOR_WINDOWTEXT)) }
        } else {
            let (bg, colors) = theme::syntax_colors();
            (bg, colors[0])
        };
        let ink = theme::mix(bg, fg, if theme::is_dark() { 0.34 } else { 0.30 });
        let tab_cols = self.settings.tab_width as i32;
        unsafe {
            let mut view: RECT = std::mem::zeroed();
            SendMessageW(e, EM_GETRECT, 0, &mut view as *mut RECT as isize);
            let old = SelectObject(dc, font);
            let mut tm: TEXTMETRICW = std::mem::zeroed();
            GetTextMetricsW(dc, &mut tm);
            let pos = |i: usize| -> Option<(i32, i32)> {
                let r = SendMessageW(e, EM_POSFROMCHAR, i, 0);
                (r as i32 != -1).then_some(((r & 0xFFFF) as u16 as i16 as i32, ((r >> 16) & 0xFFFF) as u16 as i16 as i32))
            };
            let line_index = |l: usize| -> Option<usize> {
                let r = SendMessageW(e, EM_LINEINDEX, l, 0) as i32;
                (r >= 0).then_some(r as usize)
            };
            let first = SendMessageW(e, EM_GETFIRSTVISIBLELINE, 0, 0) as usize;
            let Some(p0) = line_index(first).and_then(pos) else {
                SelectObject(dc, old);
                return;
            };
            let lh = match line_index(first + 1).and_then(pos) {
                Some(b) if b.1 > p0.1 => b.1 - p0.1,
                _ => tm.tmHeight.max(1),
            };
            let (x0, top) = p0;
            if e == self.edit() {
                self.paint_line = (lh, top);
            }
            // The edit control's own tab stop: 4 dialog units are one average
            // character (set_tab_stops), the classic alphabet average.
            let mut sz = SIZE::default();
            let abc: Vec<u16> = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz".encode_utf16().collect();
            GetTextExtentPoint32W(dc, abc.as_ptr(), abc.len() as i32, &mut sz);
            let avg = ((sz.cx / 26 + 1) / 2).max(1);
            let pen_w = (lh / 16).max(1);
            let pen = CreatePen(PS_SOLID, pen_w, ink);
            let brush = CreateSolidBrush(ink);
            let old_pen = SelectObject(dc, pen);
            with_edit_text(e, |t| {
                let k_lo = ((clip.top.max(view.top) - top) / lh).max(0) as usize;
                let k_hi = ((clip.bottom.min(view.bottom) - 1 - top) / lh).max(0) as usize;
                let mut vs: Vec<usize> = Vec::with_capacity(k_hi - k_lo + 2);
                for k in k_lo..=k_hi + 1 {
                    match line_index(first + k) {
                        Some(li) if li <= t.len() => vs.push(li),
                        _ => break,
                    }
                }
                let lines = vs.len().min(k_hi - k_lo + 1);
                // A visible line that starts with a tab gives the stop width exactly.
                let tab_px = (0..lines)
                    .find(|&j| t.get(vs[j]) == Some(&9) && vs[j] + 1 < t.len())
                    .and_then(|j| pos(vs[j] + 1))
                    .map(|(x, _)| x - x0)
                    .filter(|w| *w > 0)
                    .unwrap_or(tab_cols * avg);
                let mut adv: Vec<i32> = Vec::new();
                let mut dx: Vec<i32> = Vec::new();
                let mut marks: Vec<(bool, i32, i32)> = Vec::new();
                let dot = (lh / 8).max(2);
                let head = (lh / 6).max(2);
                for j in 0..lines {
                    let ls = vs[j];
                    let mut le = vs.get(j + 1).copied().unwrap_or(t.len()).min(t.len());
                    while le > ls && (t[le - 1] == 10 || t[le - 1] == 13) {
                        le -= 1;
                    }
                    let Some(last) = t[ls..le].iter().rposition(|&c| c == 9 || c == 32) else { continue };
                    if last > 16_384 {
                        continue;
                    }
                    let seg = &t[ls..=ls + last];
                    adv.clear();
                    adv.resize(seg.len(), 0);
                    let mut i = 0;
                    while i < seg.len() {
                        if seg[i] == 9 {
                            i += 1;
                            continue;
                        }
                        let mut k = i;
                        while k < seg.len() && seg[k] != 9 {
                            k += 1;
                        }
                        dx.clear();
                        dx.resize(k - i, 0);
                        let mut s2 = SIZE::default();
                        GetTextExtentExPointW(dc, seg[i..].as_ptr(), (k - i) as i32, 0, std::ptr::null_mut(), dx.as_mut_ptr(), &mut s2);
                        let mut prev = 0;
                        for (n, d) in dx.iter().enumerate() {
                            adv[i + n] = d - prev;
                            prev = *d;
                        }
                        i = k;
                    }
                    marks.clear();
                    crate::whitespace::marks(seg, &adv, x0, tab_px, &mut marks);
                    let y = top + (k_lo + j) as i32 * lh;
                    let cy = y + lh / 2;
                    for &(is_tab, l, r) in &marks {
                        if r < view.left || l > view.right {
                            continue;
                        }
                        if is_tab {
                            let pad = ((r - l) / 8).max(1);
                            let (a, b) = (l + pad, r - pad);
                            if b - a < 3 {
                                continue;
                            }
                            let h = head.min((b - a) / 2);
                            MoveToEx(dc, a, cy, std::ptr::null_mut());
                            LineTo(dc, b, cy);
                            MoveToEx(dc, b - h, cy - h, std::ptr::null_mut());
                            LineTo(dc, b, cy);
                            LineTo(dc, b - h - 1, cy + h + 1);
                        } else {
                            let cx = (l + r) / 2;
                            let rc = RECT { left: cx - dot / 2, top: cy - dot / 2, right: cx - dot / 2 + dot, bottom: cy - dot / 2 + dot };
                            FillRect(dc, &rc, brush);
                        }
                    }
                }
            });
            SelectObject(dc, old_pen);
            DeleteObject(pen as _);
            DeleteObject(brush as _);
            SelectObject(dc, old);
        }
    }

    /// View › Show arrows: each typed arrow of the lines in `clip` as one glyph,
    /// centered in the cells of its characters, over the control's paint in `dc`.
    /// An arrow that the caret or the selection touches stays as typed, and so
    /// does one that no font can draw in its width, and one in a line of more
    /// than `syntax::MAX_LINE` characters or with right-to-left letters.
    pub(super) fn paint_arrows(&mut self, e: HWND, dc: HDC, clip: &RECT) {
        let Some(d) = self.marked_doc(e) else { return };
        let comment_end = d.path.as_deref().is_some_and(arrows::has_comment_end);
        let rev = d.rev;
        let kind = if e == self.edit() && self.colors_on() { self.syntax_kind() } else { None };
        let colors = theme::syntax_colors().1;
        let font = self.syntax_font(e);
        unsafe {
            // The control's own colors for its text, in this theme.
            SendMessageW(GetParent(e), WM_CTLCOLOREDIT, dc as usize, e as isize);
            let plain = GetTextColor(dc);
            let mut view: RECT = std::mem::zeroed();
            SendMessageW(e, EM_GETRECT, 0, &mut view as *mut RECT as isize);
            let (mut ss, mut se) = (0u32, 0u32);
            SendMessageW(e, EM_GETSEL, &mut ss as *mut u32 as usize, &mut se as *mut u32 as isize);
            let sel = (ss as usize, se as usize);
            let old = SelectObject(dc, font);
            let mut tm: TEXTMETRICW = std::mem::zeroed();
            GetTextMetricsW(dc, &mut tm);
            let pos = |i: usize| -> Option<(i32, i32)> {
                let r = SendMessageW(e, EM_POSFROMCHAR, i, 0);
                (r as i32 != -1).then_some(((r & 0xFFFF) as u16 as i16 as i32, ((r >> 16) & 0xFFFF) as u16 as i16 as i32))
            };
            let line_index = |l: usize| -> Option<usize> {
                let r = SendMessageW(e, EM_LINEINDEX, l, 0) as i32;
                (r >= 0).then_some(r as usize)
            };
            let first = SendMessageW(e, EM_GETFIRSTVISIBLELINE, 0, 0) as usize;
            let Some(p0) = line_index(first).and_then(pos) else {
                SelectObject(dc, old);
                return;
            };
            let lh = match line_index(first + 1).and_then(pos) {
                Some(b) if b.1 > p0.1 => b.1 - p0.1,
                _ => tm.tmHeight.max(1),
            };
            let top = p0.1;
            if e == self.edit() {
                self.paint_line = (lh, top);
            }
            with_edit_text(e, |t| {
                let k_lo = ((clip.top.max(view.top) - top) / lh).max(0) as usize;
                let k_hi = ((clip.bottom.min(view.bottom) - 1 - top) / lh).max(0) as usize;
                let row_at = |k: usize| line_index(first + k).filter(|&li| li <= t.len());
                let Some(from) = row_at(k_lo) else { return };
                let mut cache = std::mem::take(&mut self.span_cache);
                // For each arrow: (font, glyph width, y offset, width of the typed text).
                let mut fits: [Option<Option<ArrowFit>>; arrows::COUNT] = [None; arrows::COUNT];
                let mut ls = from;
                for k in k_lo..=k_hi {
                    let end = row_at(k + 1);
                    let le = end.unwrap_or(t.len()).max(ls);
                    let y = top + k as i32 * lh;
                    let (mut i, mut stop) = (ls, le);
                    if le - ls > syntax::MAX_LINE || arrows::next(t, ls, le, comment_end).is_none() || arrows::has_rtl(&t[ls..le]) {
                        i = le;
                    } else if le - ls > 256 {
                        // Only the part in view: EM_POSFROMCHAR gives 16 bits of x.
                        i = char_at(e, view.left, y + lh / 2, ls).min(le).saturating_sub(4).max(ls);
                        stop = (char_at(e, view.right - 1, y + lh / 2, ls).min(le) + 5).min(le);
                    }
                    let mut known: Option<(usize, i32)> = None;
                    while let Some(a) = arrows::next(t, i, stop, comment_end) {
                        i = a.end;
                        if sel.0 <= a.end && sel.1 >= a.start {
                            continue;
                        }
                        let fit = match fits[a.index] {
                            Some(f) => f,
                            None => {
                                let f = self.arrow_fit(dc, font, tm.tmAscent, a.glyph, &t[a.start..a.end]);
                                fits[a.index] = Some(f);
                                f
                            }
                        };
                        let Some((glyph_font, gw, dy, w)) = fit else { continue };
                        // One EM_POSFROMCHAR for the row, then GDI extents (see `paint_colors`).
                        let x = match known {
                            Some((p, px)) if t[p..a.start].iter().all(|&c| c != 9 && c < 0x300) => {
                                let mut sz = SIZE::default();
                                GetTextExtentPoint32W(dc, t[p..].as_ptr(), (a.start - p) as i32, &mut sz);
                                px + sz.cx
                            }
                            _ => match pos(a.start) {
                                Some((x, _)) => x,
                                None => continue,
                            },
                        };
                        known = Some((a.start, x));
                        let cell = RECT { left: x.max(view.left), top: y.max(view.top), right: (x + w).min(view.right), bottom: (y + lh).min(view.bottom) };
                        if cell.right <= cell.left || cell.bottom <= cell.top {
                            continue;
                        }
                        let role = kind.and_then(|kind| {
                            // The range of `paint_colors`: its spans are still in the cache.
                            let spans = cache.get(rev, kind, t, from, row_at(k_hi + 1).unwrap_or(t.len()));
                            let n = spans.partition_point(|s| s.1 <= a.start);
                            spans.get(n).filter(|s| s.0 <= a.start).map(|s| s.2)
                        });
                        SetTextColor(dc, role.map_or(plain, |r| colors[r as usize]));
                        SelectObject(dc, glyph_font);
                        ExtTextOutW(dc, x + (w - gw) / 2, y + dy, ETO_OPAQUE | ETO_CLIPPED, &cell, &a.glyph, 1, std::ptr::null());
                        SelectObject(dc, font);
                    }
                    match end {
                        Some(li) => ls = li,
                        None => break,
                    }
                }
                self.span_cache = cache;
            });
            SelectObject(dc, old);
        }
    }

    /// How to draw `glyph` over the characters `typed`: with the editor font
    /// (selected in `dc`), else with Segoe UI Symbol at its size, on the same
    /// baseline. None: neither has the glyph in a width that fits.
    unsafe fn arrow_fit(&mut self, dc: HDC, font: HFONT, ascent: i32, glyph: u16, typed: &[u16]) -> Option<ArrowFit> {
        let extent = |s: &[u16]| {
            let mut sz = SIZE::default();
            GetTextExtentPoint32W(dc, s.as_ptr(), s.len() as i32, &mut sz);
            sz.cx
        };
        let has_glyph = || {
            let mut g = 0xFFFFu16;
            GetGlyphIndicesW(dc, &glyph, 1, &mut g, GGI_MARK_NONEXISTING_GLYPHS);
            g != 0xFFFF
        };
        let w = extent(typed);
        if has_glyph() {
            let gw = extent(&[glyph]);
            if gw <= w {
                return Some((font, gw, 0, w));
            }
        }
        if self.arrow_font.is_null() {
            let mut lf: LOGFONTW = std::mem::zeroed();
            GetObjectW(font, std::mem::size_of::<LOGFONTW>() as i32, &mut lf as *mut LOGFONTW as *mut _);
            lf.lfCharSet = DEFAULT_CHARSET;
            lf.lfPitchAndFamily = 0;
            lf.lfFaceName = [0; 32];
            for (d, s) in lf.lfFaceName.iter_mut().zip("Segoe UI Symbol".encode_utf16()) {
                *d = s;
            }
            self.arrow_font = CreateFontIndirectW(&lf);
        }
        SelectObject(dc, self.arrow_font);
        let mut tm: TEXTMETRICW = std::mem::zeroed();
        GetTextMetricsW(dc, &mut tm);
        let gw = extent(&[glyph]);
        let fits = has_glyph() && gw <= w;
        SelectObject(dc, font);
        fits.then_some((self.arrow_font, gw, ascent - tm.tmAscent, w))
    }

    /// The colored spans of the lines in `clip`, over the control's paint in
    /// `dc`. Positions come from GDI extents from the line start: one
    /// EM_POSFROMCHAR costs 26 to 50 µs in a big file. A selected character, a
    /// tab and a character at or above U+0300 keep the control's own paint.
    // The line number j also gives the line's y and end: an index reads best.
    #[allow(clippy::needless_range_loop)]
    pub(super) fn paint_colors(&mut self, e: HWND, dc: HDC, clip: &RECT) {
        let Some(kind) = self.syntax_kind() else { return };
        let font = self.syntax_font(e);
        let (bg, colors) = theme::syntax_colors();
        unsafe {
            let mut view: RECT = std::mem::zeroed();
            SendMessageW(e, EM_GETRECT, 0, &mut view as *mut RECT as isize);
            let (mut ss, mut se) = (0u32, 0u32);
            SendMessageW(e, EM_GETSEL, &mut ss as *mut u32 as usize, &mut se as *mut u32 as isize);
            let sel = (ss as usize, se as usize);
            let old = SelectObject(dc, font);
            let mut tm: TEXTMETRICW = std::mem::zeroed();
            GetTextMetricsW(dc, &mut tm);
            let pos = |i: usize| -> Option<(i32, i32)> {
                let r = SendMessageW(e, EM_POSFROMCHAR, i, 0);
                (r as i32 != -1).then_some(((r & 0xFFFF) as u16 as i16 as i32, ((r >> 16) & 0xFFFF) as u16 as i16 as i32))
            };
            let line_index = |l: usize| -> Option<usize> {
                let r = SendMessageW(e, EM_LINEINDEX, l, 0) as i32;
                (r >= 0).then_some(r as usize)
            };
            let first = SendMessageW(e, EM_GETFIRSTVISIBLELINE, 0, 0) as usize;
            let Some(l0) = line_index(first) else {
                SelectObject(dc, old);
                return;
            };
            let p0 = pos(l0);
            let lh = match (p0, line_index(first + 1).and_then(pos)) {
                (Some(a), Some(b)) if b.1 > a.1 => b.1 - a.1,
                _ => tm.tmHeight.max(1),
            };
            let top = p0.map_or(view.top, |p| p.1);
            self.paint_line = (lh, top);
            with_edit_text(e, |t| {
                let k_lo = ((clip.top.max(view.top) - top) / lh).max(0) as usize;
                let k_hi = ((clip.bottom.min(view.bottom) - 1 - top) / lh).max(0) as usize;
                let mut vs = std::mem::take(&mut self.paint_vs);
                vs.clear();
                for k in k_lo..=k_hi + 1 {
                    match line_index(first + k) {
                        Some(li) if li <= t.len() => vs.push(li),
                        _ => break,
                    }
                }
                if vs.is_empty() {
                    self.paint_vs = vs;
                    return;
                }
                let lines = vs.len().min(k_hi - k_lo + 1);
                let end_of = |j: usize| vs.get(j + 1).copied().unwrap_or(t.len()).min(t.len());
                let rev = self.docs[self.cur].rev;
                let from_off = vs[0];
                let to_off = end_of(lines - 1);
                let mut cache = std::mem::take(&mut self.span_cache);
                let spans = cache.get(rev, kind, t, from_off, to_off);
                if spans.is_empty() {
                    self.span_cache = cache;
                    self.paint_vs = vs;
                    return;
                }
                let ext = |a: usize, b: usize| -> i32 {
                    if b <= a {
                        return 0;
                    }
                    let mut sz = SIZE::default();
                    GetTextExtentPoint32W(dc, t[a..].as_ptr(), (b - a) as i32, &mut sz);
                    sz.cx
                };
                let line_end = |j: usize| {
                    let (ls, mut le) = (vs[j], end_of(j));
                    while le > ls && (t[le - 1] == 10 || t[le - 1] == 13) {
                        le -= 1;
                    }
                    le
                };
                // The horizontal scroll in pixels, from one visible character
                // of the first line with text and no tab before it.
                let mut xoff: Option<i32> = None;
                for j in 0..lines {
                    let (ls, le) = (vs[j], line_end(j));
                    if le <= ls || le - ls > syntax::MAX_LINE {
                        continue;
                    }
                    let y = top + (k_lo + j) as i32 * lh;
                    let a = if le - ls > 256 { char_at(e, view.left, y + lh / 2, ls).min(le - 1) } else { ls };
                    if t[ls..a].contains(&9) {
                        continue;
                    }
                    if let Some((x, _)) = pos(a) {
                        xoff = Some(ext(ls, a) - (x - view.left));
                    }
                    break;
                }
                let Some(xoff) = xoff else {
                    self.span_cache = cache;
                    self.paint_vs = vs;
                    return;
                };
                let x0 = view.left - xoff;
                // The tab stop width, from a visible line that starts with a tab.
                let mut tab: Option<Option<i32>> = None;
                let mut xs = std::mem::take(&mut self.paint_xs);
                let mut dx = std::mem::take(&mut self.paint_dx);
                xs.clear();
                dx.clear();
                let mut j_span = 0;
                for j in 0..lines {
                    let (ls, le) = (vs[j], line_end(j));
                    if le <= ls || le - ls > syntax::MAX_LINE {
                        continue;
                    }
                    let y = top + (k_lo + j) as i32 * lh;
                    while j_span < spans.len() && spans[j_span].1 <= ls {
                        j_span += 1;
                    }
                    if j_span >= spans.len() || spans[j_span].0 >= le {
                        continue;
                    }
                    // xs[i - fv]: the x of character i, for fv..=lv.
                    let tabbed = t[ls..le].contains(&9);
                    let (fv, lv) = if !tabbed {
                        let (fv, base) = if le - ls > 256 && xoff > 0 {
                            let mut fit = 0;
                            let mut sz = SIZE::default();
                            GetTextExtentExPointW(dc, t[ls..].as_ptr(), (le - ls) as i32, xoff, &mut fit, std::ptr::null_mut(), &mut sz);
                            let fv = (ls + fit.max(0) as usize).saturating_sub(1).max(ls);
                            (fv, ext(ls, fv))
                        } else {
                            (ls, 0)
                        };
                        let lv = if le - fv > 256 {
                            let mut fit = 0;
                            let mut sz = SIZE::default();
                            GetTextExtentExPointW(dc, t[fv..].as_ptr(), (le - fv) as i32, (view.right - view.left) + xoff - base + 64, &mut fit, std::ptr::null_mut(), &mut sz);
                            (fv + fit.max(0) as usize + 2).min(le)
                        } else {
                            le
                        };
                        dx.resize(lv - fv, 0);
                        let mut sz = SIZE::default();
                        if lv > fv {
                            GetTextExtentExPointW(dc, t[fv..].as_ptr(), (lv - fv) as i32, 0, std::ptr::null_mut(), dx.as_mut_ptr(), &mut sz);
                        }
                        xs.clear();
                        xs.push(x0 + base);
                        xs.extend(dx.iter().map(|d| x0 + base + d));
                        (fv, lv)
                    } else {
                        let width = *tab.get_or_insert_with(|| {
                            (0..lines).find(|&j| t.get(vs[j]) == Some(&9)).and_then(|j| pos(vs[j] + 1)).map(|(x, _)| x - x0).filter(|w| *w > 0)
                        });
                        // A very long tabbed line: plain. With no tab stop to measure
                        // from, each tab costs one EM_POSFROMCHAR (26 to 50 µs in a big
                        // file): a row of more than 64 tabs stays plain.
                        if le - ls > 4096 || (width.is_none() && t[ls..le].iter().filter(|&&c| c == 9).count() > 64) {
                            continue;
                        }
                        // Each tab moves to the next stop from the line start.
                        // With no line that starts with a tab on the screen
                        // (`key<TAB>= value`), the control gives the x after
                        // each tab: one EM_POSFROMCHAR for each tab.
                        xs.clear();
                        let mut x = x0;
                        xs.push(x);
                        let mut i = ls;
                        while i < le {
                            if t[i] == 9 {
                                x = match width {
                                    Some(tw) => x0 + ((x - x0) / tw + 1) * tw,
                                    // A tab at the row end: nothing is drawn after it.
                                    None if i + 1 >= le => x,
                                    None => match pos(i + 1) {
                                        Some((px, _)) => px,
                                        None => break,
                                    },
                                };
                                xs.push(x);
                                i += 1;
                                continue;
                            }
                            let mut k = i;
                            while k < le && t[k] != 9 {
                                k += 1;
                            }
                            dx.resize(k - i, 0);
                            let mut sz = SIZE::default();
                            GetTextExtentExPointW(dc, t[i..].as_ptr(), (k - i) as i32, 0, std::ptr::null_mut(), dx.as_mut_ptr(), &mut sz);
                            xs.extend(dx.iter().map(|d| x + d));
                            x += *dx.last().unwrap_or(&0);
                            i = k;
                        }
                        // The control gave no x for a tab: plain.
                        if xs.len() != le - ls + 1 {
                            continue;
                        }
                        (ls, le)
                    };
                    let mut q = j_span;
                    while q < spans.len() && spans[q].0 < le {
                        let (s0, e0, role) = spans[q];
                        q += 1;
                        let (a, b) = (s0.max(ls).max(fv), e0.min(le).min(lv));
                        let mut p = a;
                        while p < b {
                            let keep = |i: usize| (i >= sel.0 && i < sel.1) || t[i] == 9 || t[i] >= 0x300;
                            if keep(p) {
                                p += 1;
                                continue;
                            }
                            let mut k = p;
                            while k < b && !keep(k) {
                                k += 1;
                            }
                            let (x, x_end) = (xs[p - fv], xs[k - fv]);
                            let cell = RECT { left: x.max(view.left), top: y.max(view.top), right: x_end.min(view.right), bottom: (y + lh).min(view.bottom) };
                            if cell.right > cell.left && cell.bottom > cell.top {
                                SetTextColor(dc, colors[role as usize]);
                                SetBkColor(dc, bg);
                                ExtTextOutW(dc, x, y, ETO_OPAQUE | ETO_CLIPPED, &cell, t[p..].as_ptr(), (k - p) as u32, std::ptr::null());
                            }
                            p = k;
                        }
                    }
                }
                self.span_cache = cache;
                self.paint_vs = vs;
                self.paint_xs = xs;
                self.paint_dx = dx;
            });
            SelectObject(dc, old);
        }
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paint_buf_restores_and_frees_gdi_handles_on_resize_and_drop() {
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            assert!(!screen.is_null());
            let mut buf = PaintBuf::empty();
            let dc1 = buf.ensure(screen, 64, 32);
            assert!(!dc1.is_null());
            assert!(!buf.old_bmp.is_null(), "original stock bitmap must be saved for restore");
            assert_eq!(GetCurrentObject(dc1, OBJ_BITMAP as u32), buf.bmp);
            assert_ne!(GetObjectW(buf.bmp, 0, std::ptr::null_mut()), 0, "first bitmap must be live");

            let dc2 = buf.ensure(screen, 128, 64);
            assert!(!dc2.is_null());
            assert_eq!(GetCurrentObject(dc2, OBJ_BITMAP as u32), buf.bmp);
            assert_ne!(GetObjectW(buf.bmp, 0, std::ptr::null_mut()), 0, "second bitmap must be live");

            buf.release();
            assert!(buf.dc.is_null() && buf.bmp.is_null() && buf.old_bmp.is_null());
            ReleaseDC(std::ptr::null_mut(), screen);
        }
    }

    #[test]
    fn word_hl_surface_reuses_handles_and_updates_only_on_color_change() {
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            assert!(!screen.is_null());
            let mut surf = WordHlSurface::empty();
            assert!(surf.ensure(screen, 0x3A_6069FF, 0x00C89B48));
            let (dc1, dib1, brush1) = (surf.mem_dc, surf.dib, surf.border);
            assert!(!dc1.is_null() && !dib1.is_null() && !brush1.is_null());
            assert_eq!(GetCurrentObject(dc1, OBJ_BITMAP as u32), dib1);
            assert_eq!(*surf.bits, 0x3A_6069FF);

            // Same colors: no new GDI objects.
            assert!(surf.ensure(screen, 0x3A_6069FF, 0x00C89B48));
            assert_eq!((surf.mem_dc, surf.dib, surf.border), (dc1, dib1, brush1));

            // New colors: pixel rewritten and brush rebuilt, DC and DIB kept.
            assert!(surf.ensure(screen, 0x2E0067C0, 0x00C06700));
            assert_eq!(surf.mem_dc, dc1);
            assert_eq!(surf.dib, dib1);
            assert_eq!(surf.border_col, 0x00C06700);
            assert_eq!(*surf.bits, 0x2E0067C0);

            surf.release();
            assert!(surf.mem_dc.is_null() && surf.dib.is_null() && surf.border.is_null());
            ReleaseDC(std::ptr::null_mut(), screen);
        }
    }

    #[test]
    fn word_hl_key_hits_identical_and_invalidates_on_each_input() {
        let base = WordHlKey { edit: 0x1000, rev: 7, sel: (10, 15), scroll: (3, 42), zoom: 125, font: 0x2000, dpi: 120, wrap: false, tab: 8, view: (4, 2, 800, 600) };
        assert_eq!(base, base, "identical key must hit");
        let mut m = base; m.edit = 0x1008; assert_ne!(base, m, "tab/edit switch");
        let mut m = base; m.rev += 1; assert_ne!(base, m, "doc edit revision");
        let mut m = base; m.sel = (10, 16); assert_ne!(base, m, "selection change");
        let mut m = base; m.scroll.0 += 1; assert_ne!(base, m, "vertical scroll");
        let mut m = base; m.scroll.1 += 8; assert_ne!(base, m, "horizontal scroll (wrap off)");
        let mut m = base; m.zoom = 100; assert_ne!(base, m, "zoom change");
        let mut m = base; m.font = 0x2008; assert_ne!(base, m, "font change");
        let mut m = base; m.dpi = 96; assert_ne!(base, m, "DPI change");
        let mut m = base; m.wrap = true; assert_ne!(base, m, "wrap toggle");
        let mut m = base; m.tab = 4; assert_ne!(base, m, "tab width change");
        for i in 0..4 {
            let mut m = base;
            match i { 0 => m.view.0 += 1, 1 => m.view.1 += 1, 2 => m.view.2 += 1, _ => m.view.3 += 1 }
            assert_ne!(base, m, "viewport rect component {i}");
        }
    }
}
