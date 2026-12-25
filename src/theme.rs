//! Dark and light mode for a plain Win32 app. The window chrome (tab strip,
//! menu bar, status bar) is painted by hand from `palette()`. The rest is the
//! usual set of pieces: uxtheme's (undocumented, ordinal-only) app-mode calls
//! for popup menus and scrollbars, and WM_CTLCOLOR* for the edit and dialogs.

use crate::{muldiv, wide};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{DwmExtendFrameIntoClientArea, DwmSetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, CreateFontIndirectW, CreateSolidBrush, DeleteDC, DeleteObject,
    DrawTextW, EnumFontFamiliesExW, FillRect, GdiFlush, GetDC, GetStockObject, ReleaseDC, SelectObject, SetBkColor, SetBkMode,
    SetDCBrushColor, SetPixelV, SetTextColor, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CLEARTYPE_QUALITY, DC_BRUSH,
    DEFAULT_CHARSET, DIB_RGB_COLORS, HBITMAP, HBRUSH, HDC, HFONT, HGDIOBJ, LOGFONTW, SRCCOPY, TEXTMETRICW, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows_sys::Win32::UI::Controls::{
    CloseThemeData, DrawThemeTextEx, OpenThemeData, SetWindowTheme, DTTOPTS, DTT_COMPOSITED, DTT_TEXTCOLOR, MARGINS,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DrawIconEx, EnumChildWindows, GetClassNameW, GetSystemMenu, GetWindowLongW, SetLayeredWindowAttributes, SetWindowLongW, SetWindowPos,
    DI_NORMAL, GWL_EXSTYLE, GWL_STYLE, HICON, LWA_ALPHA, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    WS_EX_LAYERED, WS_SYSMENU,
};

pub const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}

// Dialog colors (dark mode only; light dialogs are stock Windows).
pub const EDIT_BG: COLORREF = rgb(39, 39, 39);
pub const EDIT_FG: COLORREF = rgb(230, 230, 230);
pub const CHROME_BG: COLORREF = rgb(32, 32, 32);
pub const CHROME_FG: COLORREF = rgb(225, 225, 225);
pub const CONTROL_BG: COLORREF = rgb(45, 45, 45);

/// Window chrome colors, sampled from Windows 11 Notepad.
pub struct Palette {
    /// Tab strip / title bar.
    pub strip: COLORREF,
    /// Active tab, menu bar and status bar.
    pub surface: COLORREF,
    /// Seams between the bars and the editor.
    pub line: COLORREF,
    /// Status bar separators and the lines between inactive tabs.
    pub separator: COLORREF,
    pub text: COLORREF,
    pub text_secondary: COLORREF,
    pub text_inactive: COLORREF,
    /// Menu-bar item and tab-close hover.
    pub hover: COLORREF,
    pub pressed: COLORREF,
    pub tab_hover: COLORREF,
    pub caption_hover: COLORREF,
    pub caption_pressed: COLORREF,
    pub close_hover: COLORREF,
    pub close_pressed: COLORREF,
    pub close_text: COLORREF,
    /// Subtle accent color for update notification dots.
    pub accent: COLORREF,
}

const DARK_PALETTE: Palette = Palette {
    strip: rgb(12, 12, 12),
    surface: rgb(31, 31, 31),
    line: rgb(28, 28, 28),
    separator: rgb(50, 50, 50),
    text: rgb(242, 242, 242),
    text_secondary: rgb(206, 206, 206),
    text_inactive: rgb(120, 120, 120),
    hover: rgb(45, 45, 45),
    pressed: rgb(40, 40, 40),
    tab_hover: rgb(30, 30, 30),
    caption_hover: rgb(40, 40, 40),
    caption_pressed: rgb(34, 34, 34),
    close_hover: rgb(196, 43, 28),
    close_pressed: rgb(200, 60, 49),
    close_text: rgb(255, 255, 255),
    accent: rgb(96, 205, 255),
};

const LIGHT_PALETTE: Palette = Palette {
    strip: rgb(238, 238, 238),
    surface: rgb(249, 249, 249),
    line: rgb(229, 229, 229),
    separator: rgb(210, 210, 210),
    text: rgb(26, 26, 26),
    text_secondary: rgb(80, 80, 80),
    text_inactive: rgb(150, 150, 150),
    hover: rgb(234, 234, 234),
    pressed: rgb(237, 237, 237),
    tab_hover: rgb(230, 230, 230),
    caption_hover: rgb(226, 226, 226),
    caption_pressed: rgb(231, 231, 231),
    close_hover: rgb(196, 43, 28),
    close_pressed: rgb(200, 60, 49),
    close_text: rgb(255, 255, 255),
    accent: rgb(0, 103, 192),
};

static DARK: AtomicBool = AtomicBool::new(true);
static BACKDROP: AtomicU8 = AtomicU8::new(0);
/// Bumped by `set_app_dark` so cached `GlassSurface` theme handles are
/// rebuilt after a light/dark flip instead of drawing with a stale theme.
static THEME_EPOCH: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn theme_epoch() -> u32 {
    THEME_EPOCH.load(Ordering::Relaxed)
}

pub fn is_dark() -> bool {
    DARK.load(Ordering::Relaxed)
}

pub fn backdrop() -> crate::settings::Backdrop {
    crate::settings::Backdrop::from_dword(BACKDROP.load(Ordering::Relaxed) as i32)
}

/// True when a Windows 11 DWM backdrop (Mica or Acrylic) is currently active.
pub fn has_backdrop() -> bool {
    backdrop() != crate::settings::Backdrop::None
}

pub fn palette() -> &'static Palette {
    if is_dark() {
        &DARK_PALETTE
    } else {
        &LIGHT_PALETTE
    }
}

/// The fill of a text box drawn on the pane surface (the folder pane's filter box).
pub fn field_color() -> COLORREF {
    if is_dark() { CONTROL_BG } else { rgb(255, 255, 255) }
}

