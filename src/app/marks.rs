//! The marks of Find and Replace: while one of the two dialogs is open, each match of the
//! search text in the visible part of the editor has a frame and a light fill. A worker of
//! find.rs finds all matches of the text (`text::find_all`, the search of Count and Find next),
//! and they stay here. A paint only looks up the ones on its rows, so neither a key nor a
//! scroll step waits for a search. An edit moves the matches behind it at once, and the
//! next search corrects the rest.

use super::*;

/// What a search looked at. Another tab, another text or another part of it needs a new one.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(super) struct Asked {
    pub(super) tab: u64,
    pub(super) rev: u64,
    pub(super) range: Option<(usize, usize)>,
}

#[derive(Default)]
pub(super) struct Marks {
    /// The text that the hits belong to.
    tab: u64,
    rev: u64,
    hits: Vec<(u32, u32)>,
    /// The last question to the search.
    pub(super) asked: Option<Asked>,
    /// Find goes and Replace comes, or the other way: the marks stay.
    pub(super) keep: bool,
    surf: paint::WordHlSurface,
    rects: Vec<RECT>,
}

impl Marks {
    /// The text of a tab got the change `c` (None: the same text) and has the version `rev` now.
    pub(super) fn edited(&mut self, tab: u64, rev: u64, c: Option<&undo::Change>) {
        if self.tab == tab && !self.hits.is_empty() {
            self.rev = rev;
            if let Some(c) = c {
                shift(&mut self.hits, c.pos, c.removed.len(), c.inserted.len());
            }
        }
    }
}

/// An edit put inserted characters in the place of removed ones: move the hits behind it,
/// and drop the ones that it touched.
pub(crate) fn shift(hits: &mut Vec<(u32, u32)>, pos: usize, removed: usize, inserted: usize) {
    let a = hits.partition_point(|h| h.1 as usize <= pos);
    let b = a + hits[a..].partition_point(|h| (h.0 as usize) < pos + removed);
    let by = (inserted as u32).wrapping_sub(removed as u32);
    if by != 0 {
        for h in &mut hits[b..] {
            *h = (h.0.wrapping_add(by), h.1.wrapping_add(by));
        }
    }
    hits.drain(a..b);
}

/// The control draws a text with these as Windows shapes it, from right to left or with
/// several characters in one sign: only the control knows where such a character is.
fn shaped(c: u16) -> bool {
    matches!(c, 0x0300..=0x036F | 0x0590..=0x109F | 0x1100..=0x11FF | 0x1780..=0x18AF | 0x200B..=0x200F | 0x202A..=0x202E | 0x2066..=0x2069 | 0xD800..=0xDFFF | 0xFB1D..=0xFDFF | 0xFE00..=0xFE0F | 0xFE70..=0xFEFC)
}

/// The width of a tab stop, from the settings: the control makes 4 dialog units one average
/// character of its font (set_tab_stops), and a zoom does not change the stops. `font` is the
/// one without the zoom.
unsafe fn tab_stop(dc: HDC, font: HFONT, cols: usize) -> i32 {
    let abc: Vec<u16> = ('A'..='Z').chain('a'..='z').map(|c| c as u16).collect();
    let mut sz = SIZE::default();
    let old = SelectObject(dc, font);
    GetTextExtentPoint32W(dc, abc.as_ptr(), abc.len() as i32, &mut sz);
    SelectObject(dc, old);
    cols as i32 * ((sz.cx / 26 + 1) / 2).max(1)
}

/// The most characters from the start of a row that are measured. Ceiling: a row that is
/// scrolled sideways past them has no marks.
const MAX_ROW: usize = 65_536;

