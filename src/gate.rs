//! In-tab centered gate shown when opening a binary/non-text file or a very
//! large file (VS Code style, non-blocking). Lets the user confirm before
//! loading binary data or megabytes into the Win32 edit control, while
//! keeping other tabs and the folder pane responsive.

use crate::{dialogs, muldiv, theme, wide};
use std::io::Read;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE, VK_RETURN,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Default large-file threshold (10 MB). Overridable via RENOTEPAD_LARGE_FILE_BYTES.
pub const DEFAULT_THRESHOLD: u64 = 10 * 1024 * 1024;

/// Number of leading bytes sniffed to detect binary content.
const SNIFF_BYTES: usize = 8192;

/// Posted to the main window when the user clicks "Open file" / "Open as text" (wparam = gate HWND).
pub const WM_GATE_OPEN: u32 = WM_APP + 8;
/// Posted to the main window when the user clicks "Close tab" (wparam = gate HWND).
pub const WM_GATE_CLOSE: u32 = WM_APP + 9;
/// Posted to the main window when the user clicks "View hex" on a binary gate (wparam = gate HWND).
pub const WM_GATE_HEX: u32 = WM_APP + 11;

const CLASS: &str = "RENotepadGate";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GateKind {
    Large,
    Binary { also_large: bool },
}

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

/// Known non-text / binary extensions (archives, Office docs, executables,
/// compiled objects, audio/video, fonts, databases, raw binaries).
/// Note: `.ts` is deliberately excluded because it is TypeScript source.
pub fn is_known_binary_ext(path: &str) -> bool {
    let Some(ext) = std::path::Path::new(path).extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        // Archives & packages
        "zip" | "7z" | "rar" | "gz" | "gzip" | "bz2" | "xz" | "zst" | "tar" | "cab"
        | "iso" | "img" | "dmg" | "nupkg" | "vsix" | "crx" | "apk" | "ipa" | "jar"
        | "war" | "ear" | "whl" | "egg" | "deb" | "rpm" | "msi" | "msix" | "appx"
        // Executables, libraries, compiled & debug artifacts
        | "exe" | "dll" | "sys" | "drv" | "ocx" | "cpl" | "scr" | "com" | "efi"
        | "pdb" | "obj" | "o" | "lib" | "a" | "so" | "dylib" | "rlib" | "rmeta"
        | "pyc" | "pyo" | "class" | "wasm" | "node" | "lnk" | "dmp" | "etl" | "evtx" | "pf"
        // Office & binary documents
        | "xlsx" | "xls" | "xlsm" | "xlsb" | "xltx" | "docx" | "doc" | "docm" | "dotx"
        | "pptx" | "ppt" | "pptm" | "odt" | "ods" | "odp" | "pdf" | "chm" | "hlp"
        | "epub" | "mobi" | "one" | "pub" | "vsdx"
        // Audio & video
        | "mp3" | "wav" | "flac" | "ogg" | "oga" | "opus" | "m4a" | "aac" | "wma"
        | "mid" | "midi" | "mp4" | "m4v" | "mkv" | "avi" | "mov" | "wmv" | "webm"
        | "flv" | "mpg" | "mpeg" | "3gp"
        // Fonts
        | "ttf" | "otf" | "woff" | "woff2" | "eot" | "fon"
        // Databases, design & raw binary
        | "sqlite" | "sqlite3" | "db" | "db-wal" | "db-shm" | "mdb" | "accdb"
        | "psd" | "ai" | "indd" | "sketch" | "fig" | "blend" | "fbx" | "glb" | "3ds"
        | "bin" | "dat" | "pak" | "rom" | "cur" | "ani"
    )
}

fn is_text_control_u16(u: u16) -> bool {
    matches!(u, 0x09 | 0x0A | 0x0B | 0x0C | 0x0D | 0x1B)
}

fn sniff_utf16_units(bytes: &[u8], le: bool) -> bool {
    let pairs = bytes.len() / 2;
    if pairs == 0 {
        return false;
    }
    let mut ctrl = 0usize;
    for &chunk in bytes.as_chunks::<2>().0 {
        let u = if le {
            u16::from_le_bytes([chunk[0], chunk[1]])
        } else {
            u16::from_be_bytes([chunk[0], chunk[1]])
        };
        if u == 0 {
            return true;
        }
        if u < 0x20 && !is_text_control_u16(u) {
            ctrl += 1;
        }
    }
    ctrl * 10 > pairs
}