/// The editor's syntax colors, indexed by the roles of syntax.rs (0 is the
/// plain text), and the editor background. The values are the GitHub roles that
/// the Markdown preview uses for code (preview.rs), so a .json tab and a json
/// code block look the same. All pass WCAG AA on their background.
/// Order: plain, key, string, constant, comment, keyword, entity, variable.
pub fn syntax_colors() -> (COLORREF, [COLORREF; 8]) {
    if is_dark() {
        let roles = [rgb(0x7e, 0xe7, 0x87), rgb(0xa5, 0xd6, 0xff), rgb(0x79, 0xc0, 0xff), rgb(0x91, 0x98, 0xa1), rgb(0xff, 0x7b, 0x72), rgb(0xd2, 0xa8, 0xff), rgb(0xff, 0xa6, 0x57)];
        (EDIT_BG, [EDIT_FG, roles[0], roles[1], roles[2], roles[3], roles[4], roles[5], roles[6]])
    } else {
        use windows_sys::Win32::Graphics::Gdi::{GetSysColor, COLOR_WINDOW, COLOR_WINDOWTEXT};
        let (bg, fg) = unsafe { (GetSysColor(COLOR_WINDOW), GetSysColor(COLOR_WINDOWTEXT)) };
        let roles = [rgb(0x11, 0x63, 0x29), rgb(0x0a, 0x30, 0x69), rgb(0x05, 0x50, 0xae), rgb(0x59, 0x63, 0x6e), rgb(0xcf, 0x22, 0x2e), rgb(0x66, 0x39, 0xba), rgb(0x95, 0x38, 0x00)];
        (bg, [fg, roles[0], roles[1], roles[2], roles[3], roles[4], roles[5], roles[6]])
    }
}

/// How a match of Find shows in the editor: the fill, how much of it covers the text (of
/// 255), and the frame. Orange, so that no mark looks like the selection, which is blue. The
/// frame does the most: a stronger fill makes gray comments hard to read.
pub fn find_mark(dark: bool) -> (COLORREF, u8, COLORREF) {
    (rgb(234, 92, 0), 48, if dark { rgb(176, 98, 44) } else { rgb(214, 120, 60) })
}

/// Windows high contrast is on: the editor keeps the system's two colors.
pub fn high_contrast() -> bool {
    use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETHIGHCONTRAST};
    unsafe {
        let mut hc: HIGHCONTRASTW = std::mem::zeroed();
        hc.cbSize = std::mem::size_of::<HIGHCONTRASTW>() as u32;
        SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, &mut hc as *mut HIGHCONTRASTW as *mut _, 0) != 0 && hc.dwFlags & HCF_HIGHCONTRASTON != 0
    }
}

struct Brushes {
    edit: HBRUSH,
    chrome: HBRUSH,
    control: HBRUSH,
}

fn brushes() -> &'static Brushes {
    static B: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let p = *B.get_or_init(|| unsafe {
        Box::into_raw(Box::new(Brushes {
            edit: CreateSolidBrush(EDIT_BG),
            chrome: CreateSolidBrush(CHROME_BG),
            control: CreateSolidBrush(CONTROL_BG),
        })) as usize
    });
    unsafe { &*(p as *const Brushes) }
}

// ---------------------------------------------------------------- drawing

pub fn fill(hdc: HDC, rc: &RECT, color: COLORREF) {
    unsafe {
        SetDCBrushColor(hdc, color);
        FillRect(hdc, rc, GetStockObject(DC_BRUSH) as HBRUSH);
    }
}

/// Fill a rectangle opaquely even when a DWM full-frame backdrop (Mica) is active.
/// Plain GDI FillRect writes alpha = 0 into the 32-bit DWM backing surface, which
/// would make parent-painted splitters transparent under MARGINS { -1, -1, -1, -1 }.
pub fn fill_opaque(hdc: HDC, rc: &RECT, color: COLORREF) {
    if !has_backdrop() {
        fill(hdc, rc, color);
        return;
    }
    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;
    // Reusable scratch surface: splitters repaint on every drag mouse-move,
    // so allocating a DIB + theme handle per call churned GDI/theme objects.
    thread_local! {
        static SCRATCH_GLASS: std::cell::RefCell<GlassCache> = const { std::cell::RefCell::new(GlassCache::empty()) };
    }
    let done = SCRATCH_GLASS.with(|s| {
        let mut cache = s.borrow_mut();
        match cache.acquire(hdc, w, h) {
            Some(glass) => {
                glass.fill_alpha(&RECT { left: 0, top: 0, right: w, bottom: h }, color, 255);
                glass.blit_to(hdc, rc.left, rc.top);
                true
            }
            None => false,
        }
    });
    if !done {
        fill(hdc, rc, color);
    }
}

/// Draw into a 32-bit memory bitmap of `rc`'s size, then copy it to `hdc` at
/// `rc` with every pixel opaque. GDI writes alpha 0, which a DWM backdrop
/// (Mica, Acrylic) shows as a hole; this keeps parent-painted parts solid.
/// `draw` gets the memory DC and the local rectangle (0, 0, w, h).
pub fn paint_opaque(hdc: HDC, rc: &RECT, draw: impl FnOnce(HDC, RECT)) {
    let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
    if w <= 0 || h <= 0 {
        return;
    }
    unsafe {
        let mem = CreateCompatibleDC(hdc);
        if mem.is_null() {
            return;
        }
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
            return;
        }
        let old = SelectObject(mem, bmp as HGDIOBJ);
        SetBkMode(mem, TRANSPARENT as i32);
        draw(mem, RECT { left: 0, top: 0, right: w, bottom: h });
        GdiFlush();
        for px in std::slice::from_raw_parts_mut(bits as *mut u32, (w * h) as usize) {
            *px |= 0xFF00_0000;
        }
        BitBlt(hdc, rc.left, rc.top, w, h, mem, 0, 0, SRCCOPY);
        SelectObject(mem, old);
        DeleteObject(bmp as HGDIOBJ);
        DeleteDC(mem);
    }
}

pub fn mix(bg: COLORREF, fg: COLORREF, t: f32) -> COLORREF {
    let ch = |shift: u32| {
        let (b, f) = ((bg >> shift) & 0xFF, (fg >> shift) & 0xFF);
        ((b as f32 + (f as f32 - b as f32) * t).round() as u32) << shift
    };
    ch(0) | ch(8) | ch(16)
}

