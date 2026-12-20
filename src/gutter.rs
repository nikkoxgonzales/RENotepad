//! Line-number gutter docked left of the editor, painted by hand so it follows
//! the theme, editor zoom, and word wrap without interfering with the EDIT
//! control's own scroll or colored-paint fast path.

use crate::{muldiv, theme, wide};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateSolidBrush, DeleteObject, GetDC, GetStockObject, GetTextExtentPoint32W, InvalidateRect,
    ReleaseDC, RoundRect, SelectObject, HDC, HFONT, NULL_PEN,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "RENotepadGutter";

pub struct Gutter {
    pub hwnd: HWND,
    pub width: i32,
}

impl Gutter {
    pub fn empty() -> Gutter {
        Gutter { hwnd: std::ptr::null_mut(), width: 0 }
    }

    pub fn create(parent: HWND) -> Gutter {
        unsafe {
            let class = wide(CLASS);
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(proc_),
                hInstance: crate::dialogs::hinstance(),
                hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
                lpszClassName: class.as_ptr(),
                ..std::mem::zeroed()
            };
            RegisterClassExW(&wc);
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                std::ptr::null(),
                // CLIPSIBLINGS: the pane overlay (pane_overlay.rs) lies over the gutter.
                WS_CHILD | WS_CLIPSIBLINGS,
                0,
                0,
                0,
                0,
                parent,
                std::ptr::null_mut(),
                wc.hInstance,
                std::ptr::null(),
            );
            Gutter { hwnd, width: 0 }
        }
    }

    pub fn invalidate(&self) {
        if !self.hwnd.is_null() {
            unsafe { InvalidateRect(self.hwnd, std::ptr::null(), 0) };
        }
    }
}

/// Digit slots reserved for line_count (at least 3 so 1..999 stays steady).
pub fn digits(line_count: usize) -> i32 {
    let mut n = line_count.max(1);
    let mut d = 0i32;
    while n > 0 {
        n /= 10;
        d += 1;
    }
    d.max(3)
}

/// Pixel width of the gutter for line_count lines in font at dpi.
pub fn calc_width(hwnd: HWND, font: HFONT, dpi: u32, line_count: usize) -> i32 {
    let digit_w = unsafe {
        let dc = GetDC(hwnd);
        let old = if !font.is_null() { SelectObject(dc, font) } else { std::ptr::null_mut() };
        let mut sz: SIZE = std::mem::zeroed();
        let ch = b'9' as u16;
        GetTextExtentPoint32W(dc, &ch, 1, &mut sz);
        if !old.is_null() {
            SelectObject(dc, old);
        }
        ReleaseDC(hwnd, dc);
        sz.cx.max(6)
    };
    muldiv(16, dpi as i32, 96) + digits(line_count) * digit_w + muldiv(10, dpi as i32, 96) + 1
}

/// Paint a rounded-square accent bookmark marker vertically centered in a gutter row.
pub fn paint_bookmark_marker(hdc: HDC, left: i32, y: i32, line_h: i32, dpi: u32, dark: bool) {
    let size = muldiv(7, dpi as i32, 96).max(5).min(line_h.saturating_sub(2).max(4));
    let top = y + (line_h - size) / 2;
    let r = muldiv(3, dpi as i32, 96).max(2);
    let color = if dark { theme::rgb(96, 205, 255) } else { theme::rgb(0, 103, 192) };
    unsafe {
        let brush = CreateSolidBrush(color);
        let old_b = SelectObject(hdc, brush);
        let old_p = SelectObject(hdc, GetStockObject(NULL_PEN));
        RoundRect(hdc, left, top, left + size + 1, top + size + 1, r, r);
        SelectObject(hdc, old_p);
        SelectObject(hdc, old_b);
        DeleteObject(brush);
    }
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            if let Some(a) = crate::app::try_app() {
                a.paint_gutter(hwnd);
            }
            0
        }
        WM_PRINTCLIENT => {
            if let Some(a) = crate::app::try_app() {
                a.paint_gutter_dc(hwnd, wparam as HDC);
            }
            0
        }
        WM_MOUSEWHEEL => {
            if let Some(a) = crate::app::try_app() {
                let e = a.active_edit();
                if !e.is_null() {
                    return SendMessageW(e, WM_MOUSEWHEEL, wparam, lparam);
                }
            }
            0
        }
        WM_LBUTTONDOWN => {
            if let Some(a) = crate::app::try_app() {
                let y = ((lparam >> 16) & 0xFFFF) as u16 as i16 as i32;
                a.click_gutter(y);
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_has_minimum_three_and_grows_at_powers_of_ten() {
        assert_eq!(digits(0), 3);
        assert_eq!(digits(1), 3);
        assert_eq!(digits(99), 3);
        assert_eq!(digits(999), 3);
        assert_eq!(digits(1000), 4);
        assert_eq!(digits(9999), 4);
        assert_eq!(digits(100_000), 6);
    }
}