/// Where the hits are on the rows of editor `e` that `clip` touches, one rectangle for each
/// row of a hit. `dc` has the font of the editor. The hit that is selected (`sel`) is left
/// out: it has the color of the selection. x comes from GDI extents, because one
/// EM_POSFROMCHAR costs 26 to 50 µs in a big file (as in `paint_colors`). `tab_guess`: `tab_stop`.
pub(super) unsafe fn mark_rects(e: HWND, dc: HDC, clip: &RECT, tab_guess: i32, hits: &[(u32, u32)], sel: (usize, usize), out: &mut Vec<RECT>) {
    out.clear();
    let mut view: RECT = std::mem::zeroed();
    SendMessageW(e, EM_GETRECT, 0, &mut view as *mut RECT as isize);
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
    let Some(p0) = line_index(first).and_then(pos) else { return };
    let lh = match line_index(first + 1).and_then(pos) {
        Some(b) if b.1 > p0.1 => b.1 - p0.1,
        _ => tm.tmHeight.max(1),
    };
    let top = p0.1;
    let (y0, y1) = (clip.top.max(view.top), clip.bottom.min(view.bottom));
    if y1 <= y0 {
        return;
    }
    with_edit_text(e, |t| {
        let (k_lo, k_hi) = (((y0 - top) / lh).max(0) as usize, ((y1 - 1 - top) / lh).max(0) as usize);
        let vs: Vec<usize> = (k_lo..=k_hi + 1).map_while(|k| line_index(first + k).filter(|&i| i <= t.len())).collect();
        let rows = vs.len().min(k_hi - k_lo + 1);
        let row_end = |j: usize| vs.get(j + 1).copied().unwrap_or(t.len()).min(t.len());
        let text_end = |j: usize| {
            let mut le = row_end(j);
            while le > vs[j] && (t[le - 1] == 10 || t[le - 1] == 13) {
                le -= 1;
            }
            le
        };
        let measure = |a: usize, b: usize, most: i32, fit: Option<&mut i32>, dx: &mut Vec<i32>| {
            dx.clear();
            dx.resize(b - a, 0);
            let mut sz = SIZE::default();
            let fit = fit.map_or(std::ptr::null_mut(), |f| f as *mut i32);
            GetTextExtentExPointW(dc, t[a..].as_ptr(), (b - a) as i32, most, fit, dx.as_mut_ptr(), &mut sz);
        };
        let mut dx: Vec<i32> = Vec::new();
        // A tab in view gives the stop width exactly: it ends at a multiple of it, which is
        // also the first one behind its start. The guess decides when several widths fit.
        let x_left = p0.0;
        let tab = (0..rows)
            .find_map(|j| {
                let seen = &t[vs[j]..text_end(j).min(vs[j] + 256)];
                let i = vs[j] + seen.iter().position(|&c| c == 9)?;
                let (from, to) = (pos(i)?, pos(i + 1)?);
                let (from, to) = (from.0 - x_left, (to.1 == from.1).then_some(to.0 - x_left)?);
                (1..=to.min(256)).filter(|k| to % k == 0 && to / k * (k - 1) <= from).map(|k| to / k).min_by_key(|w| (w - tab_guess).abs())
            })
            .unwrap_or(tab_guess);
        // xs[i]: the x of character ls + i, from x0, until the right edge of the view.
        let row_xs = |ls: usize, le: usize, x0: i32, xs: &mut Vec<i32>, dx: &mut Vec<i32>| {
            xs.clear();
            xs.push(x0);
            let (mut i, mut x) = (ls, x0);
            while i < le && x < view.right {
                if t[i] == 9 {
                    x = x0 + ((x - x0) / tab + 1) * tab;
                    xs.push(x);
                    i += 1;
                    continue;
                }
                // Each character is at least one pixel wide.
                let most = (view.right - x) as usize + 1;
                let k = t[i..le.min(i + most)].iter().position(|&c| c == 9).map_or(le.min(i + most), |n| i + n);
                measure(i, k, 0, None, dx);
                xs.extend(dx.iter().map(|d| x + d));
                x += dx.last().copied().unwrap_or(0);
                i = k;
            }
        };
        // Where the rows start. Scrolled sideways, EM_POSFROMCHAR has only 16 bits of that x: a
        // character in view of the longest row tells it.
        let mut xs: Vec<i32> = Vec::new();
        let mut x0 = None;
        for j in 0..rows {
            let (ls, end, le) = (vs[j], row_end(j).max(vs[j] + 1), text_end(j));
            let from = hits.partition_point(|h| h.1 as usize <= ls);
            let mine = hits[from..].iter().take_while(|h| (h.0 as usize) < end);
            if mine.clone().next().is_none() {
                continue;
            }
            let y = top + (k_lo + j) as i32 * lh;
            let x0 = *x0.get_or_insert_with(|| {
                let long = (0..rows).max_by_key(|&j| text_end(j) - vs[j]).unwrap_or(j);
                let (ls, le) = (vs[long], text_end(long));
                if le - ls <= 256 || t[ls..le.min(ls + MAX_ROW)].iter().any(|&c| shaped(c)) {
                    return x_left;
                }
                let at = char_at(e, view.left, top + (k_lo + long) as i32 * lh + lh / 2, ls).min(le - 1);
                let Some((x, _)) = pos(at).filter(|_| at > ls && at - ls < MAX_ROW) else { return x_left };
                let mut w = 0;
                let mut i = ls;
                while i < at {
                    if t[i] == 9 {
                        w = (w / tab + 1) * tab;
                        i += 1;
                        continue;
                    }
                    let k = t[i..at].iter().position(|&c| c == 9).map_or(at, |n| i + n);
                    let mut sz = SIZE::default();
                    GetTextExtentPoint32W(dc, t[i..].as_ptr(), (k - i) as i32, &mut sz);
                    w += sz.cx;
                    i = k;
                }
                x - w
            });
            // The part of the row that can be on the screen.
            let seen = le.min(ls + ((view.right - x0).max(0) as usize + 1).min(MAX_ROW));
            let by_control = t[ls..seen].iter().any(|&c| shaped(c));
            if !by_control {
                if x0 < view.left - MAX_ROW as i32 {
                    continue;
                }
                row_xs(ls, seen, x0, &mut xs, &mut dx);
            }
            for &(s, h_end) in mine {
                let (s, h_end) = (s as usize, h_end as usize);
                if (s, h_end) == sel {
                    continue;
                }
                let (a, b) = (s.clamp(ls, le), h_end.min(le));
                let (mut l, mut r) = if by_control {
                    let Some((l, _)) = pos(a) else { continue };
                    let r = match pos(b) {
                        Some((r, y_b)) if y_b == y || b == a => r,
                        // The end of the row or of the text: behind the last character.
                        _ => {
                            let last = b.max(a + 1) - 1;
                            let mut sz = SIZE::default();
                            GetTextExtentPoint32W(dc, t[last..].as_ptr(), 1, &mut sz);
                            pos(last).map_or(l, |p| p.0) + sz.cx
                        }
                    };
                    (l.min(r), l.max(r))
                } else {
                    let x = |i: usize| xs.get(i - ls).copied().unwrap_or(view.right + 1); // it goes on past the edge
                    (x(a), x(b.max(a)))
                };
                // The line break is a part of the match: half a character behind the text.
                if h_end > le && row_end(j) > le {
                    r += (tm.tmAveCharWidth / 2).max(3);
                }
                (l, r) = (l.max(view.left - 1), r.min(view.right + 1));
                if r > view.left && l < view.right && r > l {
                    out.push(RECT { left: l, top: y, right: r, bottom: y + lh });
                }
            }
        }
    });
}