/// One pixel of a disc edge, antialiased with 4x4 supersampling against a solid `bg`.
#[allow(clippy::too_many_arguments)]
unsafe fn disc_pixel(hdc: HDC, px: i32, py: i32, cx: f32, cy: f32, r: f32, fg: COLORREF, bg: COLORREF) {
    let mut n = 0;
    for sy in 0..4 {
        for sx in 0..4 {
            let dx = px as f32 + (sx as f32 + 0.5) / 4.0 - cx;
            let dy = py as f32 + (sy as f32 + 0.5) / 4.0 - cy;
            if dx * dx + dy * dy <= r * r {
                n += 1;
            }
        }
    }
    SetPixelV(hdc, px, py, mix(bg, fg, n as f32 / 16.0));
}

/// Fill a rectangle with rounded corners (all four, or the top two only).
/// GDI has no antialiasing, so the corners are blended by hand; that needs the
/// solid color behind them.
pub fn round_rect(hdc: HDC, rc: RECT, radius: i32, top_only: bool, fg: COLORREF, bg: COLORREF) {
    fill(hdc, &rc, fg);
    let r = radius.min((rc.right - rc.left) / 2).min((rc.bottom - rc.top) / 2);
    if r <= 0 {
        return;
    }
    let corners: [(i32, i32); 4] = [
        (rc.left, rc.top),
        (rc.right - r, rc.top),
        (rc.left, rc.bottom - r),
        (rc.right - r, rc.bottom - r),
    ];
    let corners = if top_only { &corners[..2] } else { &corners[..] };
    for (x0, y0) in corners.iter().copied() {
        // Circle center: the corner square's inner vertex.
        let cx = if x0 == rc.left { rc.left + r } else { rc.right - r } as f32;
        let cy = if y0 == rc.top { rc.top + r } else { rc.bottom - r } as f32;
        for py in y0..y0 + r {
            for px in x0..x0 + r {
                unsafe { disc_pixel(hdc, px, py, cx, cy, r as f32, fg, bg) };
            }
        }
    }
}

pub fn circle(hdc: HDC, cx: f32, cy: f32, r: f32, fg: COLORREF, bg: COLORREF) {
    for py in (cy - r).floor() as i32..(cy + r).ceil() as i32 {
        for px in (cx - r).floor() as i32..(cx + r).ceil() as i32 {
            unsafe { disc_pixel(hdc, px, py, cx, cy, r, fg, bg) };
        }
    }
}

/// 32-bit premultiplied BGRA bitmap of a centered antialiased dot, for native
/// menu items (MIIM_BITMAP). Caller owns the returned HBITMAP (DeleteObject).
pub fn dot_bitmap(size: i32, radius: f32, color: COLORREF) -> HBITMAP {
    if size <= 0 || radius <= 0.0 {
        return std::ptr::null_mut();
    }
    unsafe {
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let hbmp = CreateDIBSection(std::ptr::null_mut(), &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if hbmp.is_null() || bits.is_null() {
            if !hbmp.is_null() {
                DeleteObject(hbmp);
            }
            return std::ptr::null_mut();
        }
        let pixels = std::slice::from_raw_parts_mut(bits as *mut u32, (size * size) as usize);
        let r_ch = color & 0xFF;
        let g_ch = (color >> 8) & 0xFF;
        let b_ch = (color >> 16) & 0xFF;
        let c = size as f32 / 2.0;
        let r2 = radius * radius;
        for py in 0..size {
            for px in 0..size {
                let mut n = 0u32;
                for sy in 0..4 {
                    for sx in 0..4 {
                        let dx = px as f32 + (sx as f32 + 0.5) / 4.0 - c;
                        let dy = py as f32 + (sy as f32 + 0.5) / 4.0 - c;
                        if dx * dx + dy * dy <= r2 {
                            n += 1;
                        }
                    }
                }
                let a = (n * 255 + 8) / 16;
                let bp = (b_ch * a + 127) / 255;
                let gp = (g_ch * a + 127) / 255;
                let rp = (r_ch * a + 127) / 255;
                pixels[(py * size + px) as usize] = bp | (gp << 8) | (rp << 16) | (a << 24);
            }
        }
        hbmp
    }
}

// ---------------------------------------------------------------- fonts

fn font_exists(face: &str) -> bool {
    unsafe extern "system" fn found(_: *const LOGFONTW, _: *const TEXTMETRICW, _: u32, l: LPARAM) -> i32 {
        *(l as *mut bool) = true;
        0
    }
    let mut lf: LOGFONTW = unsafe { std::mem::zeroed() };
    lf.lfCharSet = DEFAULT_CHARSET;
    for (d, s) in lf.lfFaceName.iter_mut().zip(face.encode_utf16().take(31)) {
        *d = s;
    }
    let mut hit = false;
    unsafe {
        let hdc = GetDC(std::ptr::null_mut());
        EnumFontFamiliesExW(hdc, &lf, Some(found), &mut hit as *mut bool as LPARAM, 0);
        ReleaseDC(std::ptr::null_mut(), hdc);
    }
    hit
}

/// The font of Japanese texts. With Segoe UI, GDI takes the kanji from the font of
/// another language, with other shapes.
fn japanese_face() -> Option<&'static str> {
    static F: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let japanese = crate::i18n::current_lang() == crate::i18n::Lang::Ja;
    (japanese && *F.get_or_init(|| font_exists("Yu Gothic UI"))).then_some("Yu Gothic UI")
}

/// The font of dialog templates, lists and tables, in the UI language.
pub fn dialog_face() -> &'static str {
    japanese_face().unwrap_or("Segoe UI")
}

/// The font of the UI language: for Japanese its own, else Windows 11's UI font
/// when present, else Windows 10's.
pub fn ui_face() -> &'static str {
    static F: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    if let Some(f) = japanese_face() {
        return f;
    }
    F.get_or_init(|| if font_exists("Segoe UI Variable Text") { "Segoe UI Variable Text" } else { "Segoe UI" })
}

/// Icon font for caption buttons and the like: Windows 11's, else Windows 10's.
pub fn glyph_face() -> &'static str {
    static F: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    F.get_or_init(|| if font_exists("Segoe Fluent Icons") { "Segoe Fluent Icons" } else { "Segoe MDL2 Assets" })
}

