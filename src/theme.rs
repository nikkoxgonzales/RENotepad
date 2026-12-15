//! Dark and light mode for a plain Win32 app. The window chrome (tab strip,
//! menu bar, status bar) is painted by hand from `palette()`. The rest is the
//! usual set of pieces: uxtheme's (undocumented, ordinal-only) app-mode calls
//! for popup menus and scrollbars, and WM_CTLCOLOR* for the edit and dialogs.

use crate::{muldiv, wide};
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::{
    CreateDIBSection, CreateFontIndirectW, CreateSolidBrush, EnumFontFamiliesExW, FillRect, GetDC, GetStockObject, ReleaseDC,
    SetBkColor, SetDCBrushColor, SetPixelV, SetTextColor, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CLEARTYPE_QUALITY,
    DC_BRUSH, DEFAULT_CHARSET, DIB_RGB_COLORS, HBITMAP, HBRUSH, HDC, HFONT, LOGFONTW, TEXTMETRICW,
};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows_sys::Win32::UI::Controls::SetWindowTheme;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, GetClassNameW, GetWindowLongW, SetLayeredWindowAttributes, SetWindowLongW, GWL_EXSTYLE, GWL_STYLE,
    LWA_ALPHA, WS_EX_LAYERED,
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

pub fn is_dark() -> bool {
    DARK.load(Ordering::Relaxed)
}

pub fn palette() -> &'static Palette {
    if is_dark() {
        &DARK_PALETTE
    } else {
        &LIGHT_PALETTE
    }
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
    let mut corners = vec![(rc.left, rc.top), (rc.right - r, rc.top)];
    if !top_only {
        corners.extend([(rc.left, rc.bottom - r), (rc.right - r, rc.bottom - r)]);
    }
    for (x0, y0) in corners {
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

/// Windows 11's UI font when present, else Windows 10's.
pub fn ui_face() -> &'static str {
    static F: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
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

/// Apply Windows 11 system backdrop (None / Mica / Acrylic) via DWMWA_SYSTEMBACKDROP_TYPE.
/// Gracefully no-ops on Windows 10 where attribute 38 is unsupported.
pub fn apply_backdrop(hwnd: HWND, backdrop: crate::settings::Backdrop) -> bool {
    const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
    const DWMSBT_NONE: i32 = 1;
    const DWMSBT_MAINWINDOW: i32 = 2;
    const DWMSBT_TRANSIENTWINDOW: i32 = 3;
    let val = match backdrop {
        crate::settings::Backdrop::None => DWMSBT_NONE,
        crate::settings::Backdrop::Mica => DWMSBT_MAINWINDOW,
        crate::settings::Backdrop::Acrylic => DWMSBT_TRANSIENTWINDOW,
    };
    unsafe { DwmSetWindowAttribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, (&val as *const i32).cast(), 4) == 0 }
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
}