impl App {
    /// What a search must look at now.
    pub(super) fn marks_ask(&self) -> Asked {
        let d = self.doc();
        let range = self.in_selection.then(|| self.kept_range().unwrap_or_else(|| dialogs::edit_sel(self.pane_edit())));
        Asked { tab: d.session_id, rev: d.rev, range }
    }

    /// Editor `e`, the one of the tab or the second pane of its file, has matches to mark.
    pub(super) fn marks_on(&self, e: HWND) -> bool {
        !self.marks.hits.is_empty()
            && self.layers()
            && !e.is_null()
            && (e == self.edit() || e == self.split_clone_edit)
            && self.composing != e
            && !self.overlay_active()
            && (self.marks.tab, self.marks.rev) == (self.doc().session_id, self.doc().rev)
    }

    fn repaint_marks(&self) {
        for e in [self.edit(), self.split_clone_edit] {
            if !e.is_null() {
                unsafe { InvalidateRect(e, std::ptr::null(), 0) };
            }
        }
    }

    /// The text, the tab or the selection can be another one: look for the matches again
    /// after a pause. Cheap when nothing changed.
    pub(super) fn sync_marks(&mut self) {
        // In the middle of a change the text and its copy (shadow) are not the same.
        if self.find_dlg.is_null() || self.docs.is_empty() || SUPPRESS.with(|f| f.get()) {
            return;
        }
        let ask = self.marks_ask();
        if self.marks.asked == Some(ask) {
            return;
        }
        self.marks.asked = Some(ask);
        if (self.marks.tab, self.marks.rev) != (ask.tab, ask.rev) && !self.marks.hits.is_empty() {
            // Another tab, or a text that was loaded and not edited.
            self.marks.hits.clear();
            self.repaint_marks();
        }
        search_again(self.find_dlg);
    }

