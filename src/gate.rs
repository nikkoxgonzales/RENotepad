//! In-tab centered gate shown when opening a very large file (VS Code style,
//! non-blocking). Lets the user confirm before loading megabytes into the Win32
//! edit control, while keeping other tabs and the folder pane responsive.

use crate::{dialogs, muldiv, theme, wide};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE, VK_RETURN,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Default threshold (10 MB). Overridable via RENOTEPAD_LARGE_FILE_BYTES for tests.
pub const DEFAULT_THRESHOLD: u64 = 10 * 1024 * 1024;

/// Posted to the main window when the user clicks "Open file" (wparam = gate HWND).
pub const WM_GATE_OPEN: u32 = WM_APP + 8;
/// Posted to the main window when the user clicks "Close tab" (wparam = gate HWND).
pub const WM_GATE_CLOSE: u32 = WM_APP + 9;

const CLASS: &str = "RENotepadGate";

pub fn threshold() -> u64 {
    std::env::var("RENOTEPAD_LARGE_FILE_BYTES")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(DEFAULT_THRESHOLD)
}

pub fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Btn {
    None,
    Open,
    Close,
}

struct State {
    parent: HWND,
    name: String,
    size_text: String,
    hover: Btn,
    pressed: Btn,
    tracking: bool,
    open_rect: RECT,
    close_rect: RECT,
}

fn ensure_class() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        let cls = wide(CLASS);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            hInstance: dialogs::hinstance(),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            lpszClassName: cls.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassExW(&wc);
    });
}

/// Creates a hidden in-tab large-file gate child window.
pub fn create(parent: HWND, path: &str, size: u64) -> HWND {
    ensure_class();
    let name = std::path::Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string());
    let st = Box::new(State {
        parent,
        name,
        size_text: format_size(size),
        hover: Btn::None,
        pressed: Btn::None,
        tracking: false,
        open_rect: RECT { left: 0, top: 0, right: 0, bottom: 0 },
        close_rect: RECT { left: 0, top: 0, right: 0, bottom: 0 },
    });
    let cls = wide(CLASS);
    unsafe {
        CreateWindowExW(
            0,
            cls.as_ptr(),
            std::ptr::null(),
            WS_CHILD | WS_CLIPSIBLINGS | WS_TABSTOP,
            0,
            0,
            0,
            0,
            parent,
            std::ptr::null_mut(),
            dialogs::hinstance(),
            Box::into_raw(st).cast(),
        )
    }
}