/// A font `px` pixels tall at 96 DPI, scaled to `dpi`.
pub fn font(face: &str, px: i32, dpi: u32) -> HFONT {
    font_weight(face, px, dpi, 400)
}

pub fn font_weight(face: &str, px: i32, dpi: u32, weight: i32) -> HFONT {
    let mut lf: LOGFONTW = unsafe { std::mem::zeroed() };
    lf.lfHeight = -muldiv(px, dpi as i32, 96);
    lf.lfWeight = weight;
    lf.lfCharSet = DEFAULT_CHARSET;
    lf.lfQuality = CLEARTYPE_QUALITY;
    for (d, s) in lf.lfFaceName.iter_mut().zip(face.encode_utf16().take(31)) {
        *d = s;
    }
    unsafe { CreateFontIndirectW(&lf) }
}

// ---------------------------------------------------------------- app mode

// uxtheme ordinals (stable since Windows 10 1903).
type SetPreferredAppMode = unsafe extern "system" fn(i32) -> i32; // #135
type AllowDarkModeForWindow = unsafe extern "system" fn(HWND, i32) -> i32; // #133
type FlushMenuThemes = unsafe extern "system" fn(); // #136
type RefreshImmersiveColorPolicyState = unsafe extern "system" fn(); // #104

struct UxTheme {
    set_app_mode: Option<SetPreferredAppMode>,
    allow_window: Option<AllowDarkModeForWindow>,
    flush_menus: Option<FlushMenuThemes>,
    refresh_policy: Option<RefreshImmersiveColorPolicyState>,
}

fn uxtheme() -> &'static UxTheme {
    static U: std::sync::OnceLock<UxTheme> = std::sync::OnceLock::new();
    U.get_or_init(|| unsafe {
        let name = wide("uxtheme.dll");
        let lib = LoadLibraryExW(name.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        let ord = |n: usize| if lib.is_null() { None } else { GetProcAddress(lib, n as *const u8) };
        UxTheme {
            set_app_mode: ord(135).map(|f| std::mem::transmute(f)),
            allow_window: ord(133).map(|f| std::mem::transmute(f)),
            flush_menus: ord(136).map(|f| std::mem::transmute(f)),
            refresh_policy: ord(104).map(|f| std::mem::transmute(f)),
        }
    })
}

/// Process-wide mode: popup menus, context menus and scrollbars follow this.
pub fn set_app_dark(dark: bool) {
    THEME_EPOCH.fetch_add(1, Ordering::Relaxed);
    DARK.store(dark, Ordering::Relaxed);
    let u = uxtheme();
    unsafe {
        if let Some(f) = u.set_app_mode {
            f(if dark { 2 } else { 3 }); // ForceDark / ForceLight
        }
        if let Some(f) = u.refresh_policy {
            f();
        }
        if let Some(f) = u.flush_menus {
            f();
        }
    }
}

/// Title bar (dialogs) / window border (main window) + per-window opt-in.
pub fn apply_window(hwnd: HWND) {
    let dark = is_dark();
    unsafe {
        if let Some(f) = uxtheme().allow_window {
            f(hwnd, dark as i32);
        }
        let v: i32 = dark as i32;
        DwmSetWindowAttribute(hwnd, 20, (&v as *const i32).cast(), 4); // DWMWA_USE_IMMERSIVE_DARK_MODE
    }
}

/// 32-bit premultiplied BGRA DIB surface for DWM glass painting (Mica / Acrylic).
/// Pixels left at 0x00000000 let the DWM system backdrop show through; text and
/// glyphs are drawn with DrawThemeTextEx(DTT_COMPOSITED) so alpha is preserved.
pub struct GlassSurface {
    mem: HDC,
    bmp: HBITMAP,
    old_bmp: HGDIOBJ,
    bits: *mut u32,
    width: i32,
    height: i32,
    theme: isize,
}

#[inline]
fn premul_bgra(color: COLORREF, alpha: u8) -> u32 {
    let a = alpha as u32;
    if a == 0 {
        return 0;
    }
    let r = color & 0xFF;
    let g = (color >> 8) & 0xFF;
    let b = (color >> 16) & 0xFF;
    let pr = (r * a + 127) / 255;
    let pg = (g * a + 127) / 255;
    let pb = (b * a + 127) / 255;
    (a << 24) | (pr << 16) | (pg << 8) | pb
}

#[inline]
fn blend_over(dst: u32, src: u32) -> u32 {
    let sa = src >> 24;
    if sa == 0 {
        return dst;
    }
    if sa == 255 || dst == 0 {
        return src;
    }
    let inv = 255 - sa;
    let da = (dst >> 24) & 0xFF;
    let dr = (dst >> 16) & 0xFF;
    let dg = (dst >> 8) & 0xFF;
    let db = dst & 0xFF;
    let sr = (src >> 16) & 0xFF;
    let sg = (src >> 8) & 0xFF;
    let sb = src & 0xFF;
    let oa = (sa + (da * inv + 127) / 255).min(255);
    let or = (sr + (dr * inv + 127) / 255).min(255);
    let og = (sg + (dg * inv + 127) / 255).min(255);
    let ob = (sb + (db * inv + 127) / 255).min(255);
    (oa << 24) | (or << 16) | (og << 8) | ob
}

impl GlassSurface {
    /// Zero every pixel (transparent 0). Acquire-from-cache calls this before
    /// each frame so no stale hover/text pixels can ghost through.
    pub fn clear(&mut self) {
        unsafe { std::ptr::write_bytes(self.bits, 0, (self.width as usize) * (self.height as usize)) }
    }

    #[cfg(test)]
    pub fn width(&self) -> i32 {
        self.width
    }

    #[cfg(test)]
    pub fn height(&self) -> i32 {
        self.height
    }

    #[cfg(test)]
    pub(crate) fn mem_dc(&self) -> HDC {
        self.mem
    }

    #[cfg(test)]
    pub(crate) fn bmp_handle(&self) -> HBITMAP {
        self.bmp
    }

    #[cfg(test)]
    pub(crate) fn theme_handle(&self) -> isize {
        self.theme
    }

