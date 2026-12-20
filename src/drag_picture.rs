//! The drag picture of a file or a tab: its icon and its name on a rounded,
//! half see-through plate, the way File Explorer shows a dragged file. The
//! shell's drag image helper takes the bitmap (premultiplied 32-bit ARGB).

use crate::{muldiv, theme, wide};
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
use windows_sys::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_USEFILEATTRIBUTES};
use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, DrawIconEx, DI_NORMAL};

/// The opacity of the plate (0..=255): half see-through, as in File Explorer.
pub const PLATE_ALPHA: u32 = 200;

/// Is (x, y) inside a rounded rectangle of w x h with corner radius r?
pub fn in_round_rect(x: i32, y: i32, w: i32, h: i32, r: i32) -> bool {
    if x < 0 || y < 0 || x >= w || y >= h {
        return false;
    }
    let r = r.max(0).min(w / 2).min(h / 2);
    let cx = if x < r { r } else if x >= w - r { w - r - 1 } else { return true };
    let cy = if y < r { r } else if y >= h - r { h - r - 1 } else { return true };
    let (dx, dy) = (x - cx, y - cy);
    dx * dx + dy * dy <= r * r
}

/// Premultiply 0x00RRGGBB by alpha `a`.
pub fn premultiply(px: u32, a: u32) -> u32 {
    let ch = |shift: u32| (((px >> shift) & 0xFF) * a / 255) << shift;
    (a << 24) | ch(16) | ch(8) | ch(0)
}

/// The picture for `name`, with the icon of `icon_of`'s file type. Returns
/// the bitmap, its size and where the pointer sits in it.
pub fn render(icon_of: &str, name: &str, dpi: u32) -> Option<(HBITMAP, i32, i32, (i32, i32))> {
    let s = |v: i32| muldiv(v, dpi as i32, 96);
    unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let mem = CreateCompatibleDC(screen);
        ReleaseDC(std::ptr::null_mut(), screen);
        if mem.is_null() {
            return None;
        }
        let font = theme::font(theme::ui_face(), 14, dpi);
        let oldf = SelectObject(mem, font as HGDIOBJ);
        let t = wide(name);
        let mut tr = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        DrawTextW(mem, t.as_ptr(), -1, &mut tr, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
        let icon = s(32);
        let pad = s(8);
        let text_w = tr.right.min(s(280));
        let (w, h) = (pad + icon + pad + text_w + s(12), pad + icon + pad);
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
            SelectObject(mem, oldf);
            DeleteObject(font as HGDIOBJ);
            DeleteDC(mem);
            return None;
        }
        let old = SelectObject(mem, bmp as HGDIOBJ);
        let p = theme::palette();
        let (plate, border, fg) = if theme::is_dark() { (theme::rgb(43, 43, 43), p.separator, p.text) } else { (theme::rgb(252, 252, 252), p.separator, p.text) };
        theme::fill(mem, &RECT { left: 0, top: 0, right: w, bottom: h }, border);
        theme::fill(mem, &RECT { left: 1, top: 1, right: w - 1, bottom: h - 1 }, plate);
        let mut sfi: SHFILEINFOW = std::mem::zeroed();
        let path = wide(icon_of);
        if SHGetFileInfoW(path.as_ptr(), FILE_ATTRIBUTE_NORMAL, &mut sfi, std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LARGEICON | SHGFI_USEFILEATTRIBUTES) != 0 && !sfi.hIcon.is_null() {
            DrawIconEx(mem, pad, pad, sfi.hIcon, icon, icon, 0, std::ptr::null_mut(), DI_NORMAL);
            DestroyIcon(sfi.hIcon);
        }
        SetBkMode(mem, TRANSPARENT as i32);
        SetTextColor(mem, fg);
        let mut r = RECT { left: pad + icon + pad, top: 0, right: w - s(12), bottom: h };
        DrawTextW(mem, t.as_ptr(), -1, &mut r, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
        GdiFlush();
        let px = std::slice::from_raw_parts_mut(bits as *mut u32, (w * h) as usize);
        let radius = s(6);
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) as usize;
                px[i] = if in_round_rect(x, y, w, h, radius) { premultiply(px[i] & 0x00FF_FFFF, PLATE_ALPHA) } else { 0 };
            }
        }
        SelectObject(mem, old);
        SelectObject(mem, oldf);
        DeleteObject(font as HGDIOBJ);
        DeleteDC(mem);
        Some((bmp, w, h, (pad + icon / 2, pad + icon / 2)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plate_corners_are_clear_and_pixels_premultiplied() {
        assert!(!in_round_rect(0, 0, 100, 48, 6), "the corner pixel is outside");
        assert!(in_round_rect(6, 0, 100, 48, 6) && in_round_rect(50, 24, 100, 48, 6));
        assert!(!in_round_rect(100, 10, 100, 48, 6) && !in_round_rect(-1, 10, 100, 48, 6));
        assert!(in_round_rect(99, 24, 100, 48, 6));
        assert_eq!(premultiply(0x00FF_FFFF, 255), 0xFFFF_FFFF);
        let p = premultiply(0x00FF_8000, PLATE_ALPHA);
        assert_eq!(p >> 24, PLATE_ALPHA);
        assert!(((p >> 16) & 0xFF) <= PLATE_ALPHA && ((p >> 8) & 0xFF) < 0x80);
    }
}
