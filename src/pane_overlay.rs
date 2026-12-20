//! The picture over one split pane, or over the whole editor, in two cases:
//! a drag points at it ("Open here": accent tint, dashed accent outline) or
//! its close action is under the pointer or selected in a menu ("Closes this
//! pane": red tint, red outline). A child window on top of the pane's editor
//! or viewer shows a still copy of the pane with the tint, the outline and a
//! label. It takes no mouse input (HTTRANSPARENT), so the editor under it
//! keeps its clicks and an OLE drag still finds the main window.

use crate::theme;
use crate::{muldiv, wide};
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "RENotepadPaneOverlay";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// A dragged file or tab opens here.
    Drop,
    /// A click closes this pane.
    Close,
}

/// The overlay child window and the picture it shows.
pub struct Overlay {
    hwnd: HWND,
    /// The picture (a 32-bit DIB), drawn in WM_PAINT. Also in GWLP_USERDATA.
    bmp: HBITMAP,
    /// What shows now: the rectangle in the parent's client area, the kind and the label.
    shown: Option<(RECT, Kind, String)>,
}

impl Overlay {
    pub const fn empty() -> Self {
        Overlay { hwnd: std::ptr::null_mut(), bmp: std::ptr::null_mut(), shown: None }
    }

    /// What the overlay shows now (the UI-test hooks read it).
    pub fn shown(&self) -> Option<(RECT, Kind)> {
        self.shown.as_ref().map(|(r, k, _)| (*r, *k))
    }

    fn ensure(&mut self, parent: HWND) -> bool {
        if !self.hwnd.is_null() {
            return true;
        }
        unsafe {
            let hinst = crate::dialogs::hinstance();
            let class = wide(CLASS);
            let mut wc: WNDCLASSEXW = std::mem::zeroed();
            wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
            wc.lpfnWndProc = Some(proc_);
            wc.hInstance = hinst;
            wc.lpszClassName = class.as_ptr();
            wc.hCursor = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
            RegisterClassExW(&wc); // fails harmlessly when the class exists
            self.hwnd = CreateWindowExW(0, class.as_ptr(), std::ptr::null(), WS_CHILD | WS_CLIPSIBLINGS, 0, 0, 0, 0, parent, std::ptr::null_mut(), hinst, std::ptr::null());
        }
        !self.hwnd.is_null()
    }

    /// Show `kind` with `label` over `r` (client coordinates of `parent`).
    /// Nothing happens when that already shows.
    pub fn show(&mut self, parent: HWND, r: RECT, kind: Kind, label: &str, dpi: u32) {
        if self.shown.as_ref().is_some_and(|(sr, sk, sl)| rect_eq(sr, &r) && *sk == kind && sl == label) {
            return;
        }
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if w <= 0 || h <= 0 || !self.ensure(parent) {
            self.hide();
            return;
        }
        unsafe {
            // The copy must show the pane, not the old overlay: hide it and let
            // the editor under it paint first.
            if self.shown.is_some() {
                ShowWindow(self.hwnd, SW_HIDE);
                self.shown = None;
            }
            RedrawWindow(parent, &r, std::ptr::null_mut(), RDW_INVALIDATE | RDW_UPDATENOW | RDW_ALLCHILDREN);
            let bmp = picture(parent, &r, kind, label, dpi);
            if bmp.is_null() {
                return;
            }
            self.free_bmp();
            self.bmp = bmp;
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, bmp as isize);
            SetWindowPos(self.hwnd, HWND_TOP, r.left, r.top, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            InvalidateRect(self.hwnd, std::ptr::null(), 0);
            UpdateWindow(self.hwnd);
        }
        self.shown = Some((r, kind, label.to_string()));
    }

    /// Hide the overlay; the pane under it paints again.
    pub fn hide(&mut self) {
        if self.shown.take().is_some() && !self.hwnd.is_null() {
            unsafe { ShowWindow(self.hwnd, SW_HIDE) };
        }
    }