    pub fn new(hdc: HDC, width: i32, height: i32) -> Option<Self> {
        if width <= 0 || height <= 0 {
            return None;
        }
        unsafe {
            let mem = CreateCompatibleDC(hdc);
            if mem.is_null() {
                return None;
            }
            let mut bi: BITMAPINFO = std::mem::zeroed();
            bi.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(mem, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            if bmp.is_null() || bits.is_null() {
                // Free the DIB too: on this path it may exist with bits null.
                if !bmp.is_null() {
                    DeleteObject(bmp);
                }
                DeleteDC(mem);
                return None;
            }
            let old_bmp = SelectObject(mem, bmp);
            std::ptr::write_bytes(bits as *mut u32, 0, (width as usize) * (height as usize));
            SetBkMode(mem, TRANSPARENT as i32);
            let cls = wide("Window");
            let theme = OpenThemeData(std::ptr::null_mut(), cls.as_ptr());
            Some(Self { mem, bmp, old_bmp, bits: bits as *mut u32, width, height, theme })
        }
    }

    #[inline]
    fn pixels_mut(&mut self) -> &mut [u32] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, (self.width as usize) * (self.height as usize)) }
    }

    #[cfg(test)]
    pub fn pixels(&self) -> &[u32] {
        unsafe { std::slice::from_raw_parts(self.bits, (self.width as usize) * (self.height as usize)) }
    }

    pub fn fill_alpha(&mut self, rc: &RECT, color: COLORREF, alpha: u8) {
        if alpha == 0 {
            return;
        }
        let x0 = rc.left.max(0).min(self.width);
        let x1 = rc.right.max(0).min(self.width);
        let y0 = rc.top.max(0).min(self.height);
        let y1 = rc.bottom.max(0).min(self.height);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let src = premul_bgra(color, alpha);
        let w = self.width as usize;
        let px = self.pixels_mut();
        for y in y0..y1 {
            let row = (y as usize) * w;
            for x in x0..x1 {
                let idx = row + x as usize;
                px[idx] = blend_over(px[idx], src);
            }
        }
    }

    pub fn round_rect_alpha(&mut self, rc: RECT, radius: i32, top_only: bool, color: COLORREF, alpha: u8) {
        if alpha == 0 {
            return;
        }
        let r = radius.min((rc.right - rc.left) / 2).min((rc.bottom - rc.top) / 2).max(0);
        if r == 0 {
            self.fill_alpha(&rc, color, alpha);
            return;
        }
        let x0 = rc.left.max(0).min(self.width);
        let x1 = rc.right.max(0).min(self.width);
        let y0 = rc.top.max(0).min(self.height);
        let y1 = rc.bottom.max(0).min(self.height);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let w = self.width as usize;
        let px = self.pixels_mut();
        let rf = r as f32;
        let r2 = rf * rf;
        let full = premul_bgra(color, alpha);
        for y in y0..y1 {
            let in_top = y < rc.top + r;
            let in_bot = !top_only && y >= rc.bottom - r;
            let row = (y as usize) * w;
            for x in x0..x1 {
                let in_left = x < rc.left + r;
                let in_right = x >= rc.right - r;
                let corner = if (in_top || in_bot) && (in_left || in_right) {
                    let cx = if in_left { rc.left + r } else { rc.right - r } as f32;
                    let cy = if in_top { rc.top + r } else { rc.bottom - r } as f32;
                    Some((cx, cy))
                } else {
                    None
                };
                let idx = row + x as usize;
                if let Some((cx, cy)) = corner {
                    let mut n = 0u32;
                    for sy in 0..4 {
                        for sx in 0..4 {
                            let dx = x as f32 + (sx as f32 + 0.5) / 4.0 - cx;
                            let dy = y as f32 + (sy as f32 + 0.5) / 4.0 - cy;
                            if dx * dx + dy * dy <= r2 {
                                n += 1;
                            }
                        }
                    }
                    if n > 0 {
                        let a = ((alpha as u32 * n + 8) / 16).min(255) as u8;
                        px[idx] = blend_over(px[idx], premul_bgra(color, a));
                    }
                } else {
                    px[idx] = blend_over(px[idx], full);
                }
            }
        }
    }

    pub fn circle_alpha(&mut self, cx: f32, cy: f32, r: f32, color: COLORREF, alpha: u8) {
        if alpha == 0 || r <= 0.0 {
            return;
        }
        let x0 = ((cx - r).floor() as i32).max(0).min(self.width);
        let x1 = ((cx + r).ceil() as i32).max(0).min(self.width);
        let y0 = ((cy - r).floor() as i32).max(0).min(self.height);
        let y1 = ((cy + r).ceil() as i32).max(0).min(self.height);
        let w = self.width as usize;
        let r2 = r * r;
        let px = self.pixels_mut();
        for y in y0..y1 {
            let row = (y as usize) * w;
            for x in x0..x1 {
                let mut n = 0u32;
                for sy in 0..4 {
                    for sx in 0..4 {
                        let dx = x as f32 + (sx as f32 + 0.5) / 4.0 - cx;
                        let dy = y as f32 + (sy as f32 + 0.5) / 4.0 - cy;
                        if dx * dx + dy * dy <= r2 {
                            n += 1;
                        }
                    }
                }
                if n > 0 {
                    let a = ((alpha as u32 * n + 8) / 16).min(255) as u8;
                    let idx = row + x as usize;
                    px[idx] = blend_over(px[idx], premul_bgra(color, a));
                }
            }
        }
    }

    pub fn draw_text(&mut self, font: HFONT, text: &[u16], rc: &RECT, color: COLORREF, flags: u32) {
        if text.is_empty() {
            return;
        }
        unsafe {
            let old = SelectObject(self.mem, font);
            let mut r = *rc;
            if self.theme != 0 {
                let mut opts: DTTOPTS = std::mem::zeroed();
                opts.dwSize = std::mem::size_of::<DTTOPTS>() as u32;
                opts.dwFlags = DTT_COMPOSITED | DTT_TEXTCOLOR;
                opts.crText = color;
                DrawThemeTextEx(self.theme, self.mem, 0, 0, text.as_ptr(), text.len() as i32, flags, &mut r, &opts);
            } else {
                SetTextColor(self.mem, color);
                DrawTextW(self.mem, text.as_ptr(), text.len() as i32, &mut r, flags);
            }
            SelectObject(self.mem, old);
            GdiFlush();
        }
    }

    pub fn draw_icon(&mut self, x: i32, y: i32, icon: HICON, size: i32) {
        unsafe {
            DrawIconEx(self.mem, x, y, icon, size, size, 0, std::ptr::null_mut(), DI_NORMAL);
            GdiFlush();
        }
    }

    pub fn blit_to(&self, hdc: HDC, dst_x: i32, dst_y: i32) {
        unsafe {
            BitBlt(hdc, dst_x, dst_y, self.width, self.height, self.mem, 0, 0, SRCCOPY);
        }
    }
}