    /// The matches that a search found.
    pub(super) fn set_marks(&mut self, ask: Asked, hits: Vec<(u32, u32)>) {
        let same = (self.marks.tab, self.marks.rev) == (ask.tab, ask.rev) && self.marks.hits == hits;
        (self.marks.tab, self.marks.rev, self.marks.hits) = (ask.tab, ask.rev, hits);
        if !same {
            self.repaint_marks();
            self.update_brackets(); // the marks of the selected word go, or come back
        }
    }

    /// The dialog is closed.
    pub(super) fn drop_marks(&mut self) {
        self.marks.asked = None;
        if !self.marks.keep && !self.marks.hits.is_empty() {
            self.marks.hits = Vec::new();
            self.repaint_marks();
            self.update_brackets();
        }
    }

    /// The marks of editor `e` over the rows in `clip`, over the control's paint in `dc`.
    pub(super) fn paint_marks(&mut self, e: HWND, dc: HDC, clip: &RECT) {
        if !self.marks_on(e) {
            return;
        }
        let (font, plain_font) = (self.syntax_font(e), self.font);
        let line = self.s(1).max(1);
        let m = &mut self.marks;
        unsafe {
            let mut view: RECT = std::mem::zeroed();
            SendMessageW(e, EM_GETRECT, 0, &mut view as *mut RECT as isize);
            let saved = SaveDC(dc);
            IntersectClipRect(dc, view.left, view.top, view.right, view.bottom);
            SelectObject(dc, font);
            let tab = tab_stop(dc, plain_font, self.settings.tab_width);
            mark_rects(e, dc, clip, tab, &m.hits, dialogs::edit_sel(e), &mut m.rects);
            // High contrast: only the colors of the system. A frame leaves the text as it is.
            let plain = theme::high_contrast();
            let (fill, alpha, frame) = if plain { (0, 0, GetSysColor(COLOR_HIGHLIGHT)) } else { theme::find_mark(theme::is_dark()) };
            let part = |shift: u32| (fill >> shift & 255) * alpha as u32 / 255;
            let pixel = (alpha as u32) << 24 | part(0) << 16 | part(8) << 8 | part(16);
            if !m.rects.is_empty() && m.surf.ensure(dc, pixel, frame) {
                for r in &m.rects {
                    if !plain {
                        m.surf.blend(dc, r);
                    }
                    FrameRect(dc, r, m.surf.border());
                    if plain {
                        FrameRect(dc, &RECT { left: r.left + line, top: r.top + line, right: r.right - line, bottom: r.bottom - line }, m.surf.border());
                    }
                }
            }
            RestoreDC(dc, saved);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A hidden editor of the system, without the app.
    struct Pad {
        e: HWND,
        font: HFONT,
        wrap: bool,
    }

    impl Pad {
        unsafe fn new(text: &[u16], face: &str, size: i32, wrap: bool, tab: usize) -> Pad {
            let style = WS_POPUP | ES_MULTILINE as u32 | if wrap { 0 } else { ES_AUTOHSCROLL as u32 };
            let e = CreateWindowExW(0, wide("Edit").as_ptr(), std::ptr::null(), style, 0, 0, 420, 260, std::ptr::null_mut(), std::ptr::null_mut(), dialogs::hinstance(), std::ptr::null());
            assert!(!e.is_null());
            let font = theme::font(face, size, 96);
            SendMessageW(e, EM_SETLIMITTEXT, 0, 0);
            SendMessageW(e, WM_SETFONT, font as usize, 0);
            set_tab_stops(e, tab);
            set_edit_text(e, text);
            Pad { e, font, wrap }
        }

        /// The marks of the whole editor.
        unsafe fn rects(&self, tab: usize, hits: &[(u32, u32)], sel: (usize, usize)) -> Vec<(i32, i32, i32, i32)> {
            let dc = GetDC(self.e);
            let old = SelectObject(dc, self.font);
            let (mut rc, mut out): (RECT, _) = (std::mem::zeroed(), Vec::new());
            GetClientRect(self.e, &mut rc);
            mark_rects(self.e, dc, &rc, tab_stop(dc, self.font, tab), hits, sel, &mut out);
            SelectObject(dc, old);
            ReleaseDC(self.e, dc);
            out.iter().map(|r| (r.left, r.top, r.right, r.bottom)).collect()
        }

        /// What the control says about each hit: one EM_POSFROMCHAR for each character. A part
        /// at the end of a wrapped row has no right end here (None).
        unsafe fn want(&self, t: &[u16], hits: &[(u32, u32)]) -> Vec<(i32, i32, Option<i32>)> {
            let (mut view, mut out): (RECT, _) = (std::mem::zeroed(), Vec::new());
            SendMessageW(self.e, EM_GETRECT, 0, &mut view as *mut RECT as isize);
            let dc = GetDC(self.e);
            let old = SelectObject(dc, self.font);
            let mut tm: TEXTMETRICW = std::mem::zeroed();
            GetTextMetricsW(dc, &mut tm);
            SelectObject(dc, old);
            ReleaseDC(self.e, dc);
            let break_width = (tm.tmAveCharWidth / 2).max(3);
            let pos = |i: usize| {
                let r = SendMessageW(self.e, EM_POSFROMCHAR, i, 0);
                (r as i32 != -1).then_some((r as i16 as i32, (r >> 16) as i16 as i32))
            };
            for &(s, e) in hits {
                let mut part: Option<(i32, i32, Option<i32>)> = None;
                for (i, &c) in t.iter().enumerate().take(e as usize).skip(s as usize) {
                    let at = pos(i).unwrap();
                    if c == 10 {
                        continue; // the CR before it is the line break
                    }
                    let end = if c == 13 { Some(at.0 + break_width) } else { pos(i + 1).filter(|p| p.1 == at.1).map(|p| p.0) };
                    match &mut part {
                        Some(p) if p.1 == at.1 => p.2 = end,
                        p => {
                            out.extend(p.take());
                            *p = Some((at.0, at.1, end));
                        }
                    }
                }
                out.extend(part);
            }
            out.retain(|p| p.1 >= view.top && p.1 < view.bottom && p.0 < view.right && p.2.is_none_or(|r| r > view.left && r > p.0));
            out.iter().map(|p| (p.0.max(view.left - 1), p.1, p.2.map(|r| r.min(view.right + 1)))).collect()
        }
    }

    impl Drop for Pad {
        fn drop(&mut self) {
            unsafe {
                DestroyWindow(self.e);
                DeleteObject(self.font);
            }
        }
    }

    fn found(t: &[u16], pat: &str) -> Vec<(u32, u32)> {
        let o = text::SearchOpts { match_case: true, wrap: false, mode: text::SearchMode::Regex, dot_matches_newline: false, whole_word: false };
        text::find_all(t, pat, (0, 0), true, o, None, &|| true).unwrap().unwrap().hits
    }

    /// Judge: the control itself. Two fonts, wrapped and not, tabs, scrolled down and sideways.
    #[test]
    fn each_mark_lies_where_the_control_shows_its_text() {
        let atoms = ["ab", "word ", "\t", "ab ", "\r\n", "Wiii", " ", "long text here ab ", "\u{6587}\u{5B57}", "\u{E9}ab"];
        let seen = std::cell::Cell::new(0);
        for (face, size) in [("Consolas", 11), ("Segoe UI", 12), ("Consolas", 23)] {
            crate::invariants::check(0x2020_0000 + size as u64, 30, &atoms, 160, 4, |c| unsafe {
                let tab = [4, 8, 3][c.n(1) % 3];
                let t: Vec<u16> = (c.text() + "\r\n").encode_utf16().collect(); // the end of the text has no place in the control
                for wrap in [false, true] {
                    let pad = Pad::new(&t, face, size, wrap, tab);
                    let lines = SendMessageW(pad.e, EM_GETLINECOUNT, 0, 0) as usize;
                    let side = if pad.wrap { 0 } else { [0, 0, 7, 40][c.n(2) % 4] };
                    SendMessageW(pad.e, EM_LINESCROLL, side, (c.n(0) % lines) as isize);
                    let hits = found(&t, ["ab", "ab\\s+", "[a-z]+ ?\\t?"][c.n(3) % 3]);
                    let (got, want) = (pad.rects(tab, &hits, (0, 0)), pad.want(&t, &hits));
                    seen.set(seen.get() + want.len());
                    crate::invariants::same("marks", &got.iter().map(|r| (r.0, r.1)).collect::<Vec<_>>(), &want.iter().map(|r| (r.0, r.1)).collect())?;
                    for (g, w) in got.iter().zip(&want) {
                        if let Some(right) = w.2 {
                            crate::invariants::same("right end", &(g.0, g.1, g.2), &(w.0, w.1, right))?;
                        }
                    }
                }
                Ok(())
            });
        }
        assert!(seen.get() > 1000, "{} marks compared", seen.get());
    }

    /// The control draws these from right to left, or as one sign: ask it for each place.
    #[test]
    fn marks_in_shaped_text_and_in_a_far_row() {
        unsafe {
            for text in ["ab \u{5D0}\u{5D1}\u{5D2} ab", "\u{1F600} ab \u{1F600}ab"] {
                let t: Vec<u16> = text.encode_utf16().collect();
                let pad = Pad::new(&t, "Segoe UI", 12, false, 8);
                let hits = found(&t, "ab");
                let (got, want) = (pad.rects(8, &hits, (0, 0)), pad.want(&t, &hits));
                assert_eq!(got.iter().map(|r| (r.0, r.1)).collect::<Vec<_>>(), want.iter().map(|r| (r.0, r.1)).collect::<Vec<_>>(), "{text}");
            }
            // 60,000 characters in one row, scrolled to its end: past the 16 bits of the control.
            let t: Vec<u16> = "0123456ab ".repeat(6000).encode_utf16().collect();
            let pad = Pad::new(&t, "Consolas", 12, false, 8);
            for at in [t.len(), t.len() / 2, 300] {
                SendMessageW(pad.e, EM_SETSEL, at, at as isize);
                SendMessageW(pad.e, EM_SCROLLCARET, 0, 0);
                let hits = found(&t, "ab");
                let got = pad.rects(8, &hits, (0, 0));
                let mut view: RECT = std::mem::zeroed();
                SendMessageW(pad.e, EM_GETRECT, 0, &mut view as *mut RECT as isize);
                assert!(got.len() > 3, "{} marks at {at}", got.len());
                // This control breaks a row after 1024 characters, also in the middle of a match.
                let whole = got.iter().map(|r| r.2 - r.0).max().unwrap();
                for r in got.iter().filter(|r| r.0 >= view.left && r.2 <= view.right && r.2 - r.0 == whole) {
                    // The character in the middle of each half of a mark.
                    let (y, w) = ((r.1 + r.3) / 2, r.2 - r.0);
                    let units: Vec<u16> = [w / 4, 3 * w / 4].map(|dx| t[char_at(pad.e, r.0 + dx, y, 0)]).to_vec();
                    assert_eq!(String::from_utf16_lossy(&units), "ab", "at {at}: {r:?}");
                }
            }
        }
    }

    /// The selected match keeps the color of the selection: no mark on it.
    #[test]
    fn the_selected_match_has_no_mark() {
        unsafe {
            let t: Vec<u16> = "ab ab ab".encode_utf16().collect();
            let pad = Pad::new(&t, "Consolas", 12, false, 8);
            let hits = found(&t, "ab");
            assert_eq!((pad.rects(8, &hits, (0, 0)).len(), pad.rects(8, &hits, (3, 5)).len(), pad.rects(8, &hits, (3, 4)).len()), (3, 2, 3));
        }
    }
}
