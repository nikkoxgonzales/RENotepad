//! Status bar in the Windows 11 layout, painted by hand so it follows the theme:
//! Ln, Col | characters | message ... indent | zoom | line endings | encoding.

use crate::{muldiv, theme, wide};
use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const POS: usize = 0;
pub const CHARS: usize = 1;
pub const MESSAGE: usize = 2;
pub const ZOOM: usize = 3;
pub const EOL: usize = 4;
pub const ENCODING: usize = 5;
pub const MODE: usize = 6;
/// "Spaces: 4" or "Tab: 8" of a text tab, left of zoom. Empty (and 0 px wide)
/// in a tab that is not a text editor.
pub const INDENT: usize = 7;
const PARTS: usize = 8;
/// Posted to the parent as WM_COMMAND when a clickable message is clicked.
pub const MESSAGE_CLICKED: u16 = 0x7F01;
/// Posted to the parent as WM_COMMAND when the EOL status segment is clicked.
pub const EOL_CLICKED: u16 = 0x7F02;
/// Posted to the parent as WM_COMMAND when the Encoding status segment is clicked.
pub const ENCODING_CLICKED: u16 = 0x7F03;
/// Posted to the parent as WM_COMMAND when a clickable position segment is clicked (PDF: Go to page).
pub const POS_CLICKED: u16 = 0x7F04;
/// Posted to the parent as WM_COMMAND when a clickable zoom segment is clicked (image and PDF tabs).
pub const ZOOM_CLICKED: u16 = 0x7F05;
/// Posted to the parent as WM_COMMAND when the indent segment is clicked (text tabs).
pub const INDENT_CLICKED: u16 = 0x7F06;
/// UI-test hook (tests/ui/status_and_menus.ps1): wparam = part; the answer is the
/// client x of the part's middle when the part takes a click now, else -1.
const WM_STATUS_PART: u32 = WM_APP + 60;

/// The segments of a tab that is not a text editor, with the parts that react to a click.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Segments {
    pub pos: String,
    pub chars: String,
    /// None keeps the message part as it is (an app message, a link).
    pub message: Option<String>,
    pub zoom: String,
    pub eol: String,
    pub encoding: String,
    pub pos_click: bool,
    pub zoom_click: bool,
}

/// Words in UTF-16 text: runs of characters between whitespace.
pub fn count_words(text: &[u16]) -> usize {
    let mut n = 0;
    let mut in_word = false;
    for &u in text {
        let space = char::from_u32(u as u32).is_some_and(char::is_whitespace);
        if !space && !in_word {
            n += 1;
        }
        in_word = !space;
    }
    n
}

/// A byte count for the status bar: "512 B", "9.5 KB", "142 KB", "1.2 MB", "2.05 GB".
pub fn format_bytes(n: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = n as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= 10.0 * KB {
        format!("{} KB", (b / KB).round() as u64)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{n} B")
    }
}

const CLASS: &str = "RENotepadStatus";
// Geometry at 96 DPI, measured from Windows 11 Notepad.
const HEIGHT: i32 = 32;
const INSET: i32 = 11;
const PAD: i32 = 12;
/// Minimum widths of the left parts (Ln/Col, characters); they grow to fit.
const LEFT_MIN: [i32; 2] = [85, 208];
/// The right parts from the right edge, with their minimum widths. A long text makes
/// its part wider. The indent part has no width without a text.
const RIGHT: [(usize, i32); 4] = [(ENCODING, 136), (EOL, 168), (ZOOM, 68), (INDENT, 96)];

pub struct Status {
    pub hwnd: HWND,
    font: HFONT,
    dpi: u32,
    texts: [Vec<u16>; PARTS],
    /// The widths of the RIGHT parts in px, measured when a text or the font changes.
    right_w: [i32; 4],
    /// Cached message hit-test bounds, measured once per text/font/DPI/width.
    msg_hit: Option<MessageHit>,
    /// The message part is clickable (hand cursor, WM_COMMAND MESSAGE_CLICKED).
    pub link: bool,
    /// Bit `1 << part` set: that part takes a click (POS, ZOOM, EOL, ENCODING, INDENT).
    click: u8,
}