fn contains(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

fn hit(st: &State, x: i32, y: i32) -> Btn {
    if contains(&st.open_rect, x, y) {
        Btn::Open
    } else if contains(&st.close_rect, x, y) {
        Btn::Close
    } else {
        Btn::None
    }
}

unsafe fn paint(hwnd: HWND, st: &mut State) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let dc = BeginPaint(hwnd, &mut ps);
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut rc);
    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;
    if w <= 0 || h <= 0 {
        EndPaint(hwnd, &ps);
        return;
    }

    let dpi = GetDpiForWindow(hwnd).max(96);
    let s = |v: i32| muldiv(v, dpi as i32, 96);
    let dark = theme::is_dark();
    let p = theme::palette();

    let mem = CreateCompatibleDC(dc);
    let bmp = CreateCompatibleBitmap(dc, w, h);
    let old_bmp = SelectObject(mem, bmp);

    let bg = if dark { theme::EDIT_BG } else { theme::rgb(255, 255, 255) };
    let card_bg = p.surface;
    let border = p.separator;
    theme::fill(mem, &rc, bg);

    let card_w = s(440).min(w - s(32)).max(s(260));
    let card_h = s(196);
    let cx = (w - card_w) / 2;
    let cy = ((h - card_h) / 2).max(s(16));
    let card = RECT { left: cx, top: cy, right: cx + card_w, bottom: cy + card_h };

    // Antialiased rounded card border + fill.
    theme::round_rect(mem, card, s(8), false, border, bg);
    let inner = RECT { left: card.left + 1, top: card.top + 1, right: card.right - 1, bottom: card.bottom - 1 };
    theme::round_rect(mem, inner, s(7), false, card_bg, border);

    SetBkMode(mem, TRANSPARENT as i32);

    let face = theme::ui_face();
    let title_font = theme::font_weight(face, 16, dpi, 600);
    let body_font = theme::font(face, 13, dpi);
    let btn_font = theme::font_weight(face, 13, dpi, 600);

    let old_font = SelectObject(mem, title_font);
    SetTextColor(mem, p.text);
    let mut r_title = RECT {
        left: card.left + s(24),
        top: card.top + s(22),
        right: card.right - s(24),
        bottom: card.top + s(50),
    };
    let title = format!("{} ({})", st.name, st.size_text);
    let tw = wide(&title);
    DrawTextW(mem, tw.as_ptr(), -1, &mut r_title, DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);

    SelectObject(mem, body_font);
    SetTextColor(mem, p.text_secondary);
    let mut r_body = RECT {
        left: card.left + s(24),
        top: card.top + s(58),
        right: card.right - s(24),
        bottom: card.top + s(126),
    };
    let body = "This file is very large and may take a moment to load. Syntax highlighting and JSON auto-formatting will be turned off to keep editing responsive.";
    let bw = wide(body);
    DrawTextW(mem, bw.as_ptr(), -1, &mut r_body, DT_LEFT | DT_WORDBREAK | DT_NOPREFIX);

    let btn_h = s(34);
    let open_w = s(108);
    let close_w = s(104);
    let gap = s(10);
    let by = card.bottom - s(22) - btn_h;
    st.open_rect = RECT { left: card.left + s(24), top: by, right: card.left + s(24) + open_w, bottom: by + btn_h };
    st.close_rect = RECT { left: st.open_rect.right + gap, top: by, right: st.open_rect.right + gap + close_w, bottom: by + btn_h };

    let open_bg = match (st.hover == Btn::Open, st.pressed == Btn::Open, dark) {
        (_, true, true) => theme::rgb(78, 178, 224),
        (true, _, true) => theme::rgb(112, 214, 255),
        (_, _, true) => p.accent,
        (_, true, false) => theme::rgb(0, 84, 158),
        (true, _, false) => theme::rgb(16, 118, 208),
        (_, _, false) => p.accent,
    };
    let open_fg = if dark { theme::rgb(16, 16, 16) } else { theme::rgb(255, 255, 255) };
    theme::round_rect(mem, st.open_rect, s(5), false, open_bg, card_bg);
    SelectObject(mem, btn_font);
    SetTextColor(mem, open_fg);
    let mut ro = st.open_rect;
    let ow = wide("Open file");
    DrawTextW(mem, ow.as_ptr(), -1, &mut ro, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);

    let close_bg = if st.pressed == Btn::Close {
        p.pressed
    } else if st.hover == Btn::Close {
        p.hover
    } else {
        card_bg
    };
    theme::round_rect(mem, st.close_rect, s(5), false, border, card_bg);
    let ci = RECT { left: st.close_rect.left + 1, top: st.close_rect.top + 1, right: st.close_rect.right - 1, bottom: st.close_rect.bottom - 1 };
    theme::round_rect(mem, ci, s(4), false, close_bg, border);
    SelectObject(mem, body_font);
    SetTextColor(mem, p.text);
    let mut rc_btn = st.close_rect;
    let cw = wide("Close tab");
    DrawTextW(mem, cw.as_ptr(), -1, &mut rc_btn, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);

    SelectObject(mem, old_font);
    DeleteObject(title_font);
    DeleteObject(body_font);
    DeleteObject(btn_font);

    BitBlt(dc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
    SelectObject(mem, old_bmp);
    DeleteObject(bmp);
    DeleteDC(mem);
    EndPaint(hwnd, &ps);
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return 1;
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut State;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            paint(hwnd, st);
            0
        }
        WM_MOUSEMOVE => {
            let x = (lparam as u32 & 0xFFFF) as i16 as i32;
            let y = ((lparam as u32 >> 16) & 0xFFFF) as i16 as i32;
            if !st.tracking {
                st.tracking = true;
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut tme);
            }
            let h = hit(st, x, y);
            if h != st.hover {
                st.hover = h;
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            0
        }
        WM_MOUSELEAVE => {
            st.tracking = false;
            if st.hover != Btn::None || st.pressed != Btn::None {
                st.hover = Btn::None;
                st.pressed = Btn::None;
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            0
        }
        WM_LBUTTONDOWN => {
            SetFocus(hwnd);
            let x = (lparam as u32 & 0xFFFF) as i16 as i32;
            let y = ((lparam as u32 >> 16) & 0xFFFF) as i16 as i32;
            st.pressed = hit(st, x, y);
            InvalidateRect(hwnd, std::ptr::null(), 0);
            0
        }
        WM_LBUTTONUP => {
            let x = (lparam as u32 & 0xFFFF) as i16 as i32;
            let y = ((lparam as u32 >> 16) & 0xFFFF) as i16 as i32;
            let h = hit(st, x, y);
            let fired = h != Btn::None && h == st.pressed;
            st.pressed = Btn::None;
            InvalidateRect(hwnd, std::ptr::null(), 0);
            if fired {
                let m = if h == Btn::Open { WM_GATE_OPEN } else { WM_GATE_CLOSE };
                PostMessageW(st.parent, m, hwnd as WPARAM, 0);
            }
            0
        }
        WM_KEYDOWN => {
            let vk = wparam as u16;
            if vk == VK_RETURN {
                PostMessageW(st.parent, WM_GATE_OPEN, hwnd as WPARAM, 0);
                return 0;
            }
            if vk == VK_ESCAPE {
                PostMessageW(st.parent, WM_GATE_CLOSE, hwnd as WPARAM, 0);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_size_scales_cleanly() {
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(2048), "2.0 KB");
        assert_eq!(format_size(15 * 1024 * 1024), "15.0 MB");
        assert_eq!(format_size(2 * 1024 * 1024 * 1024), "2.00 GB");
    }
}