/// Sniffs a file prefix (up to 8 KB) to determine if it is binary.
/// Handles empty files, UTF-8/UTF-16 BOMs, BOM-less UTF-16 text, and ANSI logs.
pub fn sniff_binary(bytes: &[u8]) -> bool {
    if bytes.is_empty() {
        return false;
    }
    // UTF-16 LE / BE BOM: inspect as 16-bit code units so ASCII NUL high-bytes do not false-positive.
    if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xFE {
        return sniff_utf16_units(&bytes[2..], true);
    }
    if bytes.len() >= 2 && bytes[0] == 0xFE && bytes[1] == 0xFF {
        return sniff_utf16_units(&bytes[2..], false);
    }
    let slice = if bytes.len() >= 3 && bytes[0] == 0xEF && bytes[1] == 0xBB && bytes[2] == 0xBF {
        &bytes[3..]
    } else {
        bytes
    };
    if slice.is_empty() {
        return false;
    }
    // BOM-less UTF-16 heuristic (common on Windows): one byte parity is mostly 0x00
    // while the other parity is overwhelmingly printable ASCII / whitespace.
    if slice.len() >= 4 && slice.len() % 2 == 0 {
        let pairs = slice.len() / 2;
        let (mut even_nul, mut odd_nul, mut even_txt, mut odd_txt) = (0usize, 0usize, 0usize, 0usize);
        for &chunk in slice.as_chunks::<2>().0 {
            if chunk[0] == 0 { even_nul += 1; }
            if chunk[1] == 0 { odd_nul += 1; }
            if (0x20..=0x7E).contains(&chunk[0]) || is_text_control_u16(chunk[0] as u16) { even_txt += 1; }
            if (0x20..=0x7E).contains(&chunk[1]) || is_text_control_u16(chunk[1] as u16) { odd_txt += 1; }
        }
        if (odd_nul * 10 >= pairs * 3 && even_txt * 100 >= pairs * 85)
            || (even_nul * 10 >= pairs * 3 && odd_txt * 100 >= pairs * 85)
        {
            return sniff_utf16_units(slice, odd_nul >= even_nul);
        }
    }
    // Non-UTF-16: any NUL byte is a definitive binary indicator (same rule as Git & VS Code).
    let mut ctrl = 0usize;
    for &b in slice {
        if b == 0 {
            return true;
        }
        if b < 0x20 && !is_text_control_u16(b as u16) {
            ctrl += 1;
        }
    }
    ctrl * 10 > slice.len()
}