/// The parts that take a click on a text tab: indent, line endings and encoding.
const TEXT_CLICK: u8 = (1 << EOL) | (1 << ENCODING) | (1 << INDENT);

/// Pixel bounds of the clickable message text, with the inputs it was
/// measured from. A hit test that matches every input needs no DC.
#[derive(Clone, PartialEq, Eq)]
struct MessageHit {
    width: i32,
    dpi: u32,
    font: usize,
    mode: Vec<u16>,
    pos: Vec<u16>,
    chars: Vec<u16>,
    message: Vec<u16>,
    start: i32,
    end: i32,
}

impl MessageHit {
    fn new(width: i32, dpi: u32, font: usize, texts: &[Vec<u16>; PARTS], start: i32, end: i32) -> MessageHit {
        MessageHit { width, dpi, font, mode: texts[MODE].clone(), pos: texts[POS].clone(), chars: texts[CHARS].clone(), message: texts[MESSAGE].clone(), start, end }
    }

    fn matches(&self, width: i32, dpi: u32, font: usize, texts: &[Vec<u16>; PARTS]) -> bool {
        self.width == width && self.dpi == dpi && self.font == font && self.mode == texts[MODE] && self.pos == texts[POS] && self.chars == texts[CHARS] && self.message == texts[MESSAGE]
    }
}

/// True when new encodes to exactly the cached units, with no allocation:
/// the unchanged parts of a caret move pay only a comparison.
fn text_unchanged(cached: &[u16], new: &str) -> bool {
    cached.iter().copied().eq(new.encode_utf16())
}

impl Status {
    pub fn empty() -> Status {
        Status { hwnd: std::ptr::null_mut(), font: std::ptr::null_mut(), dpi: 96, texts: Default::default(), right_w: [0; 4], msg_hit: None, link: false, click: TEXT_CLICK }
    }