    fn free_bmp(&mut self) {
        if !self.bmp.is_null() {
            unsafe {
                if !self.hwnd.is_null() {
                    SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
                }
                DeleteObject(self.bmp as HGDIOBJ);
            }
            self.bmp = std::ptr::null_mut();
        }
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        self.free_bmp();
    }
}

fn rect_eq(a: &RECT, b: &RECT) -> bool {
    a.left == b.left && a.top == b.top && a.right == b.right && a.bottom == b.bottom
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => HTTRANSPARENT as LRESULT,
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let bmp = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as HBITMAP;
            if !bmp.is_null() {
                let mem = CreateCompatibleDC(hdc);
                let old = SelectObject(mem, bmp as HGDIOBJ);
                let mut rc: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut rc);
                BitBlt(hdc, 0, 0, rc.right, rc.bottom, mem, 0, 0, SRCCOPY);
                SelectObject(mem, old);
                DeleteDC(mem);
            }
            EndPaint(hwnd, &ps);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// The tint and the outline of each kind: (color, tint strength).
fn colors(kind: Kind) -> (COLORREF, f32) {
    let p = theme::palette();
    match kind {
        Kind::Drop => (p.accent, 0.12),
        Kind::Close => (p.close_hover, 0.24),
    }
}

/// Mix `c` (COLORREF) into each pixel (0x00RRGGBB) by `t`.
fn tint(px: &mut [u32], c: COLORREF, t: f32) {
    let (cr, cg, cb) = (c & 0xFF, (c >> 8) & 0xFF, (c >> 16) & 0xFF);
    let k = ((t.clamp(0.0, 1.0) * 256.0) as u32).min(256);
    let mixc = |v: u32, cv: u32| (v * (256 - k) + cv * k + 128) >> 8;
    for p in px {
        let (r, g, b) = ((*p >> 16) & 0xFF, (*p >> 8) & 0xFF, *p & 0xFF);
        *p = 0xFF00_0000 | (mixc(r, cr).min(255) << 16) | (mixc(g, cg).min(255) << 8) | mixc(b, cb).min(255);
    }
}

/// The pixels of the outline: a ring `thick` wide, `inset` in from the edge,
/// dashed (`dash` on, `gap` off, along the ring) or solid (`gap` 0).
#[allow(clippy::too_many_arguments)]
pub fn outline_pixel(x: i32, y: i32, w: i32, h: i32, inset: i32, thick: i32, dash: i32, gap: i32) -> bool {
    let (l, t, r, b) = (inset, inset, w - inset, h - inset);
    if x < l || y < t || x >= r || y >= b {
        return false;
    }
    let on_ring = x < l + thick || x >= r - thick || y < t + thick || y >= b - thick;
    if !on_ring {
        return false;
    }
    if gap <= 0 {
        return true;
    }
    // Position along the ring: top and bottom edges by x, the sides by y.
    let along = if y < t + thick || y >= b - thick { x - l } else { y - t };
    along.rem_euclid(dash + gap) < dash
}