impl Drop for GlassSurface {
    fn drop(&mut self) {
        unsafe {
            if self.theme != 0 {
                CloseThemeData(self.theme);
            }
            SelectObject(self.mem, self.old_bmp);
            DeleteObject(self.bmp);
            DeleteDC(self.mem);
        }
    }
}

/// Reusable `GlassSurface` cache. Reuses the DIB + memory DC + theme handle
/// across paints at the same size; rebuilds only on size change or when the
/// theme epoch changed (light/dark flip). `acquire` fully clears pixels
/// (transparent 0) before returning the surface, so a reused frame can never
/// inherit alpha/text from the previous paint. The held surface is released
/// by `Drop` (or explicit `release`) — no handle survives the cache.
pub struct GlassCache {
    surface: Option<GlassSurface>,
    epoch: u32,
}

impl GlassCache {
    pub const fn empty() -> Self {
        Self { surface: None, epoch: 0 }
    }

    /// Return a cleared surface sized `(width, height)`, reusing the cached
    /// DC/DIB/theme handle when size and theme epoch still match.
    pub fn acquire(&mut self, hdc: HDC, width: i32, height: i32) -> Option<&mut GlassSurface> {
        let epoch = theme_epoch();
        let reuse = matches!(&self.surface, Some(s) if s.width == width && s.height == height) && self.epoch == epoch;
        if !reuse {
            self.surface = GlassSurface::new(hdc, width, height);
            self.epoch = epoch;
        }
        let s = self.surface.as_mut()?;
        s.clear();
        Some(s)
    }

    pub fn release(&mut self) {
        self.surface = None;
    }

    #[cfg(test)]
    pub(crate) fn bmp_handle(&self) -> Option<HBITMAP> {
        self.surface.as_ref().map(|s| s.bmp_handle())
    }

    #[cfg(test)]
    pub(crate) fn mem_dc(&self) -> Option<HDC> {
        self.surface.as_ref().map(|s| s.mem_dc())
    }

    #[cfg(test)]
    pub(crate) fn theme_handle(&self) -> Option<isize> {
        self.surface.as_ref().map(|s| s.theme_handle())
    }
}

/// The DWM frame area of a backdrop: only the chrome strips at the top and the
/// bottom, never the client area between them. Inside the extended frame DWM
/// adds the backdrop to each GDI pixel (GDI writes alpha 0), so the Edit, tree,
/// gutter and preview controls became washed out: in Light + Mica the text
/// summed to near white (white on white). v0.21.0 and v0.22.0 extended Mica
/// over the whole window (-1).
fn backdrop_margins(backdrop: crate::settings::Backdrop, top: i32, bottom: i32) -> MARGINS {
    match backdrop {
        crate::settings::Backdrop::None => MARGINS { cxLeftWidth: 0, cxRightWidth: 0, cyTopHeight: 0, cyBottomHeight: 0 },
        crate::settings::Backdrop::Mica | crate::settings::Backdrop::Acrylic => {
            MARGINS { cxLeftWidth: 0, cxRightWidth: 0, cyTopHeight: top.max(0), cyBottomHeight: bottom.max(0) }
        }
    }
}

/// Apply Windows 11 system backdrop (None / Mica / Acrylic) via DWMWA_SYSTEMBACKDROP_TYPE
/// and DwmExtendFrameIntoClientArea across the top chrome and bottom status bar margins.
/// Resets frame margins cleanly when Backdrop::None is selected, and gracefully falls back
/// on Windows 10 where attribute 38 is unsupported.
pub fn apply_backdrop(hwnd: HWND, backdrop: crate::settings::Backdrop, top: i32, bottom: i32) -> bool {
    const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
    const DWMSBT_NONE: i32 = 1;
    const DWMSBT_MAINWINDOW: i32 = 2;
    const DWMSBT_TRANSIENTWINDOW: i32 = 3;
    let val = match backdrop {
        crate::settings::Backdrop::None => DWMSBT_NONE,
        crate::settings::Backdrop::Mica => DWMSBT_MAINWINDOW,
        crate::settings::Backdrop::Acrylic => DWMSBT_TRANSIENTWINDOW,
    };
    let margins = backdrop_margins(backdrop, top, bottom);
    unsafe {
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
        let ok = DwmSetWindowAttribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, (&val as *const i32).cast(), 4) == 0;
        if ok {
            BACKDROP.store(backdrop as u8, Ordering::Relaxed);
        } else if backdrop != crate::settings::Backdrop::None {
            // Unsupported OS (e.g. Windows 10): reset margins so classic opaque rendering stays intact.
            let zero = MARGINS { cxLeftWidth: 0, cxRightWidth: 0, cyTopHeight: 0, cyBottomHeight: 0 };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &zero);
            BACKDROP.store(0, Ordering::Relaxed);
        } else {
            BACKDROP.store(0, Ordering::Relaxed);
        }
        set_windows_buttons(hwnd, !has_backdrop());
        ok
    }
}