    pub fn create(parent: HWND, dpi: u32) -> Status {
        unsafe {
            let class = wide(CLASS);
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                // The fields sit at offsets from the right edge, so a resize repaints all of it.
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(proc_),
                hInstance: crate::dialogs::hinstance(),
                hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
                lpszClassName: class.as_ptr(),
                ..std::mem::zeroed()
            };
            RegisterClassExW(&wc);
            let hwnd = CreateWindowExW(0, class.as_ptr(), std::ptr::null(), WS_CHILD, 0, 0, 0, 0, parent, std::ptr::null_mut(), wc.hInstance, std::ptr::null());
            let mut s = Status { hwnd, font: std::ptr::null_mut(), dpi, texts: Default::default(), right_w: [0; 4], msg_hit: None, link: false, click: TEXT_CLICK };
            s.set_dpi(dpi);
            s
        }
    }

    fn s(&self, v: i32) -> i32 {
        muldiv(v, self.dpi as i32, 96)
    }

    pub fn height(&self) -> i32 {
        self.s(HEIGHT)
    }

    pub fn set_dpi(&mut self, dpi: u32) {
        self.dpi = dpi;
        unsafe {
            if !self.font.is_null() {
                DeleteObject(self.font);
            }
        }
        self.font = theme::font(theme::ui_face(), 12, dpi);
        self.invalidate_caches();
        self.measure_right();
        // Text is unchanged but its metrics are not: repaint with the new font.
        if !self.hwnd.is_null() {
            unsafe { InvalidateRect(self.hwnd, std::ptr::null(), 0) };
        }
    }

    /// Also drops the message hit: the message slot ends where these parts begin.
    fn measure_right(&mut self) {
        self.msg_hit = None;
        for (w, (part, min)) in self.right_w.iter_mut().zip(RIGHT) {
            let t = &self.texts[part];
            *w = if part == INDENT && t.is_empty() {
                0
            } else if t.is_empty() || self.font.is_null() {
                muldiv(min, self.dpi as i32, 96)
            } else {
                muldiv(min, self.dpi as i32, 96).max(crate::content_dialog::measure(self.font, t, None).0 + muldiv(PAD + 6, self.dpi as i32, 96))
            };
        }
    }

    /// Drop measurements derived from the current font and DPI. A theme flip
    /// needs no hook: paint reads the palette live. A language change that
    /// changes the UI face calls set_dpi.
    fn invalidate_caches(&mut self) {
        self.msg_hit = None;
    }

    /// Store text for part, returning true when it changed. An unchanged
    /// part allocates nothing and invalidates nothing; a forced repaint (a
    /// resize or an explicit InvalidateRect) still paints the cached text,
    /// because paint reads texts directly.
    pub fn set(&mut self, part: usize, text: &str) -> bool {
        if text_unchanged(&self.texts[part], text) {
            return false;
        }
        self.texts[part] = text.encode_utf16().collect();
        if part == MESSAGE {
            self.invalidate_caches();
        } else if RIGHT.iter().any(|r| r.0 == part) {
            self.measure_right();
        }
        if !self.hwnd.is_null() {
            unsafe { InvalidateRect(self.hwnd, std::ptr::null(), 0) };
        }
        true
    }

    /// A text tab: only line endings and encoding take a click. No allocation.
    pub fn set_text_clicks(&mut self) {
        self.click = TEXT_CLICK;
    }

    /// Shows the segments of a viewer tab and sets which parts take a click.
    /// Unchanged parts cost a comparison only.
    pub fn set_segments(&mut self, seg: &Segments) {
        self.set(MODE, "");
        self.set(POS, &seg.pos);
        self.set(CHARS, &seg.chars);
        if let Some(m) = &seg.message {
            self.set(MESSAGE, m);
        }
        self.set(ZOOM, &seg.zoom);
        self.set(EOL, &seg.eol);
        self.set(ENCODING, &seg.encoding);
        self.set(INDENT, "");
        self.click = (u8::from(seg.pos_click) << POS) | (u8::from(seg.zoom_click) << ZOOM);
    }

    /// True when `part` takes a click now: it is marked and has text.
    pub fn clickable(&self, part: usize) -> bool {
        self.click & (1 << part) != 0 && !self.texts[part].is_empty()
    }

    /// The text of a part (tests and UI automation).
    #[cfg(test)]
    pub fn text(&self, part: usize) -> String {
        String::from_utf16_lossy(&self.texts[part])
    }

    /// Is client x inside the position part? Measures only when it takes a click (PDF tabs).
    fn over_pos(&self, x: i32) -> bool {
        if !self.clickable(POS) || self.font.is_null() {
            return false;
        }
        unsafe {
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(self.hwnd, &mut rc);
            let hdc = GetDC(self.hwnd);
            if hdc.is_null() {
                return false;
            }
            let old = SelectObject(hdc, self.font);
            let (l, r) = self.parts(hdc, rc.right)[POS];
            SelectObject(hdc, old);
            ReleaseDC(self.hwnd, hdc);
            x >= l && x < r
        }
    }

    /// Screen-space anchor (left, top) for a right-aligned status part (EOL / ENCODING).
    pub fn part_screen_origin(&self, part: usize) -> Option<(i32, i32)> {
        unsafe {
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(self.hwnd, &mut rc);
            let (l, _) = right_part_bounds(rc.right, &self.right_w, part)?;
            let mut pt = windows_sys::Win32::Foundation::POINT { x: l, y: 0 };
            ClientToScreen(self.hwnd, &mut pt);
            Some((pt.x, pt.y))
        }
    }

    /// Is client x inside the message text (not just its slot)? Repeated
    /// mouse moves reuse msg_hit and make no GDI calls; the DC work runs only
    /// when the message, a left part, the font, the DPI or the width changed
    /// since the last measurement.
    fn over_message(&mut self, x: i32) -> bool {
        if self.texts[MESSAGE].is_empty() || self.font.is_null() {
            return false;
        }
        unsafe {
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(self.hwnd, &mut rc);
            if let Some(hit) = &self.msg_hit {
                if hit.matches(rc.right, self.dpi, self.font as usize, &self.texts) {
                    return x >= hit.start && x < hit.end;
                }
            }
            let hdc = GetDC(self.hwnd);
            if hdc.is_null() {
                return false;
            }
            let old = SelectObject(hdc, self.font);
            let (l, r) = self.parts(hdc, rc.right)[MESSAGE];
            let mut tr = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            let t = &self.texts[MESSAGE];
            DrawTextW(hdc, t.as_ptr(), t.len() as i32, &mut tr, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
            SelectObject(hdc, old);
            ReleaseDC(self.hwnd, hdc);
            let start = l + self.s(PAD);
            let end = (start + tr.right).min(r);
            self.msg_hit = Some(MessageHit::new(rc.right, self.dpi, self.font as usize, &self.texts, start, end));
            x >= start && x < end
        }
    }

    /// Combined status text for accessibility and UI automation (WM_GETTEXT).
    fn combined_wide(&self) -> Vec<u16> {
        let order = [MODE, POS, CHARS, MESSAGE, INDENT, ZOOM, EOL, ENCODING];
        let mut out: Vec<u16> = Vec::new();
        for &idx in &order {
            if !self.texts[idx].is_empty() {
                if !out.is_empty() {
                    out.extend_from_slice(&[b' ' as u16, b'|' as u16, b' ' as u16]);
                }
                out.extend_from_slice(&self.texts[idx]);
            }
        }
        out
    }

    /// Left/right x of every part for a bar `width` wide.
    fn parts(&self, hdc: HDC, width: i32) -> [(i32, i32); PARTS] {
        let mut out = [(0, 0); PARTS];
        let mut x = self.s(INSET);
        if !self.texts[MODE].is_empty() {
            let t = &self.texts[MODE];
            let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            unsafe { DrawTextW(hdc, t.as_ptr(), t.len() as i32, &mut r, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX) };
            let w = self.s(64).max(r.right + 2 * self.s(PAD));
            out[MODE] = (x, x + w);
            x += w;
        } else {
            out[MODE] = (x, x);
        }
        for (part, min) in [POS, CHARS].into_iter().zip(LEFT_MIN) {
            let t = &self.texts[part];
            let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            if !t.is_empty() {
                unsafe { DrawTextW(hdc, t.as_ptr(), t.len() as i32, &mut r, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX) };
            }
            let w = self.s(min).max(r.right + 2 * self.s(PAD));
            out[part] = (x, x + w);
            x += w;
        }
        let mut right = width;
        for part in [ENCODING, EOL, ZOOM, INDENT] {
            let (l, r) = right_part_bounds(width, &self.right_w, part).unwrap_or((right, right));
            out[part] = (l, r);
            right = l;
        }
        out[MESSAGE] = (x, right.max(x));
        out
    }

    fn paint(&self) {
        unsafe {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(self.hwnd, &mut ps);
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(self.hwnd, &mut rc);
            let p = theme::palette();
            if theme::has_backdrop() {
                if let Some(mut glass) = theme::GlassSurface::new(hdc, rc.right, rc.bottom) {
                    let bg_alpha = if theme::backdrop() == crate::settings::Backdrop::Acrylic { 185 } else { 210 };
                    glass.fill_alpha(&rc, p.surface, bg_alpha);
                    glass.fill_alpha(&RECT { bottom: rc.top + 1, ..rc }, p.line, 150);
                    let old = SelectObject(hdc, self.font);
                    let parts = self.parts(hdc, rc.right);
                    SelectObject(hdc, old);
                    let mid = (rc.top + 1 + rc.bottom) / 2;
                    for (i, (l, r)) in parts.iter().enumerate() {
                        let first_visible = if self.texts[MODE].is_empty() { POS } else { MODE };
                        if i != first_visible && r > l {
                            let sep = RECT { left: *l, top: mid - self.s(9), right: *l + 1, bottom: mid + self.s(9) };
                            glass.fill_alpha(&sep, p.separator, 90);
                        }
                        let t = &self.texts[i];
                        if t.is_empty() || r <= l {
                            continue;
                        }
                        let tr = RECT { left: l + self.s(PAD), top: rc.top + 1, right: r - self.s(4), bottom: rc.bottom };
                        let col = if i == MODE { p.text } else { p.text_secondary };
                        glass.draw_text(self.font, t, &tr, col, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
                    }
                    glass.blit_to(hdc, 0, 0);
                    EndPaint(self.hwnd, &ps);
                    return;
                }
            }
            theme::fill(hdc, &rc, p.surface);
            theme::fill(hdc, &RECT { bottom: rc.top + 1, ..rc }, p.line);
            let old = SelectObject(hdc, self.font);
            SetBkMode(hdc, TRANSPARENT as i32);
            SetTextColor(hdc, p.text_secondary);
            let mid = (rc.top + 1 + rc.bottom) / 2;
            for (i, (l, r)) in self.parts(hdc, rc.right).iter().enumerate() {
                let first_visible = if self.texts[MODE].is_empty() { POS } else { MODE };
                if i != first_visible && r > l {
                    let sep = RECT { left: *l, top: mid - self.s(9), right: *l + 1, bottom: mid + self.s(9) };
                    theme::fill(hdc, &sep, p.separator);
                }
                let t = &self.texts[i];
                if t.is_empty() || r <= l {
                    continue; // an empty Vec's pointer is dangling; DrawText may still touch it
                }
                SetTextColor(hdc, if i == MODE { p.text } else { p.text_secondary });
                let mut tr = RECT { left: l + self.s(PAD), top: rc.top + 1, right: r - self.s(4), bottom: rc.bottom };
                DrawTextW(hdc, t.as_ptr(), t.len() as i32, &mut tr, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
            }
            SelectObject(hdc, old);
            EndPaint(self.hwnd, &ps);
        }
    }
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> isize {
    match msg {
        WM_PAINT => {
            if let Some(app) = crate::app::try_app() {
                if app.status.hwnd == hwnd {
                    app.status.paint();
                    return 0;
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_ERASEBKGND => 1,
        WM_GETTEXTLENGTH => {
            if let Some(app) = crate::app::try_app().filter(|a| a.status.hwnd == hwnd) {
                return app.status.combined_wide().len() as isize;
            }
            0
        }
        WM_GETTEXT => {
            if let Some(app) = crate::app::try_app().filter(|a| a.status.hwnd == hwnd) {
                let max = wparam;
                let dst = lparam as *mut u16;
                if max == 0 || dst.is_null() {
                    return 0;
                }
                let src = app.status.combined_wide();
                let n = src.len().min(max - 1);
                std::ptr::copy_nonoverlapping(src.as_ptr(), dst, n);
                *dst.add(n) = 0;
                return n as isize;
            }
            0
        }
        WM_STATUS_PART => {
            let Some(app) = crate::app::try_app().filter(|a| a.status.hwnd == hwnd) else { return -1 };
            let part = wparam;
            if part > INDENT || part == MODE || !app.status.clickable(part) {
                return -1;
            }
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            if part == POS {
                let hdc = GetDC(hwnd);
                let old = SelectObject(hdc, app.status.font);
                let (l, r) = app.status.parts(hdc, rc.right)[POS];
                SelectObject(hdc, old);
                ReleaseDC(hwnd, hdc);
                return ((l + r) / 2) as isize;
            }
            right_part_bounds(rc.right, &app.status.right_w, part).map_or(-1, |(l, r)| ((l + r) / 2) as isize)
        }
        WM_SETCURSOR | WM_LBUTTONUP => {
            let Some(app) = crate::app::try_app().filter(|a| a.status.hwnd == hwnd) else {
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            };
            let x = if msg == WM_LBUTTONUP {
                (lparam & 0xFFFF) as i16 as i32
            } else {
                let mut pt = std::mem::zeroed();
                GetCursorPos(&mut pt);
                ScreenToClient(hwnd, &mut pt);
                pt.x
            };
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            let cmd = if app.status.link && app.status.over_message(x) {
                Some(MESSAGE_CLICKED)
            } else if app.status.over_pos(x) {
                Some(POS_CLICKED)
            } else {
                match hit_test_right_part(x, rc.right, &app.status.right_w) {
                    Some(INDENT) if app.status.clickable(INDENT) => Some(INDENT_CLICKED),
                    Some(ZOOM) if app.status.clickable(ZOOM) => Some(ZOOM_CLICKED),
                    Some(EOL) if app.status.clickable(EOL) => Some(EOL_CLICKED),
                    Some(ENCODING) if app.status.clickable(ENCODING) => Some(ENCODING_CLICKED),
                    _ => None,
                }
            };
            let Some(cmd) = cmd else {
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            };
            if msg == WM_SETCURSOR {
                SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_HAND));
                return 1;
            }
            PostMessageW(GetParent(hwnd), WM_COMMAND, cmd as usize, 0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Left/right client x bounds of a right-aligned status bar part (INDENT,
/// ZOOM, EOL, ENCODING) with the widths `right_w`. A part without width has no bounds.
fn right_part_bounds(width: i32, right_w: &[i32; 4], target: usize) -> Option<(i32, i32)> {
    let mut right = width;
    for ((part, _), &w) in RIGHT.iter().zip(right_w) {
        let l = right - w;
        if *part == target {
            return (w > 0).then_some((l, right));
        }
        right = l;
    }
    None
}

/// Hit-test a client x coordinate against the right-aligned status segments (INDENT, ZOOM, EOL, ENCODING).
fn hit_test_right_part(x: i32, width: i32, right_w: &[i32; 4]) -> Option<usize> {
    if x < 0 || x >= width {
        return None;
    }
    for part in [ENCODING, EOL, ZOOM, INDENT] {
        if let Some((l, r)) = right_part_bounds(width, right_w, part) {
            if x >= l && x < r {
                return Some(part);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn right_segment_hit_testing_96_and_144_dpi() {
        let widths = |dpi: u32, indent: bool| {
            let mut s = Status { dpi, ..Status::empty() };
            s.set(INDENT, if indent { "Tab: 8" } else { "" });
            s.measure_right();
            s.right_w
        };
        let hit_test_right_part = |x, width, dpi, indent| super::hit_test_right_part(x, width, &widths(dpi, indent));
        let right_part_bounds = |width, dpi, part, indent| super::right_part_bounds(width, &widths(dpi, indent), part);
        assert_eq!(hit_test_right_part(999, 1000, 96, false), Some(ENCODING));
        assert_eq!(hit_test_right_part(864, 1000, 96, false), Some(ENCODING));
        assert_eq!(hit_test_right_part(863, 1000, 96, false), Some(EOL));
        assert_eq!(hit_test_right_part(696, 1000, 96, false), Some(EOL));
        assert_eq!(hit_test_right_part(695, 1000, 96, false), Some(ZOOM));
        assert_eq!(hit_test_right_part(628, 1000, 96, false), Some(ZOOM));
        assert_eq!(hit_test_right_part(627, 1000, 96, false), None);
        assert_eq!(hit_test_right_part(-1, 1000, 96, false), None);
        assert_eq!(hit_test_right_part(1000, 1000, 96, false), None);

        assert_eq!(hit_test_right_part(1199, 1200, 144, false), Some(ENCODING));
        assert_eq!(hit_test_right_part(995, 1200, 144, false), Some(EOL));
        assert_eq!(hit_test_right_part(743, 1200, 144, false), Some(ZOOM));
        assert_eq!(hit_test_right_part(640, 1200, 144, false), None);

        // The indent part sits left of zoom and moves nothing else.
        assert_eq!(hit_test_right_part(628, 1000, 96, true), Some(ZOOM));
        assert_eq!(hit_test_right_part(627, 1000, 96, true), Some(INDENT));
        assert_eq!(hit_test_right_part(532, 1000, 96, true), Some(INDENT));
        assert_eq!(hit_test_right_part(531, 1000, 96, true), None);
        assert_eq!(hit_test_right_part(640, 1200, 144, true), Some(INDENT));
        assert_eq!(right_part_bounds(1000, 96, INDENT, false), None);
        assert_eq!(right_part_bounds(1000, 96, EOL, true), right_part_bounds(1000, 96, EOL, false));
    }

    /// Each right part is as wide as its longest text, in each language.
    #[test]
    fn no_right_part_is_cut_in_any_language() {
        use crate::i18n;
        i18n::in_each_language(|lang| {
            let t = i18n::tr();
            for dpi in [96, 144] {
                let mut s = Status::empty();
                s.set_dpi(dpi);
                for (part, texts) in [
                    (INDENT, vec![t.status_indent_ec_mark.replace("{label}", &t.status_indent_spaces.replace("{n}", "8")), t.status_indent_tab.replace("{n}", "8")]),
                    (ZOOM, vec![t.status_fit_width.into(), t.status_fit_page.into(), "500%".into()]),
                    (EOL, vec![t.status_eol_cr.into(), t.status_unsaved.into()]),
                    (ENCODING, vec![t.enc_utf8_bom.into(), t.status_large_file.into()]),
                ] {
                    for text in texts {
                        s.set(part, &text);
                        let (l, r) = right_part_bounds(2000, &s.right_w, part).unwrap();
                        let need = crate::content_dialog::measure(s.font, &s.texts[part], None).0;
                        assert!(need <= r - s.s(4) - (l + s.s(PAD)), "{lang:?} at {dpi}: {text:?}");
                    }
                }
                unsafe { DeleteObject(s.font) };
            }
        });
    }

    /// The indent label shows on a text tab and takes a click; a viewer tab hides it.
    #[test]
    fn indent_part_shows_on_text_tabs_and_hides_in_viewers() {
        let mut s = Status::empty();
        s.set(INDENT, "Spaces: 4");
        assert!(s.clickable(INDENT) && s.right_w[3] > 0);
        let seg = Segments { pos: "Page 1 of 2".into(), zoom: "100%".into(), ..Default::default() };
        s.set_segments(&seg);
        assert_eq!(s.text(INDENT), "");
        assert!(!s.clickable(INDENT) && s.right_w[3] == 0);
        s.set_text_clicks();
        s.set(INDENT, "Tab: 8");
        assert!(s.clickable(INDENT));
        assert!(String::from_utf16_lossy(&s.combined_wide()).contains("Tab: 8"));
    }
    #[test]
    fn count_words_splits_on_any_whitespace() {
        let w = |s: &str| count_words(&s.encode_utf16().collect::<Vec<u16>>());
        assert_eq!(w(""), 0);
        assert_eq!(w("   \r\n"), 0);
        assert_eq!(w("# Title\r\n\r\nOne two\tthree."), 5);
        assert_eq!(w("\u{1F600} 你好"), 2);
    }

    #[test]
    fn format_bytes_picks_a_unit_and_precision() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(1023), "1023 B");
        assert_eq!(format_bytes(1024), "1.0 KB");
        assert_eq!(format_bytes(9 * 1024 + 512), "9.5 KB");
        assert_eq!(format_bytes(142 * 1024 + 300), "142 KB");
        assert_eq!(format_bytes(1024 * 1024 * 6 / 5), "1.2 MB");
        assert_eq!(format_bytes(2 * 1024 * 1024 * 1024 + 50 * 1024 * 1024), "2.05 GB");
    }

    #[test]
    fn segments_set_every_part_and_the_clickable_parts() {
        let mut s = Status::empty();
        assert!(!s.clickable(EOL) && !s.clickable(ENCODING), "empty parts never take a click");
        s.set(EOL, "Windows (CRLF)");
        s.set(ENCODING, "UTF-8");
        assert!(s.clickable(EOL) && s.clickable(ENCODING) && !s.clickable(ZOOM));
        let seg = Segments { pos: "Page 2 of 9".into(), chars: "Hand".into(), message: Some("612 x 792 pt".into()), zoom: "Fit width".into(), eol: "1.2 MB".into(), encoding: "PDF".into(), pos_click: true, zoom_click: true };
        s.set_segments(&seg);
        assert_eq!((s.text(POS), s.text(CHARS), s.text(MESSAGE), s.text(ZOOM), s.text(EOL), s.text(ENCODING)), ("Page 2 of 9".into(), "Hand".into(), "612 x 792 pt".into(), "Fit width".into(), "1.2 MB".into(), "PDF".into()));
        assert!(s.clickable(POS) && s.clickable(ZOOM));
        assert!(!s.clickable(EOL) && !s.clickable(ENCODING), "a viewer's size and format open no menu");
        // None keeps an app message (an update link) in place.
        s.set(MESSAGE, "Update available");
        s.set_segments(&Segments { message: None, ..seg });
        assert_eq!(s.text(MESSAGE), "Update available");
        s.set_text_clicks();
        assert!(!s.clickable(POS) && !s.clickable(ZOOM) && s.clickable(EOL));
    }

    #[test]
    fn set_skips_unchanged_and_updates_changed_parts() {
        let mut s = Status::empty();
        assert!(s.set(POS, "Ln 1, Col 1"));
        assert!(s.set(ENCODING, "UTF-8"));
        assert!(!s.set(POS, "Ln 1, Col 1"));
        assert!(!s.set(ENCODING, "UTF-8"));
        assert!(s.set(POS, "Ln 1, Col 2"));
        assert_eq!(s.texts[POS], "Ln 1, Col 2".encode_utf16().collect::<Vec<u16>>());
        assert_eq!(s.texts[ENCODING], "UTF-8".encode_utf16().collect::<Vec<u16>>());
        assert!(s.set(POS, ""));
        assert!(!s.set(POS, ""));
    }

    #[test]
    fn text_unchanged_compares_without_allocating_for_surrogates() {
        let cached: Vec<u16> = "Ln 1 \u{1F600}".encode_utf16().collect();
        assert!(text_unchanged(&cached, "Ln 1 \u{1F600}"));
        assert!(!text_unchanged(&cached, "Ln 1 X"));
        assert!(!text_unchanged(&[], "x"));
        assert!(text_unchanged(&[], ""));
    }

    #[test]
    fn cached_message_hit_survives_repeated_hit_tests() {
        let mut texts: [Vec<u16>; PARTS] = Default::default();
        texts[MESSAGE] = "New version".encode_utf16().collect();
        let hit = MessageHit::new(1000, 96, 7, &texts, 293, 380);
        assert!(hit.matches(1000, 96, 7, &texts));
        assert!(293 >= hit.start && 293 < hit.end);
        assert!(!(380 >= hit.start && 380 < hit.end));
    }

    #[test]
    fn message_hit_invalidates_on_text_font_dpi_and_width() {
        let mut texts: [Vec<u16>; PARTS] = Default::default();
        texts[MESSAGE] = "New version".encode_utf16().collect();
        texts[POS] = "Ln 1, Col 1".encode_utf16().collect();
        let hit = MessageHit::new(1000, 96, 7, &texts, 293, 380);
        let mut changed = texts.clone();
        changed[MESSAGE] = "Other".encode_utf16().collect();
        assert!(!hit.matches(1000, 96, 7, &changed));
        changed = texts.clone();
        changed[POS] = "Ln 9, Col 9".encode_utf16().collect();
        assert!(!hit.matches(1000, 96, 7, &changed));
        assert!(!hit.matches(1000, 96, 8, &texts));
        assert!(!hit.matches(1000, 144, 7, &texts));
        assert!(!hit.matches(900, 96, 7, &texts));
        assert!(hit.matches(1000, 96, 7, &texts));
    }

    #[test]
    fn set_message_drops_cached_hit_but_other_parts_keep_it() {
        let mut s = Status::empty();
        assert!(s.set(MESSAGE, "New version"));
        s.msg_hit = Some(MessageHit::new(1000, 96, 7, &s.texts, 10, 20));
        assert!(!s.set(POS, ""));
        assert!(s.msg_hit.is_some());
        assert!(s.set(MESSAGE, "Other"));
        assert!(s.msg_hit.is_none());
        s.msg_hit = Some(MessageHit::new(1000, 96, 7, &s.texts, 10, 20));
        s.invalidate_caches();
        assert!(s.msg_hit.is_none());
    }
}
