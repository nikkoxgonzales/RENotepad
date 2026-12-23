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

fn body_text(kind: GateKind) -> &'static str {
    let tr = crate::i18n::tr();
    match kind {
        GateKind::Large => tr.gate_large,
        GateKind::Binary { also_large: false } => tr.gate_binary,
        GateKind::Binary { also_large: true } => tr.gate_binary_large,
    }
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

/// The size of a text of the card in px, wrapped at `width`.
fn text_size(text: &str, dpi: i32, weight: i32, width: Option<i32>) -> (i32, i32) {
    let font = theme::font_weight(theme::ui_face(), 13, dpi as u32, weight);
    let size = crate::content_dialog::measure(font, &text.encode_utf16().collect::<Vec<_>>(), width);
    unsafe { DeleteObject(font) };
    size
}

/// Gate geometry without a window, so that tests can check narrow panes.
struct GateLayout {
    card: RECT,
    body_rect: RECT,
    open_rect: RECT,
    hex_rect: RECT,
    close_rect: RECT,
}

fn gate_layout(w: i32, h: i32, dpi: i32, kind: GateKind) -> GateLayout {
    let is_binary = matches!(kind, GateKind::Binary { .. });
    let s = |v: i32| muldiv(v, dpi, 96);
    let tr = crate::i18n::tr();
    let pad = s(24);
    let gap = s(10);
    let btn_h = s(34);
    let button = |label: &str, min: i32| s(min).max(text_size(label, dpi, 600, None).0 + s(24));
    let open_w = if is_binary { button(tr.gate_open_text, 116) } else { button(tr.gate_open_file, 108) };
    let hex_w = if is_binary { button(tr.btn_view_hex, 96) } else { 0 };
    let close_w = button(tr.gate_close_tab, 100);
    // The minimum width must never defeat the window clamp: cap by the
    // pane last, so card_w <= w and cx >= 0 at every width and DPI.
    let avail_w = (w - s(32)).max(0);
    let n_buttons = if is_binary { 3 } else { 2 };
    let one_row_w = open_w + close_w + gap * (n_buttons - 1) + hex_w;
    // Long captions make the card wider, so that the buttons keep one row.
    let want_w = s(if is_binary { 480 } else { 440 }).max(one_row_w + pad * 2);
    let card_w = want_w.min(avail_w).max(s(280)).min(w.max(0));
    let pad = pad.min((card_w / 2).max(0));
    let inner_w = (card_w - pad * 2).max(0);
    let stacked = inner_w < one_row_w;
    let buttons_h = if stacked { btn_h * n_buttons + gap * (n_buttons - 1) } else { btn_h };
    // The body wraps to more lines in a narrow pane or in a long language. The
    // card grows so that every line fits above the buttons, as far as the pane is high.
    let base_h = s(if is_binary { 206 } else { 196 }) + buttons_h - btn_h;
    let fixed_body_h = base_h - s(58) - s(22) - buttons_h - s(8);
    let body_need_h = text_size(body_text(kind), dpi, 400, Some(inner_w)).1;
    let body_extra = (body_need_h - fixed_body_h).min((h - s(32) - base_h).max(s(92))).max(0);
    let card_h = base_h + body_extra;
    let cx = ((w - card_w) / 2).max(0);
    let cy = ((h - card_h) / 2).max(s(16));
    let card = RECT { left: cx, top: cy, right: cx + card_w, bottom: cy + card_h };
    let zero = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    let by = card.bottom - s(22) - buttons_h;
    // Body text ends above the button block in both layouts.
    let body_rect = RECT {
        left: card.left + pad,
        top: card.top + s(58),
        right: card.right - pad,
        bottom: by - s(8),
    };
    let (open_rect, hex_rect, close_rect) = if stacked {
        let bw = inner_w;
        let open = RECT { left: card.left + pad, top: by, right: card.left + pad + bw, bottom: by + btn_h };
        let hex = if is_binary {
            let top = by + btn_h + gap;
            RECT { left: card.left + pad, top, right: card.left + pad + bw, bottom: top + btn_h }
        } else { zero };
        let close_top = if is_binary { by + (btn_h + gap) * 2 } else { by + btn_h + gap };
        let close = RECT { left: card.left + pad, top: close_top, right: card.left + pad + bw, bottom: close_top + btn_h };
        (open, hex, close)
    } else {
        let open = RECT { left: card.left + pad, top: by, right: card.left + pad + open_w, bottom: by + btn_h };
        let (hex, close) = if is_binary {
            let hex = RECT { left: open.right + gap, top: by, right: open.right + gap + hex_w, bottom: by + btn_h };
            let close = RECT { left: hex.right + gap, top: by, right: hex.right + gap + close_w, bottom: by + btn_h };
            (hex, close)
        } else {
            let close = RECT { left: open.right + gap, top: by, right: open.right + gap + close_w, bottom: by + btn_h };
            (zero, close)
        };
        (open, hex, close)
    };
    GateLayout { card, body_rect, open_rect, hex_rect, close_rect }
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
    let layout = gate_layout(w, h, dpi as i32, st.kind);
    let card = layout.card;
    let mut r_body = layout.body_rect;
    st.open_rect = layout.open_rect;
    st.hex_rect = layout.hex_rect;
    st.close_rect = layout.close_rect;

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
    let body = body_text(st.kind);
    let bw = wide(body);
    DrawTextW(mem, bw.as_ptr(), -1, &mut r_body, DT_LEFT | DT_WORDBREAK | DT_NOPREFIX);

    let tr = crate::i18n::tr();
    let open_label = if is_binary { tr.gate_open_text } else { tr.gate_open_file };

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
        paint_secondary_btn(mem, st.hex_rect, tr.btn_view_hex, s(4), st.hover == Btn::Hex, st.pressed == Btn::Hex, dark, card_bg, border, p.text);
    }
    paint_secondary_btn(mem, st.close_rect, tr.gate_close_tab, s(4), st.hover == Btn::Close, st.pressed == Btn::Close, dark, card_bg, border, p.text);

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
    fn narrow_pane_gate_layout_stays_inside_client_rect() {
        // Scaled pane widths at each DPI: 160/220/280 logic points.
        for dpi in [96, 144, 192] {
            for pts_w in [160, 220, 280, 320, 500, 900] {
                let w = muldiv(pts_w, dpi, 96);
                let h = muldiv(600, dpi, 96);
                for (is_binary, kind) in [(true, GateKind::Binary { also_large: false }), (true, GateKind::Binary { also_large: true }), (false, GateKind::Large)] {
                    let l = gate_layout(w, h, dpi, kind);
                    assert!(l.card.left >= 0, "card left {} dpi={dpi} w={w} binary={is_binary}", l.card.left);
                    assert!(l.card.right <= w, "card right {} > w={w} dpi={dpi} binary={is_binary}", l.card.right);
                    assert!(l.card.right - l.card.left <= w);
                    assert!(l.card.top >= 0 && l.card.bottom <= h, "card ({},{})-({},{}) outside h={h} dpi={dpi}", l.card.left, l.card.top, l.card.right, l.card.bottom);
                    assert!(l.body_rect.bottom <= l.open_rect.top, "body bottom {} overlaps buttons top {} dpi={dpi} binary={is_binary}", l.body_rect.bottom, l.open_rect.top);
                    for (name, r) in [("open", &l.open_rect), ("hex", &l.hex_rect), ("close", &l.close_rect)] {
                        if r.right <= r.left { continue; }
                        assert!(r.left >= 0 && r.right <= w, "{name} ({},{})-({},{}) outside 0..{w} dpi={dpi} binary={is_binary}", r.left, r.top, r.right, r.bottom);
                        assert!(r.left >= l.card.left && r.right <= l.card.right, "{name} ({},{})-({},{}) outside card ({},{})-({},{})", r.left, r.top, r.right, r.bottom, l.card.left, l.card.top, l.card.right, l.card.bottom);
                        assert!(r.top >= l.card.top && r.bottom <= l.card.bottom, "{name} ({},{})-({},{}) outside card vertically ({},{})-({},{})", r.left, r.top, r.right, r.bottom, l.card.left, l.card.top, l.card.right, l.card.bottom);
                    }
                }
            }
        }
        // Wide panes keep the original one-row geometry at 96 DPI.
        let bin = gate_layout(900, 600, 96, GateKind::Binary { also_large: false });
        assert_eq!((bin.card.right - bin.card.left, bin.card.bottom - bin.card.top), (480, 206));
        assert_eq!(bin.open_rect.top, bin.hex_rect.top);
        assert_eq!(bin.hex_rect.top, bin.close_rect.top);
        let large = gate_layout(900, 600, 96, GateKind::Large);
        assert_eq!((large.card.right - large.card.left, large.card.bottom - large.card.top), (440, 196));
        assert_eq!(large.open_rect.top, large.close_rect.top);
        assert_eq!((large.hex_rect.left, large.hex_rect.right), (0, 0));
        // Narrow binary panes stack instead of overflowing.
        let narrow = gate_layout(260, 600, 96, GateKind::Binary { also_large: false });
        let body = text_size(body_text(GateKind::Binary { also_large: false }), 96, 400, Some(narrow.body_rect.right - narrow.body_rect.left)).1;
        assert!(narrow.body_rect.bottom - narrow.body_rect.top >= body, "narrow body rect must fit wrapped lines: ({},{})-({},{})", narrow.body_rect.left, narrow.body_rect.top, narrow.body_rect.right, narrow.body_rect.bottom);
        assert!(narrow.open_rect.bottom <= narrow.hex_rect.top);
        assert!(narrow.hex_rect.bottom <= narrow.close_rect.top);
    }

    #[test]
    fn no_text_of_the_card_is_cut_in_any_language() {
        crate::i18n::in_each_language(|lang| {
            let tr = crate::i18n::tr();
            for dpi in [96, 144] {
                for pts_w in [260, 420, 900] {
                    for kind in [GateKind::Binary { also_large: false }, GateKind::Binary { also_large: true }, GateKind::Large] {
                        let l = gate_layout(muldiv(pts_w, dpi, 96), muldiv(600, dpi, 96), dpi, kind);
                        let body = text_size(body_text(kind), dpi, 400, Some(l.body_rect.right - l.body_rect.left)).1;
                        assert!(body <= l.body_rect.bottom - l.body_rect.top, "{lang:?} {pts_w} at {dpi}: the body needs {body} px");
                        let open = if matches!(kind, GateKind::Large) { tr.gate_open_file } else { tr.gate_open_text };
                        for (text, r) in [(open, l.open_rect), (tr.btn_view_hex, l.hex_rect), (tr.gate_close_tab, l.close_rect)] {
                            let need = text_size(text, dpi, 600, None).0;
                            assert!(r.right == r.left || need <= r.right - r.left, "{lang:?} {pts_w} at {dpi}: {text:?}");
                        }
                    }
                }
            }
        });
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