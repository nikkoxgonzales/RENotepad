//! Status bar in the Windows 11 layout, painted by hand so it follows the theme:
//! Ln, Col | characters | message ... zoom | line endings | encoding.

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
/// Posted to the parent as WM_COMMAND when a clickable message is clicked.
pub const MESSAGE_CLICKED: u16 = 0x7F01;
/// Posted to the parent as WM_COMMAND when the EOL status segment is clicked.
pub const EOL_CLICKED: u16 = 0x7F02;
/// Posted to the parent as WM_COMMAND when the Encoding status segment is clicked.
pub const ENCODING_CLICKED: u16 = 0x7F03;

const CLASS: &str = "RENotepadStatus";
// Geometry at 96 DPI, measured from Windows 11 Notepad.
const HEIGHT: i32 = 32;
const INSET: i32 = 11;
const PAD: i32 = 12;
/// Minimum widths of the left parts (Ln/Col, characters); they grow to fit.
const LEFT_MIN: [i32; 2] = [85, 208];
/// Fixed widths of the right parts: zoom, line endings, encoding.
const RIGHT: [i32; 3] = [68, 168, 136];

pub struct Status {
    pub hwnd: HWND,
    font: HFONT,
    dpi: u32,
    texts: [Vec<u16>; 7],
    /// The message part is clickable (hand cursor, WM_COMMAND MESSAGE_CLICKED).
    pub link: bool,
}

impl Status {
    pub fn empty() -> Status {
        Status { hwnd: std::ptr::null_mut(), font: std::ptr::null_mut(), dpi: 96, texts: Default::default(), link: false }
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
            let mut s = Status { hwnd, font: std::ptr::null_mut(), dpi, texts: Default::default(), link: false };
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
    }

    pub fn set(&mut self, part: usize, text: &str) {
        let w: Vec<u16> = text.encode_utf16().collect();
        if self.texts[part] != w {
            self.texts[part] = w;
            unsafe { InvalidateRect(self.hwnd, std::ptr::null(), 0) };
        }
    }

    /// Screen-space anchor (left, top) for a right-aligned status part (EOL / ENCODING).
    pub fn part_screen_origin(&self, part: usize) -> Option<(i32, i32)> {
        unsafe {
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(self.hwnd, &mut rc);
            let (l, _) = right_part_bounds(rc.right, self.dpi, part)?;
            let mut pt = windows_sys::Win32::Foundation::POINT { x: l, y: 0 };
            ClientToScreen(self.hwnd, &mut pt);
            Some((pt.x, pt.y))
        }
    }

    /// Is client x inside the message text (not just its slot)?
    fn over_message(&self, x: i32) -> bool {
        let t = &self.texts[MESSAGE];
        if t.is_empty() {
            return false;
        }
        unsafe {
            let hdc = GetDC(self.hwnd);
            let old = SelectObject(hdc, self.font);
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(self.hwnd, &mut rc);
            let (l, r) = self.parts(hdc, rc.right)[MESSAGE];
            let mut tr = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            DrawTextW(hdc, t.as_ptr(), t.len() as i32, &mut tr, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
            SelectObject(hdc, old);
            ReleaseDC(self.hwnd, hdc);
            let start = l + self.s(PAD);
            x >= start && x < (start + tr.right).min(r)
        }
    }

    /// Combined status text for accessibility and UI automation (WM_GETTEXT).
    fn combined_wide(&self) -> Vec<u16> {
        let order = [MODE, POS, CHARS, MESSAGE, ZOOM, EOL, ENCODING];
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
    fn parts(&self, hdc: HDC, width: i32) -> [(i32, i32); 7] {
        let mut out = [(0, 0); 7];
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
        for (part, w) in [ENCODING, EOL, ZOOM].into_iter().zip(RIGHT.iter().rev()) {
            out[part] = (right - self.s(*w), right);
            right -= self.s(*w);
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
            } else {
                match hit_test_right_part(x, rc.right, app.status.dpi) {
                    Some(EOL) if !app.status.texts[EOL].is_empty() => Some(EOL_CLICKED),
                    Some(ENCODING) if !app.status.texts[ENCODING].is_empty() => Some(ENCODING_CLICKED),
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

/// Left/right client x bounds of a right-aligned status bar part (ZOOM, EOL, ENCODING).
pub fn right_part_bounds(width: i32, dpi: u32, target: usize) -> Option<(i32, i32)> {
    let mut right = width;
    for (part, w) in [ENCODING, EOL, ZOOM].into_iter().zip(RIGHT.iter().rev()) {
        let sw = muldiv(*w, dpi as i32, 96);
        let l = right - sw;
        if part == target {
            return Some((l, right));
        }
        right = l;
    }
    None
}

/// Hit-test a client x coordinate against the right-aligned status segments (ZOOM, EOL, ENCODING).
pub fn hit_test_right_part(x: i32, width: i32, dpi: u32) -> Option<usize> {
    if x < 0 || x >= width {
        return None;
    }
    for part in [ENCODING, EOL, ZOOM] {
        if let Some((l, r)) = right_part_bounds(width, dpi, part) {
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
        assert_eq!(hit_test_right_part(999, 1000, 96), Some(ENCODING));
        assert_eq!(hit_test_right_part(864, 1000, 96), Some(ENCODING));
        assert_eq!(hit_test_right_part(863, 1000, 96), Some(EOL));
        assert_eq!(hit_test_right_part(696, 1000, 96), Some(EOL));
        assert_eq!(hit_test_right_part(695, 1000, 96), Some(ZOOM));
        assert_eq!(hit_test_right_part(628, 1000, 96), Some(ZOOM));
        assert_eq!(hit_test_right_part(627, 1000, 96), None);
        assert_eq!(hit_test_right_part(-1, 1000, 96), None);
        assert_eq!(hit_test_right_part(1000, 1000, 96), None);

        assert_eq!(hit_test_right_part(1199, 1200, 144), Some(ENCODING));
        assert_eq!(hit_test_right_part(995, 1200, 144), Some(EOL));
        assert_eq!(hit_test_right_part(743, 1200, 144), Some(ZOOM));
        assert_eq!(hit_test_right_part(640, 1200, 144), None);
    }
}