/// Let Windows draw its own caption buttons, or not. In the extended frame of a
/// backdrop DWM draws its minimize, maximize and close buttons, and the tab strip
/// over them is see-through: they showed beside ours (issue #149). DWM draws them
/// only for a window with WS_SYSMENU. The styles for snapping (WS_THICKFRAME,
/// WS_MAXIMIZEBOX) stay. Without WS_SYSMENU, Windows does not open the system
/// menu, so `app::system_menu` does.
fn set_windows_buttons(hwnd: HWND, on: bool) {
    unsafe {
        let old = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let new = if on { old | WS_SYSMENU } else { old & !WS_SYSMENU };
        if new != old {
            // Windows makes the menu at the first call, and only while the style is on.
            GetSystemMenu(hwnd, 0);
            SetWindowLongW(hwnd, GWL_STYLE, new as i32);
            SetWindowPos(hwnd, std::ptr::null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
        }
    }
}

/// Apply window opacity (70..=100%). At 100%, removes WS_EX_LAYERED so
/// classic rendering and high-refresh repaint performance remain untouched.
pub fn apply_opacity(hwnd: HWND, opacity: i32) {
    let pct = crate::settings::clamp_opacity(opacity);
    unsafe {
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if pct >= crate::settings::OPACITY_MAX {
            if (ex & WS_EX_LAYERED) != 0 {
                SetWindowLongW(hwnd, GWL_EXSTYLE, (ex & !WS_EX_LAYERED) as i32);
            }
        } else {
            if (ex & WS_EX_LAYERED) == 0 {
                SetWindowLongW(hwnd, GWL_EXSTYLE, (ex | WS_EX_LAYERED) as i32);
            }
            SetLayeredWindowAttributes(hwnd, 0, crate::settings::opacity_to_alpha(pct), LWA_ALPHA);
        }
    }
}

/// Dark scrollbars etc. on a child control.
pub fn apply_control(hwnd: HWND, dark_theme: &str) {
    unsafe {
        if let Some(f) = uxtheme().allow_window {
            f(hwnd, is_dark() as i32);
        }
        let t = wide(if is_dark() { dark_theme } else { "Explorer" });
        SetWindowTheme(hwnd, t.as_ptr(), std::ptr::null());
    }
}

/// WM_CTLCOLOREDIT answer for the editor in dark mode; None in light mode (use DefWindowProc).
pub fn edit_color(hdc: HDC) -> Option<isize> {
    if !is_dark() {
        return None;
    }
    unsafe {
        SetTextColor(hdc, EDIT_FG);
        SetBkColor(hdc, EDIT_BG);
    }
    Some(brushes().edit as isize)
}

/// Dialog controls: edits/combos get the control background, everything else chrome.
pub fn dialog_ctlcolor(msg: u32, hdc: HDC) -> Option<isize> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{WM_CTLCOLOREDIT, WM_CTLCOLORLISTBOX};
    if !is_dark() {
        return None;
    }
    unsafe {
        SetTextColor(hdc, CHROME_FG);
        if msg == WM_CTLCOLOREDIT || msg == WM_CTLCOLORLISTBOX {
            SetBkColor(hdc, CONTROL_BG);
            Some(brushes().control as isize)
        } else {
            SetBkColor(hdc, CHROME_BG);
            Some(brushes().chrome as isize)
        }
    }
}

/// Theme every child of a dialog by its window class.
pub fn apply_dialog(hwnd: HWND) {
    apply_window(hwnd);
    unsafe extern "system" fn each(child: HWND, _: LPARAM) -> i32 {
        let mut cls = [0u16; 64];
        let n = GetClassNameW(child, cls.as_mut_ptr(), 64) as usize;
        let cls = String::from_utf16_lossy(&cls[..n]).to_ascii_lowercase();
        match cls.as_str() {
            "button" => apply_control(child, "DarkMode_Explorer"),
            "edit" | "combobox" | "comboboxex32" => apply_control(child, "DarkMode_CFD"),
            "listbox" | "scrollbar" | "syslistview32" => apply_control(child, "DarkMode_Explorer"),
            _ => {}
        }
        1
    }
    unsafe { EnumChildWindows(hwnd, Some(each), 0) };
}

/// Is this button a checkbox/radio? Their themed text ignores WM_CTLCOLOR, so our
/// own dialogs draw them caption-less with a separate label.
pub fn is_check_or_radio(hwnd: HWND) -> bool {
    let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) } as u32 & 0xF;
    matches!(style, 2 | 3 | 4 | 5 | 6 | 9)
}