/// The still copy of the pane with the tint, the outline and the label.
unsafe fn picture(parent: HWND, r: &RECT, kind: Kind, label: &str, dpi: u32) -> HBITMAP {
    let s = |v: i32| muldiv(v, dpi as i32, 96);
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let screen = GetDC(parent);
    if screen.is_null() {
        return std::ptr::null_mut();
    }
    let mem = CreateCompatibleDC(screen);
    let mut bi: BITMAPINFO = std::mem::zeroed();
    bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bi.bmiHeader.biWidth = w;
    bi.bmiHeader.biHeight = -h;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    bi.bmiHeader.biCompression = BI_RGB;
    let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
    let bmp = CreateDIBSection(mem, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
    if bmp.is_null() || bits.is_null() {
        DeleteDC(mem);
        ReleaseDC(parent, screen);
        return std::ptr::null_mut();
    }
    let old = SelectObject(mem, bmp as HGDIOBJ);
    // The parent's DC reads what the window shows there, its children included.
    BitBlt(mem, 0, 0, w, h, screen, r.left, r.top, SRCCOPY);
    ReleaseDC(parent, screen);
    GdiFlush();
    let px = std::slice::from_raw_parts_mut(bits as *mut u32, (w * h) as usize);
    let (color, t) = colors(kind);
    tint(px, color, t);
    let col = 0xFF00_0000 | ((color & 0xFF) << 16) | (color & 0xFF00) | ((color >> 16) & 0xFF);
    let (inset, thick) = (s(2), s(2).max(2));
    let (dash, gap) = if kind == Kind::Drop { (s(8), s(5)) } else { (1, 0) };
    // A close preview sits inside the pane's red frame: no second outline.
    for y in 0..h {
        for x in 0..w {
            if kind == Kind::Drop && outline_pixel(x, y, w, h, inset, thick, dash, gap) {
                px[(y * w + x) as usize] = col;
            }
        }
    }
    // The label: a rounded pill in the middle.
    let font = theme::font(theme::ui_face(), 15, dpi);
    let oldf = SelectObject(mem, font as HGDIOBJ);
    let t16 = wide(label);
    let mut tr = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    DrawTextW(mem, t16.as_ptr(), -1, &mut tr, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
    let (pw, ph) = ((tr.right + s(32)).min(w - s(8)), (tr.bottom + s(16)).min(h - s(8)));
    if pw > s(24) && ph > s(12) {
        let pill = RECT { left: (w - pw) / 2, top: (h - ph) / 2, right: (w - pw) / 2 + pw, bottom: (h - ph) / 2 + ph };
        let bg = GetPixel(mem, pill.left, pill.top);
        theme::round_rect(mem, pill, s(6), false, color, bg);
        let fg = if kind == Kind::Drop && theme::is_dark() { theme::rgb(0, 0, 0) } else { theme::rgb(255, 255, 255) };
        SetBkMode(mem, TRANSPARENT as i32);
        SetTextColor(mem, fg);
        let mut lr = pill;
        DrawTextW(mem, t16.as_ptr(), -1, &mut lr, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
    }
    SelectObject(mem, oldf);
    DeleteObject(font as HGDIOBJ);
    GdiFlush();
    for p in px.iter_mut() {
        *p |= 0xFF00_0000;
    }
    SelectObject(mem, old);
    DeleteDC(mem);
    bmp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dashed_outline_is_a_ring_with_gaps_and_solid_has_none() {
        let (w, h) = (100, 60);
        // Inside the ring and outside the inset: never.
        assert!(!outline_pixel(50, 30, w, h, 2, 2, 8, 5));
        assert!(!outline_pixel(0, 0, w, h, 2, 2, 8, 5));
        assert!(!outline_pixel(1, 30, w, h, 2, 2, 8, 5));
        // Solid: every pixel of the ring.
        assert!((2..98).all(|x| outline_pixel(x, 2, w, h, 2, 2, 1, 0)));
        assert!((2..58).all(|y| outline_pixel(97, y, w, h, 2, 2, 1, 0)));
        // Dashed: 8 on, 5 off along the top edge.
        let top: Vec<bool> = (2..98).map(|x| outline_pixel(x, 2, w, h, 2, 2, 8, 5)).collect();
        assert!(top[..8].iter().all(|&b| b) && top[8..13].iter().all(|&b| !b) && top[13]);
        assert!(top.iter().filter(|&&b| b).count() > top.len() / 2);
    }

    #[test]
    fn tint_moves_each_pixel_toward_the_color() {
        let mut px = [0x00_00_00_00u32, 0x00_FF_FF_FF];
        tint(&mut px, theme::rgb(255, 0, 0), 0.25);
        let r = |p: u32| (p >> 16) & 0xFF;
        let g = |p: u32| (p >> 8) & 0xFF;
        assert!(r(px[0]) > 50 && g(px[0]) == 0, "{:08x}", px[0]);
        assert!(r(px[1]) == 255 && g(px[1]) < 200, "{:08x}", px[1]);
        assert_eq!(px[0] >> 24, 0xFF);
    }
}