/// Classifies whether a file should show an in-tab gate before loading.
/// Reads at most 8 KB from disk when extension alone is not decisive.
pub fn classify(path: &str, size: u64) -> Option<GateKind> {
    let also_large = size >= threshold();
    if is_known_binary_ext(path) {
        return Some(GateKind::Binary { also_large });
    }
    if size > 0 {
        if let Ok(f) = std::fs::File::open(path) {
            let mut buf = Vec::with_capacity(SNIFF_BYTES.min(size as usize));
            if f.take(SNIFF_BYTES as u64).read_to_end(&mut buf).is_ok() && sniff_binary(&buf) {
                return Some(GateKind::Binary { also_large });
            }
        }
    }
    if also_large {
        Some(GateKind::Large)
    } else {
        None
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Btn {
    None,
    Open,
    Hex,
    Close,
}

struct State {
    parent: HWND,
    name: String,
    size_text: String,
    kind: GateKind,
    hover: Btn,
    pressed: Btn,
    tracking: bool,
    open_rect: RECT,
    hex_rect: RECT,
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

/// Creates a hidden in-tab gate child window for a large or binary file.
pub fn create(parent: HWND, path: &str, size: u64, kind: GateKind) -> HWND {
    ensure_class();
    let name = std::path::Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string());
    let zero = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    let st = Box::new(State {
        parent,
        name,
        size_text: format_size(size),
        kind,
        hover: Btn::None,
        pressed: Btn::None,
        tracking: false,
        open_rect: zero,
        hex_rect: zero,
        close_rect: zero,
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
    r.right > r.left && x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

fn hit(st: &State, x: i32, y: i32) -> Btn {
    if contains(&st.open_rect, x, y) {
        Btn::Open
    } else if contains(&st.hex_rect, x, y) {
        Btn::Hex
    } else if contains(&st.close_rect, x, y) {
        Btn::Close
    } else {
        Btn::None
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn paint_secondary_btn(
    mem: HDC,
    r: RECT,
    label: &str,
    rad: i32,
    hovered: bool,
    pressed: bool,
    dark: bool,
    card_bg: u32,
    border: u32,
    text_col: u32,
) {
    let bg = match (hovered, pressed, dark) {
        (_, true, true) => theme::rgb(52, 52, 52),
        (true, _, true) => theme::rgb(62, 62, 62),
        (_, _, true) => theme::rgb(46, 46, 46),
        (_, true, false) => theme::rgb(224, 224, 224),
        (true, _, false) => theme::rgb(236, 236, 236),
        (_, _, false) => theme::rgb(245, 245, 245),
    };
    theme::round_rect(mem, r, rad, false, border, card_bg);
    let inner = RECT { left: r.left + 1, top: r.top + 1, right: r.right - 1, bottom: r.bottom - 1 };
    theme::round_rect(mem, inner, (rad - 1).max(1), false, bg, border);
    SetTextColor(mem, text_col);
    let mut tr = r;
    let w = wide(label);
    DrawTextW(mem, w.as_ptr(), -1, &mut tr, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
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

    let is_binary = matches!(st.kind, GateKind::Binary { .. });
    let base_w = if is_binary { 480 } else { 440 };
    let card_w = s(base_w).min(w - s(32)).max(s(280));
    let card_h = s(if is_binary { 206 } else { 196 });
    let cx = (w - card_w) / 2;
    let cy = ((h - card_h) / 2).max(s(16));
    let card = RECT { left: cx, top: cy, right: cx + card_w, bottom: cy + card_h };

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
        bottom: card.top + s(134),
    };
    let body = match st.kind {
        GateKind::Large => {
            "This file is very large and may take a moment to load. Syntax highlighting and JSON auto-formatting will be turned off to keep editing responsive."
        }
        GateKind::Binary { also_large: false } => {
            "This file is binary or uses an unsupported text encoding, so it will not display cleanly as text. Opening it as text is read-only to prevent corrupting the file."
        }
        GateKind::Binary { also_large: true } => {
            "This file is binary and very large. You can inspect it safely in hex, or open it as read-only text with syntax highlighting turned off."
        }
    };
    let bw = wide(body);
    DrawTextW(mem, bw.as_ptr(), -1, &mut r_body, DT_LEFT | DT_WORDBREAK | DT_NOPREFIX);

    let btn_h = s(34);
    let gap = s(10);
    let by = card.bottom - s(22) - btn_h;
    let open_label = if is_binary { "Open as text" } else { "Open file" };
    let open_w = s(if is_binary { 116 } else { 108 });
    let close_w = s(100);
    st.open_rect = RECT { left: card.left + s(24), top: by, right: card.left + s(24) + open_w, bottom: by + btn_h };
    if is_binary {
        let hex_w = s(96);
        st.hex_rect = RECT { left: st.open_rect.right + gap, top: by, right: st.open_rect.right + gap + hex_w, bottom: by + btn_h };
        st.close_rect = RECT { left: st.hex_rect.right + gap, top: by, right: st.hex_rect.right + gap + close_w, bottom: by + btn_h };
    } else {
        st.hex_rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        st.close_rect = RECT { left: st.open_rect.right + gap, top: by, right: st.open_rect.right + gap + close_w, bottom: by + btn_h };
    }

    let open_bg = match (st.hover == Btn::Open, st.pressed == Btn::Open, dark) {
        (_, true, true) => theme::rgb(78, 178, 224),
        (true, _, true) => theme::rgb(112, 214, 255),
        (_, _, true) => p.accent,
        (_, true, false) => theme::rgb(0, 84, 158),
        (true, _, false) => theme::rgb(16, 118, 208),
        (_, _, false) => p.accent,
    };
    let open_fg = if dark { theme::rgb(16, 16, 16) } else { theme::rgb(255, 255, 255) };
    theme::round_rect(mem, st.open_rect, s(4), false, open_bg, card_bg);
    SelectObject(mem, btn_font);
    SetTextColor(mem, open_fg);
    let mut r_open = st.open_rect;
    let ow = wide(open_label);
    DrawTextW(mem, ow.as_ptr(), -1, &mut r_open, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);

    if is_binary {
        paint_secondary_btn(mem, st.hex_rect, "View hex", s(4), st.hover == Btn::Hex, st.pressed == Btn::Hex, dark, card_bg, border, p.text);
    }
    paint_secondary_btn(mem, st.close_rect, "Close tab", s(4), st.hover == Btn::Close, st.pressed == Btn::Close, dark, card_bg, border, p.text);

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
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            if !st.tracking {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut tme);
                st.tracking = true;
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
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            st.pressed = hit(st, x, y);
            InvalidateRect(hwnd, std::ptr::null(), 0);
            0
        }
        WM_LBUTTONUP => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            let up = hit(st, x, y);
            let was = st.pressed;
            st.pressed = Btn::None;
            InvalidateRect(hwnd, std::ptr::null(), 0);
            if up != Btn::None && up == was {
                let post = match up {
                    Btn::Open => WM_GATE_OPEN,
                    Btn::Hex => WM_GATE_HEX,
                    Btn::Close => WM_GATE_CLOSE,
                    Btn::None => 0,
                };
                if post != 0 {
                    PostMessageW(st.parent, post, hwnd as WPARAM, 0);
                }
            }
            0
        }
        WM_KEYDOWN => {
            let vk = wparam as u16;
            if vk == VK_RETURN {
                PostMessageW(st.parent, WM_GATE_OPEN, hwnd as WPARAM, 0);
                return 0;
            } else if vk == VK_ESCAPE {
                PostMessageW(st.parent, WM_GATE_CLOSE, hwnd as WPARAM, 0);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
            0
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

    #[test]
    fn known_binary_exts_and_text_exclusions() {
        for f in ["book.xlsx", "arch.ZIP", "app.exe", "lib.dll", "doc.pdf", "vid.mp4", "font.woff2", "data.sqlite", "mod.wasm"] {
            assert!(is_known_binary_ext(f), "{f} should be known binary");
        }
        for f in ["main.ts", "notes.txt", "lib.rs", "data.csv", "config.json", "README.md", "run.ps1", "Makefile"] {
            assert!(!is_known_binary_ext(f), "{f} should NOT be known binary");
        }
    }

    #[test]
    fn sniff_binary_handles_text_utf16_ansi_and_binaries() {
        assert!(!sniff_binary(b""));
        assert!(!sniff_binary(b"Hello, world!\r\nLine 2\tTabbed\n"));
        assert!(!sniff_binary("Kamusta mundo! 日本語 🚀".as_bytes()));
        assert!(!sniff_binary(b"\xEF\xBB\xBFhello utf8 bom"));
        // UTF-16 LE with BOM: "Hi\r\n"
        assert!(!sniff_binary(&[0xFF, 0xFE, b'H', 0, b'i', 0, 0x0D, 0, 0x0A, 0]));
        // UTF-16 BE with BOM: "Hi"
        assert!(!sniff_binary(&[0xFE, 0xFF, 0, b'H', 0, b'i']));
        // BOM-less UTF-16 LE text
        assert!(!sniff_binary(&[b'H', 0, b'e', 0, b'l', 0, b'l', 0, b'o', 0, b'!', 0]));
        // ANSI color escape log
        assert!(!sniff_binary(b"\x1b[32mINFO\x1b[0m server started\n"));
        // ZIP / XLSX magic with NUL bytes
        assert!(sniff_binary(b"PK\x03\x04\x14\x00\x06\x00\x08\x00"));
        // PE / EXE header
        assert!(sniff_binary(b"MZ\x90\x00\x03\x00\x00\x00\x04\x00"));
        // Non-NUL control-heavy binary
        assert!(sniff_binary(&[0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x0E, 0x0F]));
    }
}