/// For dialog procs: handle the color messages in one place.
pub fn dialog_color_msg(msg: u32, wparam: WPARAM) -> Option<isize> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        WM_CTLCOLORBTN, WM_CTLCOLORDLG, WM_CTLCOLOREDIT, WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC,
    };
    match msg {
        WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            dialog_ctlcolor(msg, wparam as HDC)
        }
        _ => None,
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Graphics::Gdi::{DeleteObject, GetObjectW, DIBSECTION};

    /// The mark of Find on both backgrounds: the frame stands out (WCAG asks for 3), the
    /// plain text stays very easy to read (7), and each syntax color readable.
    #[test]
    fn the_marks_of_find_are_seen_and_leave_the_text_readable() {
        fn light(c: COLORREF) -> f64 {
            let part = |shift: u32| {
                let v = f64::from(c >> shift & 255) / 255.0;
                if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * part(0) + 0.7152 * part(8) + 0.0722 * part(16)
        }
        let contrast = |a, b| (light(a).max(light(b)) + 0.05) / (light(a).min(light(b)) + 0.05);
        let _lock = theme_test_lock();
        let was = is_dark();
        for dark in [true, false] {
            DARK.store(dark, Ordering::Relaxed);
            let (bg, texts) = syntax_colors();
            let (fill, alpha, frame) = find_mark(dark);
            let over = |c| mix(c, fill, f32::from(alpha) / 255.0);
            assert!(contrast(frame, bg) >= 3.0, "dark {dark}: frame {}", contrast(frame, bg));
            assert!(contrast(over(bg), bg) >= 1.2, "dark {dark}: fill {}", contrast(over(bg), bg));
            for (k, &text) in texts.iter().enumerate() {
                let (got, least) = (contrast(over(text), over(bg)), if k == 0 { 7.0 } else { 3.5 });
                assert!(got >= least, "dark {dark}: color {k} has {got}");
            }
        }
        DARK.store(was, Ordering::Relaxed);
    }

    #[test]
    fn dot_bitmap_renders_centered_disc() {
        assert!(dot_bitmap(0, 3.0, DARK_PALETTE.accent).is_null());
        assert!(dot_bitmap(16, 0.0, DARK_PALETTE.accent).is_null());
        let hbmp = dot_bitmap(16, 3.0, DARK_PALETTE.accent);
        assert!(!hbmp.is_null());
        unsafe {
            let mut ds: DIBSECTION = std::mem::zeroed();
            let got = GetObjectW(hbmp, std::mem::size_of::<DIBSECTION>() as i32, (&mut ds as *mut DIBSECTION).cast());
            assert_eq!(got as usize, std::mem::size_of::<DIBSECTION>());
            assert_eq!(ds.dsBm.bmWidth, 16);
            assert_eq!(ds.dsBm.bmHeight, 16);
            let pixels = std::slice::from_raw_parts(ds.dsBm.bmBits as *const u32, 16 * 16);
            // Corner is fully transparent.
            assert_eq!(pixels[0], 0);
            // Center pixel is fully opaque with DARK_PALETTE.accent (rgb(96, 205, 255) -> BGRA 0xFF60CDFF).
            let center = pixels[8 * 16 + 8];
            assert_eq!(center, 0xFF60CDFF);
            DeleteObject(hbmp);
        }
    }

    #[test]
    fn glass_surface_blends_alpha_and_renders_crisp_text() {
        unsafe {
            let hdc = GetDC(std::ptr::null_mut());
            let mut glass = GlassSurface::new(hdc, 120, 40).expect("glass surface");
            // Starts completely transparent so DWM backdrop shows through.
            assert!(glass.pixels().iter().all(|&p| p == 0));
            // Translucent fill preserves exact alpha and premultiplied RGB.
            glass.fill_alpha(&RECT { left: 0, top: 20, right: 120, bottom: 40 }, rgb(31, 31, 31), 210);
            assert_eq!(glass.pixels()[0] >> 24, 0);
            assert_eq!(glass.pixels()[25 * 120 + 10] >> 24, 210);
            // DrawThemeTextEx on transparent strip produces non-zero alpha text pixels (never zeroed by GDI).
            let f = font("Segoe UI", 12, 96);
            let sample: Vec<u16> = "File".encode_utf16().collect();
            glass.draw_text(f, &sample, &RECT { left: 4, top: 0, right: 80, bottom: 20 }, DARK_PALETTE.text, 0x24);
            let top_strip = &glass.pixels()[..20 * 120];
            assert!(top_strip.iter().any(|&p| (p >> 24) > 128), "text drawn on glass must have non-zero alpha");
            DeleteObject(f);
            ReleaseDC(std::ptr::null_mut(), hdc);
        }
    }

    #[test]
    fn backdrops_extend_the_frame_only_under_the_chrome() {
        use crate::settings::Backdrop;
        for b in [Backdrop::Mica, Backdrop::Acrylic] {
            let m = backdrop_margins(b, 75, 32);
            assert_eq!((m.cxLeftWidth, m.cxRightWidth, m.cyTopHeight, m.cyBottomHeight), (0, 0, 75, 32), "{b:?}: -1 would wash out the editor");
        }
        let m = backdrop_margins(Backdrop::None, 75, 32);
        assert_eq!((m.cxLeftWidth, m.cxRightWidth, m.cyTopHeight, m.cyBottomHeight), (0, 0, 0, 0));
        assert_eq!(backdrop_margins(Backdrop::Mica, -1, -1).cyTopHeight, 0);
    }

    static THEME_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn theme_test_lock() -> std::sync::MutexGuard<'static, ()> {
        THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn glass_cache_reuses_handles_and_clears_pixels_between_frames() {
        let _guard = theme_test_lock();
        unsafe {
            let hdc = GetDC(std::ptr::null_mut());
            let mut cache = GlassCache::empty();
            let (mem1, bmp1, theme1) = {
                let g = cache.acquire(hdc, 120, 40).expect("glass cache acquire");
                assert!(g.pixels().iter().all(|&p| p == 0));
                g.fill_alpha(&RECT { left: 0, top: 0, right: 120, bottom: 40 }, rgb(31, 31, 31), 255);
                assert!(g.pixels().iter().all(|&p| p != 0));
                (cache.mem_dc().unwrap(), cache.bmp_handle().unwrap(), cache.theme_handle().unwrap())
            };
            // Same size: identical DC/DIB/theme handles, pixels fully cleared.
            {
                let g = cache.acquire(hdc, 120, 40).expect("glass cache reacquire");
                assert!(g.pixels().iter().all(|&p| p == 0), "reused surface must be cleared before paint");
            }
            assert_eq!(cache.mem_dc().unwrap(), mem1);
            assert_eq!(cache.bmp_handle().unwrap(), bmp1);
            assert_eq!(cache.theme_handle().unwrap(), theme1);
            // Resize: rebuild with a new DIB (same DC class handles may differ).
            let bmp2 = {
                let g = cache.acquire(hdc, 200, 50).expect("glass cache resize");
                assert_eq!((g.width(), g.height()), (200, 50));
                cache.bmp_handle().unwrap()
            };
            assert_ne!(bmp2, bmp1, "resize must rebuild the DIB section");
            // Release frees handles; reacquiring allocates anew.
            cache.release();
            assert!(cache.bmp_handle().is_none());
            assert!(cache.acquire(hdc, 200, 50).is_some());
            cache.release();
            ReleaseDC(std::ptr::null_mut(), hdc);
        }
    }

    #[test]
    fn glass_cache_rebuilds_on_theme_epoch_change() {
        let _guard = theme_test_lock();
        unsafe {
            let hdc = GetDC(std::ptr::null_mut());
            let mut cache = GlassCache::empty();
            let _ = cache.acquire(hdc, 64, 32).expect("acquire");
            let bmp1 = cache.bmp_handle().unwrap();
            THEME_EPOCH.fetch_add(1, Ordering::Relaxed);
            let _ = cache.acquire(hdc, 64, 32).expect("acquire after epoch bump");
            let bmp2 = cache.bmp_handle().unwrap();
            assert_ne!(bmp1, bmp2, "theme epoch bump must rebuild the cached surface");
            cache.release();
            ReleaseDC(std::ptr::null_mut(), hdc);
        }
    }
}
