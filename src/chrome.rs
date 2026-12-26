//! Windows 11 style window chrome, painted by hand in the client area. The tab
//! strip doubles as the title bar (app icon, tabs, new-tab button, caption
//! buttons) and a flat menu bar sits under it. This file owns geometry and
//! pixels; app.rs owns what clicking does.

use crate::theme::{self, Palette};
use crate::{dialogs, muldiv, wide};
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, DrawIconEx, LoadImageW, DI_NORMAL, HICON, IMAGE_ICON, LR_DEFAULTCOLOR};

/// File, Edit, View, then the settings gear at the far right.
pub const MENU_COUNT: usize = 4;
pub const SETTINGS_MENU: usize = 3;
fn menu_labels() -> [&'static str; 3] {
    let s = crate::i18n::tr();
    [s.menu_file, s.menu_edit, s.menu_view]
}
/// In Arabic, "(F)" of a menu label goes to the left of the word, where it ends.
fn menu_reading() -> u32 {
    if crate::i18n::current_lang() == crate::i18n::Lang::Ar { DT_RTLREADING } else { 0 }
}

// Geometry at 96 DPI, measured from Windows 11 Notepad.
const STRIP_H: i32 = 42;
const TAB_TOP: i32 = 11;
const TAB_LEFT: i32 = 48;
const TAB_MAX_W: i32 = 240;
const TAB_MIN_W: i32 = 100;
const TAB_RADIUS: i32 = 8;
const TAB_PAD: i32 = 10;
const ICON: i32 = 16;
const ICON_X: i32 = 16;
const NEW_TAB_W: i32 = 40;
const TAB_LIST_W: i32 = 30;
/// Empty strip kept free for dragging the window, however many tabs are open.
const DRAG_MIN: i32 = 46;
const BUTTON_W: i32 = 46;
const BUTTON_H: i32 = 30;
const MENU_H: i32 = 32;
const MENU_X: i32 = 4;
const MENU_PAD: i32 = 11;
const MENU_GAP: i32 = 8;
const MENU_INSET: i32 = 4;

// Segoe Fluent Icons / Segoe MDL2 Assets code points.
const GLYPH_MIN: u16 = 0xE921;
const GLYPH_MAX: u16 = 0xE922;
const GLYPH_RESTORE: u16 = 0xE923;
const GLYPH_CLOSE: u16 = 0xE8BB;
const GLYPH_ADD: u16 = 0xE710;
const GLYPH_CHEVRON_DOWN: u16 = 0xE70D;
const GLYPH_SETTINGS: u16 = 0xE713;
const GLYPH_PLAY: u16 = 0xE768;
const GLYPH_EDIT: u16 = 0xE70F;
const GLYPH_OPEN_PANE: u16 = 0xE8A0;
const GLYPH_CLOSE_PANE: u16 = 0xE89F;
const GLYPH_LINE_NUMBERS: u16 = 0xE8FD;
/// Rename: a text field with a caret.
const GLYPH_AUTO_COMPLETE: u16 = 0xE8AC;
/// The return arrow: a line that goes on in the next row.
const GLYPH_WORD_WRAP: u16 = 0xE751;
const GLYPH_PIN: u16 = 0xE718;
/// PinnedFill: the active file is pinned.
const GLYPH_PINNED: u16 = 0xE841;
/// Unpin: hover on a pinned file shows what a click does.
const GLYPH_UNPIN: u16 = 0xE77A;

/// The glyph of the pin button: an outline pin when unpinned, a filled pin
/// when pinned, and the Unpin glyph while the pointer is on a pinned button.
fn pin_glyph(pinned: bool, hover: bool) -> u16 {
    match (pinned, hover) {
        (false, _) => GLYPH_PIN,
        (true, false) => GLYPH_PINNED,
        (true, true) => GLYPH_UNPIN,
    }
}
const GLYPH_CODE: u16 = 0xE943;
const GLYPH_IMAGE: u16 = 0xEB9F;
const GLYPH_TABLE: u16 = 0xF0E2;
const GLYPH_NEW_FILE: u16 = 0xE7C3;
const GLYPH_NEW_FOLDER: u16 = 0xE8F4;
const GLYPH_COLLAPSE_ALL: u16 = 0xE73F;
const GLYPH_MORE: u16 = 0xE712;
const GLYPH_SEARCH: u16 = 0xE721;
const GLYPH_FILTER: u16 = 0xE71C;
/// Sidebar header height at 96 DPI.
pub const PANE_HDR_H: i32 = 28;
/// Height of the filter row under the sidebar header at 96 DPI.
pub const PANE_FILTER_H: i32 = 36;
/// Height of the row above the filter box that switches between names and text, at 96 DPI.
const PANE_SWITCH_H: i32 = 28;

/// A part of the switch row of the folder pane.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PaneSwitch {
    /// The box looks for file names.
    Names,
    /// The box looks for text in the files.
    Text,
    /// Match case and Regex, in text mode only.
    Case,
    Regex,
}

/// What the switch row shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct SwitchLook {
    pub text: bool,
    pub case: bool,
    pub regex: bool,
    pub hover: Option<PaneSwitch>,
}

/// One paint code for both targets: the glass surface, and a GDI back buffer.
enum Canvas<'a> {
    Glass(&'a mut theme::GlassSurface),
    Gdi(HDC),
}

impl Canvas<'_> {
    fn fill(&mut self, r: &RECT, color: u32) {
        match self {
            Canvas::Glass(g) => g.fill_alpha(r, color, 255),
            Canvas::Gdi(dc) => theme::fill(*dc, r, color),
        }
    }
    fn round(&mut self, r: RECT, radius: i32, color: u32, under: u32) {
        match self {
            Canvas::Glass(g) => g.round_rect_alpha(r, radius, false, color, 255),
            Canvas::Gdi(dc) => theme::round_rect(*dc, r, radius, false, color, under),
        }
    }
    fn text(&mut self, font: HFONT, s: &str, r: &RECT, color: u32) {
        let flags = DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX;
        match self {
            Canvas::Glass(g) => glass_text(g, font, s, r, color, flags),
            Canvas::Gdi(dc) => text(*dc, font, s, r, color, flags),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PaneHeaderBtn {
    NewFile,
    NewFolder,
    CollapseAll,
    More,
}
/// The folder pane button at the left end of the menu bar.
const PANE_W: i32 = 36;
/// The mode toggle button (Markdown preview/edit or Image view/code/hex).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ModeButton {
    MarkdownPreview = 0,
    MarkdownEdit = 1,
    ViewCode = 2,
    ViewHex = 3,
    ViewImage = 4,
    ViewTable = 5,
    ViewRaw = 6,
}
fn preview_labels() -> [&'static str; 7] {
    preview_labels_in(crate::i18n::tr())
}
fn preview_labels_in(s: &crate::i18n::Strings) -> [&'static str; 7] {
    [
        s.btn_preview,
        s.btn_edit,
        s.btn_view_code,
        s.btn_view_hex,
        s.btn_view_image,
        s.btn_view_table,
        s.btn_view_raw,
    ]
}
const PREVIEW_PAD: i32 = 10;
const PREVIEW_GAP: i32 = 8;
fn default_btn_label() -> &'static str {
    crate::i18n::tr().btn_set_default
}
const DEFAULT_BTN_PAD: i32 = 10;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    Nothing,
    Caption,
    Tab(usize),
    TabClose(usize),
    NewTab,
    TabList,
    Menu(usize),
    Preview,
    AutoComplete,
    CommandSearch,
    WordWrap,
    LineNumbers,
    SplitView,
    Pin,
    DefaultApp,
    Pane,
    Min,
    Max,
    Close,
}

impl Hit {
    pub fn is_caption_button(self) -> bool {
        matches!(self, Hit::Min | Hit::Max | Hit::Close)
    }
}

pub struct TabView {

    pub title: String,
    pub modified: bool,
}

pub struct Layout {
    /// (document index, rect) of the tabs that fit.
    pub tabs: Vec<(usize, RECT)>,
    pub new_tab: RECT,
    pub tab_list: RECT,
    pub buttons: [RECT; 3],
    pub menus: [RECT; MENU_COUNT],
    /// The Markdown preview button, left of line numbers / gear, when it shows and fits.
    pub preview: Option<RECT>,
    /// The line numbers quick toggle button, left of the gear, when it shows and fits.
    pub auto_complete: Option<RECT>,
    /// The Command search button, left of the mode button, when it shows and fits.
    pub command_search: Option<RECT>,
    pub word_wrap: Option<RECT>,
    pub line_numbers: Option<RECT>,
    /// The Nanobot-style Columns2 split view button, left of the settings gear.
    pub split_view: Option<RECT>,
    /// The Pin to Jump List button, shown when the active tab has a saved file path.
    pub pin: Option<RECT>,
    /// Subtle Set as default button on the right side of the menu bar.
    pub default_btn: Option<RECT>,
    /// The folder pane button, left of File, when it shows.
    pub pane: Option<RECT>,
}

/// Reusable offscreen memory DC + bitmap for double-buffered non-glass
/// painting. Handles are created once per size (rebuilt on resize) and kept
/// across paints; released on drop / explicit release(). On OOM partial
/// failure every handle made so far is freed. Modeled on theme::GlassCache.
pub(crate) struct GdiBackBuffer {
    dc: HDC,
    bmp: HBITMAP,
    old_bmp: HGDIOBJ,
    w: i32,
    h: i32,
}

impl GdiBackBuffer {
    pub(crate) const fn empty() -> Self {
        Self { dc: std::ptr::null_mut(), bmp: std::ptr::null_mut(), old_bmp: std::ptr::null_mut(), w: 0, h: 0 }
    }

    /// Memory DC sized (w, h) compatible with hdc, reused at the same size.
    /// Null on OOM (callers may paint direct as fallback).
    pub(crate) unsafe fn ensure(&mut self, hdc: HDC, w: i32, h: i32) -> HDC {
        if self.dc.is_null() || self.w != w || self.h != h {
            self.release();
            let dc = CreateCompatibleDC(hdc);
            if dc.is_null() { return std::ptr::null_mut(); }
            let bmp = CreateCompatibleBitmap(hdc, w, h);
            if bmp.is_null() { DeleteDC(dc); return std::ptr::null_mut(); }
            let old_bmp = SelectObject(dc, bmp);
            self.dc = dc; self.bmp = bmp; self.old_bmp = old_bmp; self.w = w; self.h = h;
        }
        self.dc
    }

    pub(crate) unsafe fn release(&mut self) {
        if !self.dc.is_null() {
            if !self.old_bmp.is_null() { SelectObject(self.dc, self.old_bmp); self.old_bmp = std::ptr::null_mut(); }
            if !self.bmp.is_null() { DeleteObject(self.bmp); self.bmp = std::ptr::null_mut(); }
            DeleteDC(self.dc); self.dc = std::ptr::null_mut();
        } else if !self.bmp.is_null() {
            DeleteObject(self.bmp); self.bmp = std::ptr::null_mut();
        }
        self.w = 0; self.h = 0;
    }

    #[cfg(test)]
    fn is_empty(&self) -> bool { self.dc.is_null() && self.bmp.is_null() && self.old_bmp.is_null() }

    #[cfg(test)]
    fn size(&self) -> (i32, i32) { (self.w, self.h) }
}

impl Drop for GdiBackBuffer {
    fn drop(&mut self) { unsafe { self.release() }; }
}

pub struct Chrome {
    dpi: u32,
    menu_font: HFONT,
    tab_font: HFONT,
    glyph_10: HFONT,
    glyph_12: HFONT,
    glyph_16: HFONT,
    icon: HICON,
    menu_w: [i32; 3],
    preview_w: [i32; 7],
    default_btn_w: i32,
    /// The active tab mode toggle button (Markdown or Image).
    pub preview: Option<ModeButton>,
    /// Subtle Set as default button when RENotepad is not the .txt default.
    pub show_default_btn: bool,
    /// Some(on) shows the line numbers toggle button (hidden during Markdown preview).
    pub line_numbers: Option<bool>,
    /// The auto-complete button: None hidden, else its state.
    pub auto_complete: Option<bool>,
    /// The Command search button shows (Settings › Toolbar buttons).
    pub command_search: bool,
    /// The Word wrap button: None hidden, else its state.
    pub word_wrap: Option<bool>,
    /// True when any split view layout is active.
    pub split_active: bool,
    /// The split view button shows (Settings › Toolbar buttons).
    pub split_btn: bool,
    /// Some(pinned) shows the Pin to Jump List button; None hides it (unsaved tab).
    pub pin: Option<bool>,
    /// Some(on) shows the folder pane button; on draws its "close" glyph.
    /// None hides it: no folder and no saved file, so a click could only ask for a folder.
    pub pane: Option<bool>,
    pub hover: Hit,
    pub pressed: Hit,
    pub open_menu: Option<usize>,
    /// Underline menu mnemonics (menu opened from the keyboard).
    pub show_accel: bool,
    /// Cached glass surfaces for the chrome band and pane header (Mica /
    /// Acrylic paints). Reused across paints at the same size; rebuilt on
    /// resize/DPI/theme change; released on drop / `release_handles`.
    glass_chrome: theme::GlassCache,
    glass_pane: theme::GlassCache,
    glass_filter: theme::GlassCache,
    glass_switch: theme::GlassCache,
    /// Cached non-glass back buffers (Solid backdrop), reused across paints.
    back_chrome: GdiBackBuffer,
    back_pane: GdiBackBuffer,
    back_filter: GdiBackBuffer,
    back_switch: GdiBackBuffer,
    /// Subtle dot on the settings gear when an update is available; cleared once settings is opened.
    pub update_dot: bool,
    first_tab: usize,
}

/// The shortcut of a chrome button, as its tooltip shows it after the name.
/// A menu shows Alt and the access key of its label. `app`'s tests check the others
/// against the accelerator table.
pub fn tip_shortcut(s: &crate::i18n::Strings, hit: Hit) -> Option<String> {
    let key = match hit {
        Hit::Pane => "Ctrl+B",
        Hit::NewTab => "Ctrl+N",
        Hit::TabClose(_) => "Ctrl+W",
        Hit::Menu(i) if i < SETTINGS_MENU => return menu_key(s, i).map(|k| format!("Alt+{k}")),
        // IDM_PREVIEW toggles each mode: Markdown, image and table.
        Hit::Preview => "Ctrl+Shift+M",
        // Quick open; a ">" at the start of its text lists the commands.
        Hit::CommandSearch => "Ctrl+Shift+P, >",
        _ => return None,
    };
    Some(s.shortcut(key))
}

/// The access key of menu `i` of the menu bar (File, Edit, View).
pub fn menu_key(s: &crate::i18n::Strings, i: usize) -> Option<char> {
    crate::i18n::access_key([s.menu_file, s.menu_edit, s.menu_view][i])
}

/// A chrome button's tooltip: the title (line 1, the name and the shortcut) and
/// the text (line 2, one sentence).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tip {
    pub title: String,
    pub text: &'static str,
}

impl Tip {
    /// Both lines, as the UI-test hook gives them back.
    pub fn joined(&self) -> String {
        format!("{}\n{}", self.title, self.text)
    }
}

/// How a split pane's frame and header look now.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct SplitPaneLook {
    /// The active pane: an accent frame and the title in full color.
    pub active: bool,
    /// The pointer is on the x.
    pub close_hover: bool,
    /// The left button went down on the x.
    pub close_pressed: bool,
    /// The red "Closes this pane" preview: a red frame and a red-tinted header.
    pub red: bool,
}

impl Chrome {
    /// A split pane's frame (the pane minus `header` and `content`) and its
    /// header: the file name at the left, the x at the right. The content is
    /// the editor's or viewer's: this paints around it, never over it.
    #[allow(clippy::too_many_arguments)]
    pub fn paint_split_pane(&self, hdc: HDC, pane: &RECT, header: &RECT, close: &RECT, content: &RECT, title: &str, look: SplitPaneLook) {
        let p = theme::palette();
        let frame = if look.red {
            p.close_hover
        } else if look.active {
            p.accent
        } else {
            p.line
        };
        // The frame: four strips around the header and the content.
        let inner_top = header.top.min(content.top);
        for r in [
            rect(pane.left, pane.top, pane.right, inner_top),
            rect(pane.left, content.bottom, pane.right, pane.bottom),
            rect(pane.left, inner_top, content.left.min(header.left), content.bottom),
            rect(content.right.max(header.right), inner_top, pane.right, content.bottom),
        ] {
            if r.right > r.left && r.bottom > r.top {
                theme::fill_opaque(hdc, &r, frame);
            }
        }
        if header.right <= header.left || header.bottom <= header.top {
            return;
        }
        let bg = if look.red { theme::mix(p.surface, p.close_hover, 0.22) } else { p.surface };
        let fg = if look.red || look.active { p.text } else { p.text_secondary };
        theme::paint_opaque(hdc, header, |mem, local| {
            theme::fill(mem, &local, bg);
            theme::fill(mem, &rect(0, local.bottom - 1, local.right, local.bottom), p.line);
            let ox = header.left;
            let oy = header.top;
            let x = rect(close.left - ox, close.top - oy, close.right - ox, close.bottom - oy);
            let title_r = rect(self.s(10), 0, (x.left - self.s(6)).max(self.s(10)), local.bottom - 1);
            text(mem, self.tab_font, title, &title_r, fg, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
            if x.right > x.left && x.bottom > x.top {
                let (fill, glyph_c) = if look.close_pressed {
                    (Some(p.close_pressed), p.close_text)
                } else if look.close_hover {
                    (Some(p.close_hover), p.close_text)
                } else {
                    (None, p.text_secondary)
                };
                if let Some(c) = fill {
                    theme::round_rect(mem, x, self.s(4), false, c, bg);
                }
                glyph(mem, self.glyph_10, GLYPH_CLOSE, &x, glyph_c);
            }
        });
    }
}

fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
    RECT { left, top, right, bottom }
}

fn contains(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

/// Crisp Lucide-style Columns2 vector icon (outer frame + vertical center divider).
unsafe fn draw_columns2(hdc: HDC, r: &RECT, color: u32, dpi: u32) {
    let sc = |v: i32| muldiv(v, dpi as i32, 96);
    let iw = sc(14).max(10);
    let ih = sc(12).max(8);
    let stroke = sc(1).max(1);
    let x0 = (r.left + r.right - iw) / 2;
    let y0 = (r.top + r.bottom - ih) / 2;
    let x1 = x0 + iw;
    let y1 = y0 + ih;
    let mid = x0 + (iw - stroke) / 2;
    let br = CreateSolidBrush(color);
    for seg in [
        rect(x0, y0, x1, y0 + stroke),
        rect(x0, y1 - stroke, x1, y1),
        rect(x0, y0, x0 + stroke, y1),
        rect(x1 - stroke, y0, x1, y1),
        rect(mid, y0, mid + stroke, y1),
    ] {
        FillRect(hdc, &seg, br);
    }
    DeleteObject(br as _);
}

fn draw_columns2_glass(glass: &mut theme::GlassSurface, r: &RECT, color: u32, dpi: u32) {
    let sc = |v: i32| muldiv(v, dpi as i32, 96);
    let iw = sc(14).max(10);
    let ih = sc(12).max(8);
    let stroke = sc(1).max(1);
    let x0 = (r.left + r.right - iw) / 2;
    let y0 = (r.top + r.bottom - ih) / 2;
    let x1 = x0 + iw;
    let y1 = y0 + ih;
    let mid = x0 + (iw - stroke) / 2;
    for seg in [
        rect(x0, y0, x1, y0 + stroke),
        rect(x0, y1 - stroke, x1, y1),
        rect(x0, y0, x0 + stroke, y1),
        rect(x1 - stroke, y0, x1, y1),
        rect(mid, y0, mid + stroke, y1),
    ] {
        glass.round_rect_alpha(seg, 0, false, color, 255);
    }
}

impl Chrome {
    /// Placeholder with no GDI resources allocated yet; initialize once with set_dpi.
    pub fn empty() -> Chrome {
        let null = std::ptr::null_mut();
        Chrome {
            dpi: 96,
            menu_font: null,
            tab_font: null,
            glyph_10: null,
            glyph_12: null,
            glyph_16: null,
            icon: null,
            menu_w: [0; 3],
            preview_w: [0; 7],
            default_btn_w: 0,
            preview: None,
            show_default_btn: false,
            line_numbers: None,
            command_search: false,
            word_wrap: None,
            auto_complete: None,
            split_active: false,
            split_btn: true,
            pin: None,
            pane: None,
            hover: Hit::Nothing,
            pressed: Hit::Nothing,
            open_menu: None,
            show_accel: false,
            glass_chrome: theme::GlassCache::empty(),
            glass_pane: theme::GlassCache::empty(),
            glass_filter: theme::GlassCache::empty(),
            glass_switch: theme::GlassCache::empty(),
            back_chrome: GdiBackBuffer::empty(),
            back_pane: GdiBackBuffer::empty(),
            back_filter: GdiBackBuffer::empty(),
            back_switch: GdiBackBuffer::empty(),
            update_dot: false,
            first_tab: 0,
        }
    }

    #[cfg(test)]
    pub fn new(dpi: u32) -> Chrome {
        let mut c = Chrome::empty();
        c.set_dpi(dpi);
        c
    }

    fn s(&self, v: i32) -> i32 {
        muldiv(v, self.dpi as i32, 96)
    }

    pub fn set_dpi(&mut self, dpi: u32) {
        self.dpi = dpi;
        self.glass_chrome.release();
        self.glass_pane.release();
        self.glass_filter.release();
        self.glass_switch.release();
        unsafe {
            for f in [self.menu_font, self.tab_font, self.glyph_10, self.glyph_12, self.glyph_16] {
                if !f.is_null() {
                    DeleteObject(f);
                }
            }
            if !self.icon.is_null() {
                DestroyIcon(self.icon);
            }
            self.menu_font = theme::font(theme::ui_face(), 14, dpi);
            self.tab_font = theme::font(theme::ui_face(), 12, dpi);
            self.glyph_10 = theme::font(theme::glyph_face(), 10, dpi);
            self.glyph_12 = theme::font(theme::glyph_face(), 12, dpi);
            self.glyph_16 = theme::font(theme::glyph_face(), 16, dpi);
            let px = self.s(ICON);
            self.icon = LoadImageW(dialogs::hinstance(), 1 as _, IMAGE_ICON, px, px, LR_DEFAULTCOLOR) as HICON;

            let hdc = GetDC(std::ptr::null_mut());
            let old = SelectObject(hdc, self.menu_font);
            for (w, label) in self.menu_w.iter_mut().zip(menu_labels()) {
                let t = wide(label);
                let mut r = rect(0, 0, 0, 0);
                DrawTextW(hdc, t.as_ptr(), -1, &mut r, DT_CALCRECT | DT_SINGLELINE);
                *w = r.right;
            }
            for (w, label) in self.preview_w.iter_mut().zip(preview_labels()) {
                let t = wide(label);
                let mut r = rect(0, 0, 0, 0);
                DrawTextW(hdc, t.as_ptr(), -1, &mut r, DT_CALCRECT | DT_SINGLELINE);
                *w = r.right;
            }
            SelectObject(hdc, self.tab_font);
            {
                let t = wide(default_btn_label());
                let mut r = rect(0, 0, 0, 0);
                DrawTextW(hdc, t.as_ptr(), -1, &mut r, DT_CALCRECT | DT_SINGLELINE);
                self.default_btn_w = r.right;
            }
            SelectObject(hdc, old);
            ReleaseDC(std::ptr::null_mut(), hdc);
        }
    }
}

impl Drop for Chrome {
    fn drop(&mut self) {
        self.release_handles();
    }
}

impl Chrome {
    fn release_handles(&mut self) {
        unsafe {
            for f in [&mut self.menu_font, &mut self.tab_font, &mut self.glyph_10, &mut self.glyph_12, &mut self.glyph_16] {
                if !f.is_null() {
                    DeleteObject(*f);
                    *f = std::ptr::null_mut();
                }
            }
            if !self.icon.is_null() {
                DestroyIcon(self.icon);
                self.icon = std::ptr::null_mut();
            }
        }
        self.glass_chrome.release();
        self.glass_pane.release();
        self.glass_filter.release();
        self.glass_switch.release();
        unsafe { self.back_chrome.release(); self.back_pane.release(); self.back_filter.release(); self.back_switch.release(); }
    }

    /// Strip + menu bar + the seam under it: where the editor starts.
    pub fn top_height(&self) -> i32 {
        self.s(STRIP_H) + self.s(MENU_H) + 1
    }

    pub fn layout(&mut self, width: i32, count: usize, active: usize) -> Layout {
        let dpi = self.dpi as i32;
        let s = move |v| muldiv(v, dpi, 96);
        let buttons_left = width - 3 * s(BUTTON_W);
        let room = (buttons_left - s(DRAG_MIN) - s(NEW_TAB_W + TAB_LIST_W) - s(TAB_LEFT)).max(s(TAB_MIN_W));
        let w = (room / count.max(1) as i32).clamp(s(TAB_MIN_W), s(TAB_MAX_W));
        let fit = ((room / w).max(1) as usize).min(count);
        // Scroll just enough to keep the active tab in view.
        if active < self.first_tab {
            self.first_tab = active;
        } else if active >= self.first_tab + fit {
            self.first_tab = active + 1 - fit;
        }
        self.first_tab = self.first_tab.min(count - fit);
        let tabs: Vec<(usize, RECT)> = (0..fit)
            .map(|k| {
                let x = s(TAB_LEFT) + k as i32 * w;
                (self.first_tab + k, rect(x, s(TAB_TOP), x + w, s(STRIP_H)))
            })
            .collect();
        let end = s(TAB_LEFT) + fit as i32 * w;
        let new_tab = rect(end + s(4), s(TAB_TOP) + s(1), end + s(36), s(STRIP_H) - s(2));
        let tab_list = rect(new_tab.right + s(2), s(TAB_TOP) + s(1), new_tab.right + s(30), s(STRIP_H) - s(2));
        let buttons = [0, 1, 2].map(|k| rect(buttons_left + k * s(BUTTON_W), 0, buttons_left + (k + 1) * s(BUTTON_W), s(BUTTON_H)));
        let (y0, y1) = (s(STRIP_H) + s(MENU_INSET), s(STRIP_H) + s(MENU_H) - s(MENU_INSET));
        let mut menus = [rect(0, 0, 0, 0); MENU_COUNT];
        let pane = self.pane.map(|_| rect(s(MENU_X), y0, s(MENU_X) + s(PANE_W), y1));
        let mut x = pane.map_or(s(MENU_X), |r| r.right + s(MENU_GAP));
        for (m, text_w) in menus.iter_mut().zip(self.menu_w) {
            let w = text_w + 2 * s(MENU_PAD);
            *m = rect(x, y0, x + w, y1);
            x += w + s(MENU_GAP);
        }
        menus[SETTINGS_MENU] = rect(width - s(44), y0, width - s(8), y1);
        let split_view = self.split_btn.then(|| {
            let right = menus[SETTINGS_MENU].left - s(MENU_GAP);
            let w = s(PANE_W);
            (right - w > menus[SETTINGS_MENU - 1].right + s(MENU_GAP)).then(|| rect(right - w, y0, right, y1))
        }).flatten();
        let line_numbers = self.line_numbers.and_then(|_| {
            let anchor = split_view.map_or(menus[SETTINGS_MENU].left, |r| r.left);
            let right = anchor - s(MENU_GAP);
            let w = s(PANE_W);
            (right - w > menus[SETTINGS_MENU - 1].right + s(MENU_GAP)).then(|| rect(right - w, y0, right, y1))
        });
        let auto_complete = self.auto_complete.and_then(|_| {
            let anchor = line_numbers.or(split_view).map_or(menus[SETTINGS_MENU].left, |r| r.left);
            let right = anchor - s(MENU_GAP);
            let w = s(PANE_W);
            (right - w > menus[SETTINGS_MENU - 1].right + s(MENU_GAP)).then(|| rect(right - w, y0, right, y1))
        });
        let word_wrap = self.word_wrap.and_then(|_| {
            let right = auto_complete.or(line_numbers).or(split_view).map_or(menus[SETTINGS_MENU].left, |r| r.left) - s(MENU_GAP);
            let w = s(PANE_W);
            (right - w > menus[SETTINGS_MENU - 1].right + s(MENU_GAP)).then(|| rect(right - w, y0, right, y1))
        });
        let preview = self.preview.and_then(|mode| {
            let w = 2 * s(PREVIEW_PAD) + s(ICON) + s(PREVIEW_GAP) + self.preview_w[mode as usize];
            let anchor = word_wrap.or(auto_complete).or(line_numbers).or(split_view).map_or(menus[SETTINGS_MENU].left, |r| r.left);
            let right = anchor - s(MENU_GAP);
            (right - w > menus[SETTINGS_MENU - 1].right + s(MENU_GAP)).then(|| rect(right - w, y0, right, y1))
        });
        let command_search = self.command_search.then(|| {
            let right = preview.or(word_wrap).or(auto_complete).or(line_numbers).or(split_view).map_or(menus[SETTINGS_MENU].left, |r| r.left) - s(MENU_GAP);
            let w = s(PANE_W);
            (right - w > menus[SETTINGS_MENU - 1].right + s(MENU_GAP)).then(|| rect(right - w, y0, right, y1))
        }).flatten();
        // Place Pin left of Preview so Preview stays in place and is never crowded out on narrow windows.
        let pin = self.pin.and_then(|_| {
            let anchor = command_search.or(preview).or(word_wrap).or(auto_complete).or(line_numbers).or(split_view).map_or(menus[SETTINGS_MENU].left, |r| r.left);
            let right = anchor - s(MENU_GAP);
            let w = s(PANE_W);
            (right - w > menus[SETTINGS_MENU - 1].right + s(MENU_GAP)).then(|| rect(right - w, y0, right, y1))
        });
        let default_btn = self.show_default_btn.then(|| {
            let w = 2 * s(DEFAULT_BTN_PAD) + self.default_btn_w;
            let anchor = pin.or(command_search).or(preview).or(word_wrap).or(auto_complete).or(line_numbers).or(split_view).map_or(menus[SETTINGS_MENU].left, |r| r.left);
            let right = anchor - s(MENU_GAP);
            (right - w > menus[SETTINGS_MENU - 1].right + s(MENU_GAP)).then(|| rect(right - w, y0, right, y1))
        }).flatten();
        Layout { tabs, new_tab, tab_list, buttons, menus, preview, auto_complete, command_search, word_wrap, line_numbers, split_view, pin, default_btn, pane }
    }

    fn tab_close_rect(&self, tab: &RECT) -> RECT {
        let cx = tab.right - self.s(22);
        let cy = (tab.top + tab.bottom) / 2;
        let h = self.s(12);
        rect(cx - h, cy - h, cx + h, cy + h)
    }

    /// The rectangle of a chrome button in `l`, for its tooltip. None when it does not show.
    pub fn button_rect(&self, l: &Layout, hit: Hit) -> Option<RECT> {
        match hit {
            Hit::NewTab => Some(l.new_tab),
            Hit::TabList => Some(l.tab_list),
            Hit::TabClose(i) => l.tabs.iter().find(|(k, _)| *k == i).map(|(_, r)| self.tab_close_rect(r)),
            Hit::Menu(i) => l.menus.get(i).copied(),
            Hit::Preview => l.preview,
            Hit::AutoComplete => l.auto_complete,
            Hit::CommandSearch => l.command_search,
            Hit::WordWrap => l.word_wrap,
            Hit::LineNumbers => l.line_numbers,
            Hit::SplitView => l.split_view,
            Hit::Pin => l.pin,
            Hit::DefaultApp => l.default_btn,
            Hit::Pane => l.pane,
            _ => None,
        }
    }

    /// The tooltip of a chrome button in the language of `s` (issue #124): the
    /// Pin and mode buttons by their state. The menus have none while a menu is
    /// open. The caption buttons get Windows' own tooltips, so they have none here.
    pub fn tooltip(&self, s: &crate::i18n::Strings, hit: Hit) -> Option<Tip> {
        let both = match hit {
            Hit::Pane => s.tip_pane,
            Hit::NewTab => s.tip_new_tab,
            Hit::TabList => s.tip_tab_list,
            Hit::TabClose(_) => s.tip_close_tab,
            Hit::Menu(_) if self.open_menu.is_some() => return None,
            Hit::Menu(0) => s.tip_menu_file,
            Hit::Menu(1) => s.tip_menu_edit,
            Hit::Menu(2) => s.tip_menu_view,
            Hit::Menu(SETTINGS_MENU) => s.tip_settings,
            Hit::Preview => match self.preview? {
                ModeButton::MarkdownPreview => s.tip_mode_preview,
                ModeButton::MarkdownEdit => s.tip_mode_edit,
                ModeButton::ViewCode => s.tip_mode_code,
                ModeButton::ViewHex => s.tip_mode_hex,
                ModeButton::ViewImage => s.tip_mode_image,
                ModeButton::ViewTable => s.tip_mode_table,
                ModeButton::ViewRaw => s.tip_mode_raw,
            },
            Hit::AutoComplete => s.tip_auto_complete,
            Hit::CommandSearch => s.tip_command_search,
            Hit::WordWrap => s.tip_word_wrap,
            Hit::LineNumbers => s.tip_line_numbers,
            Hit::SplitView => s.tip_split_view,
            Hit::Pin => if self.pin == Some(true) { s.tip_unpin } else { s.tip_pin },
            Hit::DefaultApp => s.tip_set_default,
            _ => return None,
        };
        let (name, text) = both.split_once('\n')?;
        let title = match tip_shortcut(s, hit) {
            Some(key) => format!("{name} ({key})"),
            None => name.to_string(),
        };
        Some(Tip { title, text })
    }

    pub fn hit(&self, l: &Layout, x: i32, y: i32) -> Hit {
        for (r, hit) in l.buttons.iter().zip([Hit::Min, Hit::Max, Hit::Close]) {
            if contains(r, x, y) {
                return hit;
            }
        }
        if y < self.s(STRIP_H) {
            for &(i, r) in &l.tabs {
                if contains(&r, x, y) {
                    return if contains(&self.tab_close_rect(&r), x, y) { Hit::TabClose(i) } else { Hit::Tab(i) };
                }
            }
            if contains(&l.new_tab, x, y) {
                return Hit::NewTab;
            }
            if contains(&l.tab_list, x, y) {
                return Hit::TabList;
            }
            return Hit::Caption;
        }
        if l.preview.is_some_and(|r| contains(&r, x, y)) {
            return Hit::Preview;
        }
        if l.auto_complete.is_some_and(|r| contains(&r, x, y)) {
            return Hit::AutoComplete;
        }
        if l.command_search.is_some_and(|r| contains(&r, x, y)) {
            return Hit::CommandSearch;
        }
        if l.word_wrap.is_some_and(|r| contains(&r, x, y)) {
            return Hit::WordWrap;
        }
        if l.line_numbers.is_some_and(|r| contains(&r, x, y)) {
            return Hit::LineNumbers;
        }
        if l.split_view.is_some_and(|r| contains(&r, x, y)) {
            return Hit::SplitView;
        }
        if l.pin.is_some_and(|r| contains(&r, x, y)) {
            return Hit::Pin;
        }
        if l.default_btn.is_some_and(|r| contains(&r, x, y)) {
            return Hit::DefaultApp;
        }
        if l.pane.is_some_and(|r| contains(&r, x, y)) {
            return Hit::Pane;
        }
        for (i, r) in l.menus.iter().enumerate() {
            if contains(r, x, y) {
                return Hit::Menu(i);
            }
        }
        Hit::Nothing
    }

    /// Paint the whole chrome band (strip + menu bar + seam), double-buffered.
    #[allow(clippy::too_many_arguments)]
    pub fn paint(&mut self, hdc: HDC, l: &Layout, width: i32, tabs: &[TabView], active: usize, window_active: bool, maximized: bool) {
        if theme::has_backdrop() && self.paint_glass(hdc, l, width, tabs, active, window_active, maximized) {
            return;
        }
        let p = theme::palette();
        let h = self.top_height();
        unsafe {
            let mem = self.back_chrome.ensure(hdc, width, h);
            if mem.is_null() { return; }
            SetBkMode(mem, TRANSPARENT as i32);

            let strip_h = self.s(STRIP_H);
            theme::fill(mem, &rect(0, 0, width, strip_h), p.strip);
            theme::fill(mem, &rect(0, strip_h, width, h - 1), p.surface);
            theme::fill(mem, &rect(0, h - 1, width, h), p.line);

            let ic = self.s(ICON);
            let iy = (self.s(TAB_TOP) + strip_h - ic) / 2;
            DrawIconEx(mem, self.s(ICON_X), iy, self.icon, ic, ic, 0, std::ptr::null_mut(), DI_NORMAL);

            self.paint_tabs(mem, l, tabs, active, p);

            if self.hover == Hit::NewTab {
                theme::round_rect(mem, l.new_tab, self.s(4), false, p.tab_hover, p.strip);
            }
            glyph(mem, self.glyph_12, GLYPH_ADD, &l.new_tab, p.text);
            if self.pressed == Hit::TabList {
                theme::round_rect(mem, l.tab_list, self.s(4), false, p.pressed, p.strip);
            } else if self.hover == Hit::TabList {
                theme::round_rect(mem, l.tab_list, self.s(4), false, p.tab_hover, p.strip);
            }
            glyph(mem, self.glyph_10, GLYPH_CHEVRON_DOWN, &l.tab_list, p.text);

            let glyphs = [GLYPH_MIN, if maximized { GLYPH_RESTORE } else { GLYPH_MAX }, GLYPH_CLOSE];
            for (k, (r, hit)) in l.buttons.iter().zip([Hit::Min, Hit::Max, Hit::Close]).enumerate() {
                let close = k == 2;
                let mut fg = if window_active { p.text } else { p.text_inactive };
                if self.pressed == hit {
                    theme::fill(mem, r, if close { p.close_pressed } else { p.caption_pressed });
                    fg = if close { p.close_text } else { p.text };
                } else if self.hover == hit {
                    theme::fill(mem, r, if close { p.close_hover } else { p.caption_hover });
                    fg = if close { p.close_text } else { p.text };
                }
                glyph(mem, self.glyph_10, glyphs[k], r, fg);
            }

            for (i, r) in l.menus.iter().enumerate() {
                let bg = if self.open_menu == Some(i) {
                    theme::round_rect(mem, *r, self.s(4), false, p.pressed, p.surface);
                    p.pressed
                } else if self.hover == Hit::Menu(i) {
                    theme::round_rect(mem, *r, self.s(4), false, p.hover, p.surface);
                    p.hover
                } else {
                    p.surface
                };
                if i == SETTINGS_MENU {
                    glyph(mem, self.glyph_16, GLYPH_SETTINGS, r, p.text);
                    if self.update_dot {
                        let scale = self.dpi as f32 / 96.0;
                        let cx = (r.left + r.right) as f32 / 2.0 + 8.5 * scale;
                        let cy = (r.top + r.bottom) as f32 / 2.0 - 6.5 * scale;
                        theme::circle(mem, cx, cy, 3.0 * scale, p.accent, bg);
                    }
                } else {
                    let flags = DT_CENTER | DT_VCENTER | DT_SINGLELINE | menu_reading() | if self.show_accel { 0 } else { DT_HIDEPREFIX };
                    text(mem, self.menu_font, menu_labels()[i], r, p.text, flags);
                }
            }

            if let (Some(r), Some(on)) = (l.pane, self.pane) {
                if self.pressed == Hit::Pane {
                    theme::round_rect(mem, r, self.s(4), false, p.pressed, p.surface);
                } else if self.hover == Hit::Pane {
                    theme::round_rect(mem, r, self.s(4), false, p.hover, p.surface);
                }
                glyph(mem, self.glyph_16, if on { GLYPH_CLOSE_PANE } else { GLYPH_OPEN_PANE }, &r, p.text);
            }

            if let (Some(r), Some(on)) = (l.line_numbers, self.line_numbers) {
                if self.pressed == Hit::LineNumbers {
                    theme::round_rect(mem, r, self.s(4), false, p.pressed, p.surface);
                } else if self.hover == Hit::LineNumbers || on {
                    theme::round_rect(mem, r, self.s(4), false, p.hover, p.surface);
                }
                glyph(mem, self.glyph_16, GLYPH_LINE_NUMBERS, &r, if on { p.accent } else { p.text });
            }
            if let (Some(r), Some(on)) = (l.auto_complete, self.auto_complete) {
                if self.pressed == Hit::AutoComplete {
                    theme::round_rect(mem, r, self.s(4), false, p.pressed, p.surface);
                } else if self.hover == Hit::AutoComplete || on {
                    theme::round_rect(mem, r, self.s(4), false, p.hover, p.surface);
                }
                glyph(mem, self.glyph_16, GLYPH_AUTO_COMPLETE, &r, if on { p.accent } else { p.text });
            }

            for (rc, hit, g, on) in [
                (l.command_search, Hit::CommandSearch, GLYPH_SEARCH, false),
                (l.word_wrap, Hit::WordWrap, GLYPH_WORD_WRAP, self.word_wrap == Some(true)),
            ] {
                let Some(r) = rc else { continue };
                if self.pressed == hit {
                    theme::round_rect(mem, r, self.s(4), false, p.pressed, p.surface);
                } else if self.hover == hit || on {
                    theme::round_rect(mem, r, self.s(4), false, p.hover, p.surface);
                }
                glyph(mem, self.glyph_16, g, &r, if on { p.accent } else { p.text });
            }

            if let Some(r) = l.split_view {
                if self.pressed == Hit::SplitView {
                    theme::round_rect(mem, r, self.s(4), false, p.pressed, p.surface);
                } else if self.hover == Hit::SplitView || self.split_active {
                    theme::round_rect(mem, r, self.s(4), false, p.hover, p.surface);
                }
                draw_columns2(mem, &r, if self.split_active { p.accent } else { p.text }, self.dpi);
            }

            if let (Some(r), Some(pinned)) = (l.pin, self.pin) {
                if self.pressed == Hit::Pin {
                    theme::round_rect(mem, r, self.s(4), false, p.pressed, p.surface);
                } else if self.hover == Hit::Pin || pinned {
                    theme::round_rect(mem, r, self.s(4), false, p.hover, p.surface);
                }
                glyph(mem, self.glyph_16, pin_glyph(pinned, self.hover == Hit::Pin), &r, if pinned { p.accent } else { p.text });
            }

            if let (Some(r), Some(mode)) = (l.preview, self.preview) {
                if self.pressed == Hit::Preview {
                    theme::round_rect(mem, r, self.s(4), false, p.pressed, p.surface);
                } else if self.hover == Hit::Preview {
                    theme::round_rect(mem, r, self.s(4), false, p.hover, p.surface);
                }
                let icon = rect(r.left + self.s(PREVIEW_PAD), r.top, r.left + self.s(PREVIEW_PAD) + self.s(ICON), r.bottom);
                let g = match mode {
                    ModeButton::MarkdownPreview => GLYPH_PLAY,
                    ModeButton::MarkdownEdit => GLYPH_EDIT,
                    ModeButton::ViewCode | ModeButton::ViewHex | ModeButton::ViewRaw => GLYPH_CODE,
                    ModeButton::ViewTable => GLYPH_TABLE,
                    ModeButton::ViewImage => GLYPH_IMAGE,
                };
                glyph(mem, self.glyph_12, g, &icon, p.text);
                let label = rect(icon.right + self.s(PREVIEW_GAP), r.top, r.right, r.bottom);
                text(mem, self.menu_font, preview_labels()[mode as usize], &label, p.text, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            }
            if let Some(r) = l.default_btn {
                let fg = if self.pressed == Hit::DefaultApp {
                    theme::round_rect(mem, r, self.s(4), false, p.pressed, p.surface);
                    p.text
                } else if self.hover == Hit::DefaultApp {
                    theme::round_rect(mem, r, self.s(4), false, p.hover, p.surface);
                    p.text
                } else {
                    p.text_inactive
                };
                text(mem, self.tab_font, default_btn_label(), &r, fg, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            }

            BitBlt(hdc, 0, 0, width, h, mem, 0, 0, SRCCOPY);
        }
    }

    /// Paint the chrome band onto a 32-bit premultiplied BGRA DIB surface so
    /// Windows 11 Mica / Acrylic backdrops show cleanly through the title bar
    /// and subtly through the menu bar while keeping all text and glyphs crisp.
    #[allow(clippy::too_many_arguments)]
    fn paint_glass(
        &mut self,
        hdc: HDC,
        l: &Layout,
        width: i32,
        tabs: &[TabView],
        active: usize,
        window_active: bool,
        maximized: bool,
    ) -> bool {
        let h = self.top_height();
        // Split-borrow: render needs &self (fonts/hover) while the cached
        // surface is borrowed &mut from self.glass_chrome. Take the cache
        // out, render against a restored &self, then put it back.
        let mut cache = std::mem::replace(&mut self.glass_chrome, theme::GlassCache::empty());
        let Some(glass) = cache.acquire(hdc, width, h) else {
            self.glass_chrome = cache;
            return false;
        };
        self.render_glass(glass, l, width, tabs, active, window_active, maximized);
        glass.blit_to(hdc, 0, 0);
        self.glass_chrome = cache;
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn render_glass(
        &self,
        glass: &mut theme::GlassSurface,
        l: &Layout,
        width: i32,
        tabs: &[TabView],
        active: usize,
        window_active: bool,
        maximized: bool,
    ) {
        let p = theme::palette();
        let dark = theme::is_dark();
        let acrylic = theme::backdrop() == crate::settings::Backdrop::Acrylic;
        let h = self.top_height();
        let strip_h = self.s(STRIP_H);
        // Translucent menu bar and active tab so Mica/Acrylic breathes through
        // while keeping labels and active tab contrast crisp.
        let surface_alpha: u8 = if acrylic { 185 } else { 210 };
        let hover_tint = if dark { theme::rgb(255, 255, 255) } else { theme::rgb(0, 0, 0) };
        let hover_alpha: u8 = if dark { 20 } else { 14 };
        let press_alpha: u8 = if dark { 14 } else { 22 };

        // Tab strip (0..strip_h) stays alpha = 0 so Mica / Acrylic shows directly through.
        glass.fill_alpha(&rect(0, strip_h, width, h - 1), p.surface, surface_alpha);
        glass.fill_alpha(&rect(0, h - 1, width, h), p.line, 150);

        let ic = self.s(ICON);
        let iy = (self.s(TAB_TOP) + strip_h - ic) / 2;
        glass.draw_icon(self.s(ICON_X), iy, self.icon, ic);

        self.paint_tabs_glass(glass, l, tabs, active, p, surface_alpha, hover_tint, hover_alpha);

        if self.hover == Hit::NewTab {
            glass.round_rect_alpha(l.new_tab, self.s(4), false, hover_tint, hover_alpha);
        }
        glass_glyph(glass, self.glyph_12, GLYPH_ADD, &l.new_tab, p.text);
        if self.pressed == Hit::TabList {
            glass.round_rect_alpha(l.tab_list, self.s(4), false, hover_tint, press_alpha);
        } else if self.hover == Hit::TabList {
            glass.round_rect_alpha(l.tab_list, self.s(4), false, hover_tint, hover_alpha);
        }
        glass_glyph(glass, self.glyph_10, GLYPH_CHEVRON_DOWN, &l.tab_list, p.text);

        let glyphs = [GLYPH_MIN, if maximized { GLYPH_RESTORE } else { GLYPH_MAX }, GLYPH_CLOSE];
        for (k, (r, hit)) in l.buttons.iter().zip([Hit::Min, Hit::Max, Hit::Close]).enumerate() {
            let close = k == 2;
            let mut fg = if window_active { p.text } else { p.text_inactive };
            if self.pressed == hit {
                if close {
                    glass.fill_alpha(r, p.close_pressed, 255);
                    fg = p.close_text;
                } else {
                    glass.fill_alpha(r, hover_tint, press_alpha);
                    fg = p.text;
                }
            } else if self.hover == hit {
                if close {
                    glass.fill_alpha(r, p.close_hover, 255);
                    fg = p.close_text;
                } else {
                    glass.fill_alpha(r, hover_tint, hover_alpha);
                    fg = p.text;
                }
            }
            glass_glyph(glass, self.glyph_10, glyphs[k], r, fg);
        }

        for (i, r) in l.menus.iter().enumerate() {
            if self.open_menu == Some(i) {
                glass.round_rect_alpha(*r, self.s(4), false, hover_tint, press_alpha);
            } else if self.hover == Hit::Menu(i) {
                glass.round_rect_alpha(*r, self.s(4), false, hover_tint, hover_alpha);
            }
            if i == SETTINGS_MENU {
                glass_glyph(glass, self.glyph_16, GLYPH_SETTINGS, r, p.text);
                if self.update_dot {
                    let scale = self.dpi as f32 / 96.0;
                    let cx = (r.left + r.right) as f32 / 2.0 + 8.5 * scale;
                    let cy = (r.top + r.bottom) as f32 / 2.0 - 6.5 * scale;
                    glass.circle_alpha(cx, cy, 3.0 * scale, p.accent, 255);
                }
            } else {
                let flags = DT_CENTER | DT_VCENTER | DT_SINGLELINE | menu_reading() | if self.show_accel { 0 } else { DT_HIDEPREFIX };
                glass_text(glass, self.menu_font, menu_labels()[i], r, p.text, flags);
            }
        }

        if let (Some(r), Some(on)) = (l.pane, self.pane) {
            if self.pressed == Hit::Pane {
                glass.round_rect_alpha(r, self.s(4), false, hover_tint, press_alpha);
            } else if self.hover == Hit::Pane {
                glass.round_rect_alpha(r, self.s(4), false, hover_tint, hover_alpha);
            }
            glass_glyph(glass, self.glyph_16, if on { GLYPH_CLOSE_PANE } else { GLYPH_OPEN_PANE }, &r, p.text);
        }

        if let (Some(r), Some(on)) = (l.line_numbers, self.line_numbers) {
            if self.pressed == Hit::LineNumbers {
                glass.round_rect_alpha(r, self.s(4), false, hover_tint, press_alpha);
            } else if self.hover == Hit::LineNumbers || on {
                glass.round_rect_alpha(r, self.s(4), false, hover_tint, hover_alpha);
            }
            glass_glyph(glass, self.glyph_16, GLYPH_LINE_NUMBERS, &r, if on { p.accent } else { p.text });
        }
        if let (Some(r), Some(on)) = (l.auto_complete, self.auto_complete) {
            if self.pressed == Hit::AutoComplete {
                glass.round_rect_alpha(r, self.s(4), false, hover_tint, press_alpha);
            } else if self.hover == Hit::AutoComplete || on {
                glass.round_rect_alpha(r, self.s(4), false, hover_tint, hover_alpha);
            }
            glass_glyph(glass, self.glyph_16, GLYPH_AUTO_COMPLETE, &r, if on { p.accent } else { p.text });
        }

        for (rc, hit, g, on) in [
            (l.command_search, Hit::CommandSearch, GLYPH_SEARCH, false),
            (l.word_wrap, Hit::WordWrap, GLYPH_WORD_WRAP, self.word_wrap == Some(true)),
        ] {
            let Some(r) = rc else { continue };
            if self.pressed == hit {
                glass.round_rect_alpha(r, self.s(4), false, hover_tint, press_alpha);
            } else if self.hover == hit || on {
                glass.round_rect_alpha(r, self.s(4), false, hover_tint, hover_alpha);
            }
            glass_glyph(glass, self.glyph_16, g, &r, if on { p.accent } else { p.text });
        }

        if let Some(r) = l.split_view {
            if self.pressed == Hit::SplitView {
                glass.round_rect_alpha(r, self.s(4), false, hover_tint, press_alpha);
            } else if self.hover == Hit::SplitView || self.split_active {
                glass.round_rect_alpha(r, self.s(4), false, hover_tint, hover_alpha);
            }
            draw_columns2_glass(glass, &r, if self.split_active { p.accent } else { p.text }, self.dpi);
        }

        if let (Some(r), Some(pinned)) = (l.pin, self.pin) {
            if self.pressed == Hit::Pin {
                glass.round_rect_alpha(r, self.s(4), false, hover_tint, press_alpha);
            } else if self.hover == Hit::Pin || pinned {
                glass.round_rect_alpha(r, self.s(4), false, hover_tint, hover_alpha);
            }
            glass_glyph(glass, self.glyph_16, pin_glyph(pinned, self.hover == Hit::Pin), &r, if pinned { p.accent } else { p.text });
        }

        if let (Some(r), Some(mode)) = (l.preview, self.preview) {
            if self.pressed == Hit::Preview {
                glass.round_rect_alpha(r, self.s(4), false, hover_tint, press_alpha);
            } else if self.hover == Hit::Preview {
                glass.round_rect_alpha(r, self.s(4), false, hover_tint, hover_alpha);
            }
            let icon = rect(r.left + self.s(PREVIEW_PAD), r.top, r.left + self.s(PREVIEW_PAD) + self.s(ICON), r.bottom);
            let g = match mode {
                ModeButton::MarkdownPreview => GLYPH_PLAY,
                ModeButton::MarkdownEdit => GLYPH_EDIT,
                ModeButton::ViewCode | ModeButton::ViewHex | ModeButton::ViewRaw => GLYPH_CODE,
                ModeButton::ViewTable => GLYPH_TABLE,
                ModeButton::ViewImage => GLYPH_IMAGE,
            };
            glass_glyph(glass, self.glyph_12, g, &icon, p.text);
            let label = rect(icon.right + self.s(PREVIEW_GAP), r.top, r.right, r.bottom);
            glass_text(glass, self.menu_font, preview_labels()[mode as usize], &label, p.text, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        }
        if let Some(r) = l.default_btn {
            let fg = if self.pressed == Hit::DefaultApp {
                glass.round_rect_alpha(r, self.s(4), false, hover_tint, press_alpha);
                p.text
            } else if self.hover == Hit::DefaultApp {
                glass.round_rect_alpha(r, self.s(4), false, hover_tint, hover_alpha);
                p.text
            } else {
                p.text_inactive
            };
            glass_text(glass, self.tab_font, default_btn_label(), &r, fg, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_tabs_glass(
        &self,
        glass: &mut theme::GlassSurface,
        l: &Layout,
        tabs: &[TabView],
        active: usize,
        p: &Palette,
        surface_alpha: u8,
        hover_tint: u32,
        hover_alpha: u8,
    ) {
        let hovered_tab = match self.hover {
            Hit::Tab(i) | Hit::TabClose(i) => Some(i),
            _ => None,
        };
        for (k, &(i, r)) in l.tabs.iter().enumerate() {
            let is_active = i == active;
            let hovered = hovered_tab == Some(i);
            if is_active {
                glass.round_rect_alpha(r, self.s(TAB_RADIUS), true, p.surface, surface_alpha);
            } else if hovered {
                let hr = rect(r.left + self.s(2), r.top + self.s(2), r.right - self.s(2), r.bottom - self.s(4));
                glass.round_rect_alpha(hr, self.s(6), false, hover_tint, hover_alpha);
            } else {
                let next = l.tabs.get(k + 1).map(|t| t.0);
                if next.is_some_and(|n| n != active && Some(n) != hovered_tab) {
                    let y = (r.top + r.bottom) / 2;
                    glass.fill_alpha(&rect(r.right - 1, y - self.s(8), r.right, y + self.s(8)), p.separator, 90);
                }
            }
            let Some(tab) = tabs.get(i) else { continue };
            let close = self.tab_close_rect(&r);
            let title = rect(r.left + self.s(TAB_PAD), r.top, close.left - self.s(2), r.bottom);
            let fg = if is_active { p.text } else { p.text_secondary };
            glass_text(glass, self.tab_font, &tab.title, &title, fg, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
            if tab.modified && !hovered {
                let (cx, cy) = ((close.left + close.right) as f32 / 2.0, (close.top + close.bottom) as f32 / 2.0);
                glass.circle_alpha(cx, cy, self.s(3) as f32, fg, 255);
            } else {
                if self.hover == Hit::TabClose(i) {
                    let cr = rect(close.left + self.s(1), close.top + self.s(1), close.right - self.s(1), close.bottom - self.s(1));
                    glass.round_rect_alpha(cr, self.s(4), false, hover_tint, hover_alpha);
                }
                glass_glyph(glass, self.glyph_10, GLYPH_CLOSE, &close, fg);
            }
        }
    }

    pub fn pane_header_height(&self) -> i32 {
        self.s(PANE_HDR_H)
    }

/// The filter row under the pane header, at 96 DPI.
    pub fn pane_filter_height(&self) -> i32 {
        self.s(PANE_FILTER_H)
    }

    pub fn pane_switch_height(&self) -> i32 {
        self.s(PANE_SWITCH_H)
    }

    /// The parts of the switch row. The last two show in text mode only, but the
    /// first two keep their place in both modes.
    pub fn pane_switch_parts(&self, row: &RECT) -> [(PaneSwitch, RECT); 4] {
        let (pad, gap, tw) = (self.s(8), self.s(2), self.s(26));
        let (top, bottom) = (row.top + self.s(4), (row.bottom - self.s(1)).max(row.top + self.s(4)));
        let left = row.left + pad;
        let right = (row.right - pad).max(left);
        let toggles = (right - 2 * tw - gap).max(left);
        let w = ((toggles - self.s(6) - left - gap) / 2).clamp(0, self.s(100));
        [
            (PaneSwitch::Names, rect(left, top, left + w, bottom)),
            (PaneSwitch::Text, rect(left + w + gap, top, left + 2 * w + gap, bottom)),
            (PaneSwitch::Case, rect(toggles, top, (toggles + tw).min(right), bottom)),
            (PaneSwitch::Regex, rect((right - tw).max(toggles), top, right, bottom)),
        ]
    }

    pub fn pane_switch_hit(&self, row: &RECT, text: bool, x: i32, y: i32) -> Option<PaneSwitch> {
        let shows = |p: PaneSwitch| text || matches!(p, PaneSwitch::Names | PaneSwitch::Text);
        self.pane_switch_parts(row).into_iter().find(|&(p, r)| shows(p) && contains(&r, x, y)).map(|(p, _)| p)
    }

    fn draw_pane_switch(&self, c: &mut Canvas, local: &RECT, look: SwitchLook) {
        let p = theme::palette();
        let tr = crate::i18n::tr();
        c.fill(local, p.surface);
        for (part, r) in self.pane_switch_parts(local) {
            let (label, on) = match part {
                PaneSwitch::Names => (tr.explorer_mode_names, !look.text),
                PaneSwitch::Text => (tr.explorer_mode_text, look.text),
                PaneSwitch::Case => ("Aa", look.case),
                PaneSwitch::Regex => (".*", look.regex),
            };
            let toggle = matches!(part, PaneSwitch::Case | PaneSwitch::Regex);
            if r.right <= r.left || (toggle && !look.text) {
                continue;
            }
            if on || look.hover == Some(part) {
                c.round(r, self.s(4), p.hover, p.surface);
            }
            if on && !toggle {
                c.fill(&rect(r.left + self.s(8), r.bottom - self.s(2), (r.right - self.s(8)).max(r.left + self.s(8)), r.bottom), p.accent);
            }
            let color = if on && toggle { p.accent } else if on || look.hover == Some(part) { p.text } else { p.text_secondary };
            c.text(self.tab_font, label, &r, color);
        }
    }

    /// The switch between file names and text, with Match case and Regex at the right.
    pub fn paint_pane_switch(&mut self, hdc: HDC, row: &RECT, look: SwitchLook) {
        let (w, h) = (row.right - row.left, row.bottom - row.top);
        if w <= 0 || h <= 0 {
            return;
        }
        let local = rect(0, 0, w, h);
        if theme::has_backdrop() {
            let mut cache = std::mem::replace(&mut self.glass_switch, theme::GlassCache::empty());
            let drawn = cache.acquire(hdc, w, h).map(|glass| {
                self.draw_pane_switch(&mut Canvas::Glass(glass), &local, look);
                glass.blit_to(hdc, row.left, row.top);
            });
            self.glass_switch = cache;
            if drawn.is_some() {
                return;
            }
        }
        unsafe {
            let mem = self.back_switch.ensure(hdc, w, h);
            if mem.is_null() {
                return;
            }
            SetBkMode(mem, TRANSPARENT as i32);
            self.draw_pane_switch(&mut Canvas::Gdi(mem), &local, look);
            BitBlt(hdc, row.left, row.top, w, h, mem, 0, 0, SRCCOPY);
        }
    }

    /// The parts of the filter row: the drawn box, the place of the EDIT control,
    /// and the clear button at the right end of the box.
    pub fn pane_filter_parts(&self, row: &RECT) -> (RECT, RECT, RECT) {
        let pad = self.s(8);
        let left = row.left + pad;
        let right = (row.right - pad).max(left);
        let bx = rect(left, row.top + self.s(4), right, (row.bottom - self.s(4) - 1).max(row.top));
        let icon_w = self.s(26).min(bx.right - bx.left);
        let clear = rect((bx.right - self.s(26)).max(bx.left + icon_w), bx.top, bx.right, bx.bottom);
        let eh = self.s(20).min(bx.bottom - bx.top);
        let ey = bx.top + (bx.bottom - bx.top - eh) / 2;
        let edit = rect(bx.left + icon_w, ey, clear.left.max(bx.left + icon_w), ey + eh);
        (bx, edit, clear)
    }

    /// The filter row: a rounded box with a search glyph, an accent line when it
    /// has the focus, and a clear button when it holds text. The EDIT control
    /// paints the text over it. pattern: the box of the file names of a text search.
    pub fn paint_pane_filter(&mut self, hdc: HDC, row: &RECT, has_text: bool, focused: bool, pattern: bool) {
        let icon = if pattern { GLYPH_FILTER } else { GLYPH_SEARCH };
        let w = row.right - row.left;
        let h = row.bottom - row.top;
        if w <= 0 || h <= 0 {
            return;
        }
        let p = theme::palette();
        let field = theme::field_color();
        let local = rect(0, 0, w, h);
        let (bx, _, clear) = self.pane_filter_parts(&local);
        let inner = rect(bx.left + 1, bx.top + 1, bx.right - 1, bx.bottom - 1);
        let accent = rect(bx.left + self.s(3), bx.bottom - self.s(2), bx.right - self.s(3), bx.bottom);
        let search = rect(bx.left, bx.top, bx.left + self.s(26), bx.bottom);
        let radius = self.s(4);
        if theme::has_backdrop() {
            let mut cache = std::mem::replace(&mut self.glass_filter, theme::GlassCache::empty());
            if let Some(glass) = cache.acquire(hdc, w, h) {
                glass.fill_alpha(&local, p.surface, 255);
                glass.fill_alpha(&rect(0, h - 1, w, h), p.line, 255);
                if bx.right - bx.left > 2 && bx.bottom - bx.top > 2 {
                    glass.round_rect_alpha(bx, radius, false, p.separator, 255);
                    glass.round_rect_alpha(inner, radius - 1, false, field, 255);
                    if focused {
                        glass.fill_alpha(&accent, p.accent, 255);
                    }
                    glass_glyph(glass, self.glyph_12, icon, &search, p.text_secondary);
                    if has_text {
                        glass_glyph(glass, self.glyph_10, GLYPH_CLOSE, &clear, p.text_secondary);
                    }
                }
                glass.blit_to(hdc, row.left, row.top);
                self.glass_filter = cache;
                return;
            }
            self.glass_filter = cache;
        }
        unsafe {
            let mem = self.back_filter.ensure(hdc, w, h);
            if mem.is_null() {
                return;
            }
            SetBkMode(mem, TRANSPARENT as i32);
            theme::fill(mem, &local, p.surface);
            theme::fill(mem, &rect(0, h - 1, w, h), p.line);
            if bx.right - bx.left > 2 && bx.bottom - bx.top > 2 {
                theme::round_rect(mem, bx, radius, false, p.separator, p.surface);
                theme::round_rect(mem, inner, radius - 1, false, field, p.separator);
                if focused {
                    theme::fill(mem, &accent, p.accent);
                }
                glyph(mem, self.glyph_12, icon, &search, p.text_secondary);
                if has_text {
                    glyph(mem, self.glyph_10, GLYPH_CLOSE, &clear, p.text_secondary);
                }
            }
            BitBlt(hdc, row.left, row.top, w, h, mem, 0, 0, SRCCOPY);
        }
    }

    pub fn pane_header_buttons(&self, header: &RECT) -> [(PaneHeaderBtn, RECT); 4] {
        let sz = self.s(22);
        let gap = self.s(2);
        let pad_r = self.s(4);
        let y0 = header.top + ((header.bottom - header.top) - sz) / 2;
        let y1 = y0 + sz;
        let btns = [PaneHeaderBtn::More, PaneHeaderBtn::CollapseAll, PaneHeaderBtn::NewFolder, PaneHeaderBtn::NewFile];
        let mut right = header.right - pad_r;
        let mut out = [(PaneHeaderBtn::NewFile, rect(0, 0, 0, 0)); 4];
        for (i, b) in btns.iter().enumerate() {
            let r = rect(right - sz, y0, right, y1);
            out[3 - i] = (*b, r);
            right = r.left - gap;
        }
        out
    }

    /// A header button is drawn only when its left edge clears the title
    /// margin, so at narrow pane widths the leftmost buttons are not
    /// rendered. Hit-testing and hover must use this same rule, or an
    /// invisible button would still consume clicks over the title area.
    fn pane_header_visible(&self, header: &RECT, r: &RECT) -> bool {
        r.left >= header.left + self.s(10)
    }

    pub fn pane_header_hit(&self, header: &RECT, x: i32, y: i32) -> Option<PaneHeaderBtn> {
        if !contains(header, x, y) {
            return None;
        }
        self.pane_header_buttons(header)
            .into_iter()
            .find(|(_, r)| self.pane_header_visible(header, r) && contains(r, x, y))
            .map(|(b, _)| b)
    }

    pub fn paint_pane_header(&mut self, hdc: HDC, header: &RECT, title: &str, hover: Option<PaneHeaderBtn>, pressed: Option<PaneHeaderBtn>) {
        let w = header.right - header.left;
        let h = header.bottom - header.top;
        if w <= 0 || h <= 0 {
            return;
        }
        let p = theme::palette();
        let local = rect(0, 0, w, h);
        if theme::has_backdrop() {
            // Split-borrow via take-out: painting reads &self (buttons,
            // fonts) while the cached surface is &mut glass_pane.
            let mut cache = std::mem::replace(&mut self.glass_pane, theme::GlassCache::empty());
            if let Some(glass) = cache.acquire(hdc, w, h) {
                glass.fill_alpha(&local, p.surface, 255);
                glass.fill_alpha(&rect(0, h - 1, w, h), p.line, 255);
                let btns = self.pane_header_buttons(&local);
                let title_r = rect(self.s(10), 0, (btns[0].1.left - self.s(4)).max(self.s(10)), h - 1);
                let tab_font = self.tab_font;
                glass_text(glass, tab_font, title, &title_r, p.text, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
                for (btn, r) in btns {
                    if !self.pane_header_visible(&local, &r) {
                        continue;
                    }
                    if pressed == Some(btn) {
                        glass.round_rect_alpha(r, self.s(4), false, p.pressed, 255);
                    } else if hover == Some(btn) {
                        glass.round_rect_alpha(r, self.s(4), false, p.hover, 255);
                    }
                    let g = match btn {
                        PaneHeaderBtn::NewFile => GLYPH_NEW_FILE,
                        PaneHeaderBtn::NewFolder => GLYPH_NEW_FOLDER,
                        PaneHeaderBtn::CollapseAll => GLYPH_COLLAPSE_ALL,
                        PaneHeaderBtn::More => GLYPH_MORE,
                    };
                    let fg = if hover == Some(btn) || pressed == Some(btn) { p.text } else { p.text_secondary };
                    let glyph_font = self.glyph_12;
                    glass_glyph(glass, glyph_font, g, &r, fg);
                }
                glass.blit_to(hdc, header.left, header.top);
                self.glass_pane = cache;
                return;
            }
            self.glass_pane = cache;
        }
        unsafe {
            let mem = self.back_pane.ensure(hdc, w, h);
            if mem.is_null() { return; }
            SetBkMode(mem, TRANSPARENT as i32);
            theme::fill(mem, &local, p.surface);
            theme::fill(mem, &rect(0, h - 1, w, h), p.line);

            let btns = self.pane_header_buttons(&local);
            let title_r = rect(self.s(10), 0, (btns[0].1.left - self.s(4)).max(self.s(10)), h - 1);
            text(mem, self.tab_font, title, &title_r, p.text, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);

            for (btn, r) in btns {
                if !self.pane_header_visible(&local, &r) {
                    continue;
                }
                if pressed == Some(btn) {
                    theme::round_rect(mem, r, self.s(4), false, p.pressed, p.surface);
                } else if hover == Some(btn) {
                    theme::round_rect(mem, r, self.s(4), false, p.hover, p.surface);
                }
                let g = match btn {
                    PaneHeaderBtn::NewFile => GLYPH_NEW_FILE,
                    PaneHeaderBtn::NewFolder => GLYPH_NEW_FOLDER,
                    PaneHeaderBtn::CollapseAll => GLYPH_COLLAPSE_ALL,
                    PaneHeaderBtn::More => GLYPH_MORE,
                };
                let fg = if hover == Some(btn) || pressed == Some(btn) { p.text } else { p.text_secondary };
                glyph(mem, self.glyph_12, g, &r, fg);
            }

            BitBlt(hdc, header.left, header.top, w, h, mem, 0, 0, SRCCOPY);
        }
    }

    fn paint_tabs(&self, hdc: HDC, l: &Layout, tabs: &[TabView], active: usize, p: &Palette) {
        let hovered_tab = match self.hover {
            Hit::Tab(i) | Hit::TabClose(i) => Some(i),
            _ => None,
        };
        for (k, &(i, r)) in l.tabs.iter().enumerate() {
            let is_active = i == active;
            let hovered = hovered_tab == Some(i);
            let bg = if is_active {
                theme::round_rect(hdc, r, self.s(TAB_RADIUS), true, p.surface, p.strip);
                p.surface
            } else if hovered {
                let hr = rect(r.left + self.s(2), r.top + self.s(2), r.right - self.s(2), r.bottom - self.s(4));
                theme::round_rect(hdc, hr, self.s(6), false, p.tab_hover, p.strip);
                p.tab_hover
            } else {
                // Thin divider between two resting tabs.
                let next = l.tabs.get(k + 1).map(|t| t.0);
                if next.is_some_and(|n| n != active && Some(n) != hovered_tab) {
                    let y = (r.top + r.bottom) / 2;
                    theme::fill(hdc, &rect(r.right - 1, y - self.s(8), r.right, y + self.s(8)), p.separator);
                }
                p.strip
            };
            let Some(tab) = tabs.get(i) else { continue };
            let close = self.tab_close_rect(&r);
            let title = rect(r.left + self.s(TAB_PAD), r.top, close.left - self.s(2), r.bottom);
            let fg = if is_active { p.text } else { p.text_secondary };
            text(hdc, self.tab_font, &tab.title, &title, fg, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
            if tab.modified && !hovered {
                let (cx, cy) = ((close.left + close.right) as f32 / 2.0, (close.top + close.bottom) as f32 / 2.0);
                theme::circle(hdc, cx, cy, 3.25 * self.dpi as f32 / 96.0, p.text_secondary, bg);
            } else if is_active || hovered {
                if self.hover == Hit::TabClose(i) {
                    let cr = rect(close.left + self.s(2), close.top + self.s(2), close.right - self.s(2), close.bottom - self.s(2));
                    theme::round_rect(hdc, cr, self.s(4), false, p.hover, bg);
                }
                glyph(hdc, self.glyph_10, GLYPH_CLOSE, &close, fg);
            }
        }
    }
}

/// Encode s to UTF-16 with a 128-unit stack buffer fast path (normal
/// tab/menu/header strings allocate nothing); heap is used only beyond 128
/// units. The returned slice borrows buf or heap, whichever held the result.
fn encode_text<'a>(s: &str, buf: &'a mut [u16; 128], heap: &'a mut Vec<u16>) -> &'a [u16] {
    let mut it = s.encode_utf16();
    let mut n = 0usize;
    for u in &mut it {
        if n == buf.len() {
            heap.clear();
            heap.extend_from_slice(&buf[..n]);
            heap.push(u);
            heap.extend(it);
            return heap;
        }
        buf[n] = u;
        n += 1;
    }
    &buf[..n]
}

fn text(hdc: HDC, font: HFONT, s: &str, r: &RECT, color: u32, flags: u32) {
    let mut buf = [0u16; 128];
    let mut heap: Vec<u16> = Vec::new();
    let t: &[u16] = encode_text(s, &mut buf, &mut heap);
    if t.is_empty() {
        return; // an empty slice pointer may be dangling; DrawText may still touch it
    }
    unsafe {
        let old = SelectObject(hdc, font);
        SetTextColor(hdc, color);
        let mut rc = *r;
        DrawTextW(hdc, t.as_ptr(), t.len() as i32, &mut rc, flags);
        SelectObject(hdc, old);
    }
}

fn glyph(hdc: HDC, font: HFONT, code: u16, r: &RECT, color: u32) {
    unsafe {
        let old = SelectObject(hdc, font);
        SetTextColor(hdc, color);
        let mut rc = *r;
        DrawTextW(hdc, &code, 1, &mut rc, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        SelectObject(hdc, old);
    }
}

fn glass_text(glass: &mut theme::GlassSurface, font: HFONT, s: &str, r: &RECT, color: u32, flags: u32) {
    let mut buf = [0u16; 128];
    let mut heap: Vec<u16> = Vec::new();
    let t: &[u16] = encode_text(s, &mut buf, &mut heap);
    glass.draw_text(font, t, r, color, flags);
}

fn glass_glyph(glass: &mut theme::GlassSurface, font: HFONT, code: u16, r: &RECT, color: u32) {
    glass.draw_text(font, &[code], r, color, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
}

/// Formats a tab title for a Win32 popup menu item: prefixes `*` when modified
/// and escapes `&` as `&&` so filenames containing ampersands do not become mnemonics.
pub fn format_tab_menu_label(title: &str, modified: bool) -> String {
    let escaped = title.replace('&', "&&");
    if modified {
        format!("*{escaped}")
    } else {
        escaped
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pane_filter_parts_fit_the_row_at_each_dpi() {
        for dpi in [96, 144, 192] {
            let c = Chrome::new(dpi);
            let row = rect(0, 100, 240, 100 + c.pane_filter_height());
            let (bx, edit, clear) = c.pane_filter_parts(&row);
            assert!(bx.left >= row.left && bx.right <= row.right && bx.top >= row.top && bx.bottom <= row.bottom, "box in row at {dpi}");
            assert!(edit.left > bx.left && edit.right <= clear.left && edit.top >= bx.top && edit.bottom <= bx.bottom, "edit in box at {dpi}");
            assert!(clear.right == bx.right && clear.right - clear.left >= c.s(20), "clear button at {dpi}");
        }
        // A very narrow pane never gives negative sizes.
        let c = Chrome::new(96);
        let (bx, edit, clear) = c.pane_filter_parts(&rect(0, 0, 20, c.pane_filter_height()));
        assert!(bx.right >= bx.left && edit.right >= edit.left && clear.right >= clear.left);
    }

    #[test]
    fn pane_switch_fits_and_shows_its_toggles_in_text_mode_only() {
        for (dpi, w) in [(96, 160), (96, 240), (192, 480), (96, 20)] {
            let c = Chrome::new(dpi);
            let row = rect(0, 10, w, 10 + c.pane_switch_height());
            let parts = c.pane_switch_parts(&row);
            assert!(parts.iter().all(|(_, r)| r.left <= r.right && r.right <= row.right && r.bottom <= row.bottom), "{dpi} {w}");
            assert!(w < 100 || parts.windows(2).all(|p| p[0].1.right <= p[1].1.left && p[1].1.left < p[1].1.right), "{dpi} {w}");
        }
        let c = Chrome::new(96);
        let row = rect(0, 0, 240, c.pane_switch_height());
        assert_eq!(c.pane_switch_hit(&row, true, 225, 14), Some(PaneSwitch::Regex));
        assert_eq!(c.pane_switch_hit(&row, false, 225, 14), None);
        assert_eq!(c.pane_switch_hit(&row, false, 20, 14), Some(PaneSwitch::Names));
    }

    #[test]
    fn pane_header_buttons_are_ordered_and_hit_tested() {
        let c = Chrome::new(96);
        let hdr = rect(0, 74, 240, 74 + c.pane_header_height());
        let btns = c.pane_header_buttons(&hdr);
        assert_eq!(btns[0].0, PaneHeaderBtn::NewFile);
        assert_eq!(btns[1].0, PaneHeaderBtn::NewFolder);
        assert_eq!(btns[2].0, PaneHeaderBtn::CollapseAll);
        assert_eq!(btns[3].0, PaneHeaderBtn::More);
        for w in btns.windows(2) {
            assert!(w[0].1.right < w[1].1.left);
        }
        for (btn, r) in btns {
            assert_eq!(c.pane_header_hit(&hdr, (r.left + r.right) / 2, (r.top + r.bottom) / 2), Some(btn));
        }
        assert_eq!(c.pane_header_hit(&hdr, 10, 88), None);
        assert_eq!(c.pane_header_hit(&hdr, 200, 10), None);
    }

    #[test]
    fn narrow_pane_header_hides_leftmost_buttons_and_hit_test() {
        let c = Chrome::new(96);
        // Buttons are laid out from the right edge: NewFile, NewFolder,
        // CollapseAll, More. A button shows only when its left edge clears
        // s(10) (10 px at 96 DPI); paint and hit-testing share that rule.
        for width in [60, 80, 100, 107, 108, 240] {
            let hdr = rect(0, 74, width, 74 + c.pane_header_height());
            let y = (hdr.top + hdr.bottom) / 2;
            for (btn, r) in c.pane_header_buttons(&hdr) {
                let visible = c.pane_header_visible(&hdr, &r);
                // Centre of the button rect (clamped into the header so the
                // point is inside the header even when the rect hangs off
                // the left edge at very narrow widths).
                let x = ((r.left + r.right) / 2).clamp(hdr.left, hdr.right - 1);
                let hit = c.pane_header_hit(&hdr, x, y);
                if visible {
                    assert_eq!(hit, Some(btn), "width {width}: {btn:?} is visible and must hit at its centre");
                } else {
                    assert_ne!(hit, Some(btn), "width {width}: hidden {btn:?} must never hit");
                }
            }
        }
        // Boundary at 96 DPI: NewFile (leftmost) left edge is width - 98,
        // so it shows from width 108 and hides at 107; centre must miss.
        let hdr107 = rect(0, 74, 107, 74 + c.pane_header_height());
        let nf = c.pane_header_buttons(&hdr107)[0].1;
        let y = (nf.top + nf.bottom) / 2;
        assert_eq!(c.pane_header_hit(&hdr107, (nf.left + nf.right) / 2, y), None);
        let hdr108 = rect(0, 74, 108, 74 + c.pane_header_height());
        let nf108 = c.pane_header_buttons(&hdr108)[0].1;
        let y108 = (nf108.top + nf108.bottom) / 2;
        assert_eq!(c.pane_header_hit(&hdr108, (nf108.left + nf108.right) / 2, y108), Some(PaneHeaderBtn::NewFile));
        // A hidden button overlapping the title area must not swallow a
        // click at a point inside the header (width 60: NewFile spans
        // x -38..-16 and NewFolder -14..8, both hidden; x=4 hits nothing).
        let hdr60 = rect(0, 74, 60, 74 + c.pane_header_height());
        assert_eq!(c.pane_header_hit(&hdr60, 4, (hdr60.top + hdr60.bottom) / 2), None);
    }

    #[test]
    fn format_tab_menu_label_escapes_ampersand_and_marks_modified() {
        assert_eq!(format_tab_menu_label("notes.txt", false), "notes.txt");
        assert_eq!(format_tab_menu_label("notes.txt", true), "*notes.txt");
        assert_eq!(format_tab_menu_label("R&D Plan.md", false), "R&&D Plan.md");
        assert_eq!(format_tab_menu_label("A&B", true), "*A&&B");
    }

    #[test]
    fn tab_list_button_sits_right_of_new_tab_and_hits_cleanly() {
        let mut chrome = Chrome::new(96);
        let l = chrome.layout(900, 3, 1);
        assert!(l.tab_list.left > l.new_tab.right, "tab_list must sit right of new_tab");
        assert!(l.tab_list.right < l.buttons[0].left, "tab_list must not overlap caption buttons");
        let nx = (l.new_tab.left + l.new_tab.right) / 2;
        let ny = (l.new_tab.top + l.new_tab.bottom) / 2;
        assert_eq!(chrome.hit(&l, nx, ny), Hit::NewTab);
        let tx = (l.tab_list.left + l.tab_list.right) / 2;
        let ty = (l.tab_list.top + l.tab_list.bottom) / 2;
        assert_eq!(chrome.hit(&l, tx, ty), Hit::TabList);
    }

    #[test]
    fn tab_list_button_fits_without_overlapping_caption_when_tabs_overflow() {
        let mut chrome = Chrome::new(96);
        let l = chrome.layout(600, 20, 10);
        assert!(l.tab_list.left > l.new_tab.right);
        assert!(l.tab_list.right <= l.buttons[0].left);
    }

    #[test]
    fn glass_chrome_leaves_drag_strip_transparent_and_renders_opaque_text() {
        let mut chrome = Chrome::new(96);
        let w = 800;
        let h = chrome.top_height();
        let l = chrome.layout(w, 2, 0);
        let tabs = [
            TabView { title: "README.md".into(), modified: false },
            TabView { title: "notes.txt".into(), modified: true },
        ];
        unsafe {
            let hdc = GetDC(std::ptr::null_mut());
            let mut glass = theme::GlassSurface::new(hdc, w, h).expect("glass surface");
            chrome.render_glass(&mut glass, &l, w, &tabs, 0, true, false);
            let px = glass.pixels();
            // Empty drag area in the tab strip (between tab_list and caption buttons) must stay transparent (alpha = 0).
            let drag_x = ((l.tab_list.right + l.buttons[0].left) / 2) as usize;
            let drag_y = 8usize;
            assert_eq!(px[drag_y * w as usize + drag_x] >> 24, 0, "drag strip must stay transparent for DWM backdrop");
            // Menu bar row must have translucent non-zero alpha (< 255) so backdrop breathes through.
            let menu_y = (h - 4) as usize;
            let menu_alpha = px[menu_y * w as usize + drag_x] >> 24;
            assert!(menu_alpha > 100 && menu_alpha < 255, "menu bar should be translucent, got alpha={menu_alpha}");
            // Active tab region must contain non-zero alpha pixels from tab surface and text.
            let active_r = l.tabs[0].1;
            let mid_x = ((active_r.left + active_r.right) / 2) as usize;
            let mid_y = ((active_r.top + active_r.bottom) / 2) as usize;
            assert!(px[mid_y * w as usize + mid_x] >> 24 > 100, "active tab should have visible alpha");
            ReleaseDC(std::ptr::null_mut(), hdc);
        }
    }

    #[test]
    fn drop_releases_gdi_fonts() {
        use windows_sys::Win32::Graphics::Gdi::GetObjectW;
        let mut chrome = Chrome::new(96);
        let fonts = [chrome.menu_font, chrome.tab_font, chrome.glyph_10, chrome.glyph_12, chrome.glyph_16];
        for f in fonts {
            assert!(!f.is_null());
            assert_ne!(unsafe { GetObjectW(f, 0, std::ptr::null_mut()) }, 0, "font handle must be live while Chrome is alive");
        }
        chrome.release_handles();
        for f in [chrome.menu_font, chrome.tab_font, chrome.glyph_10, chrome.glyph_12, chrome.glyph_16] {
            assert!(f.is_null(), "Chrome::release_handles must clear HFONT fields");
        }
        assert!(chrome.icon.is_null(), "Chrome::release_handles must clear HICON field");
    }

    #[test]
    fn pin_glyph_shows_the_state_and_the_click_action() {
        assert_eq!(pin_glyph(false, false), GLYPH_PIN);
        assert_eq!(pin_glyph(false, true), GLYPH_PIN);
        assert_eq!(pin_glyph(true, false), GLYPH_PINNED);
        assert_eq!(pin_glyph(true, true), GLYPH_UNPIN);
        assert_ne!(GLYPH_PIN, GLYPH_PINNED);
    }

    #[test]
    fn pin_button_layout_hits_and_never_crowds_out_preview() {
        let mut chrome = Chrome::new(96);
        chrome.pane = Some(false);
        chrome.line_numbers = Some(false);
        chrome.preview = Some(ModeButton::MarkdownPreview);
        // Unsaved tab: pin hidden.
        chrome.pin = None;
        let l0 = chrome.layout(952, 2, 0);
        assert!(l0.pin.is_none());
        assert!(l0.preview.is_some());

        // Saved tab on normal width: Pin, Preview, LineNumbers, SplitView, Settings all fit with zero overlap.
        chrome.pin = Some(false);
        let l1 = chrome.layout(952, 2, 0);
        let pr = l1.preview.expect("preview should fit");
        let pin = l1.pin.expect("pin should fit");
        let ln = l1.line_numbers.expect("line numbers should fit");
        let sp = l1.split_view.expect("split view should fit");
        let st = l1.menus[SETTINGS_MENU];
        assert!(pin.right < pr.left, "pin must be left of preview");
        assert!(pr.right < ln.left, "preview must be left of line numbers");
        assert!(ln.right < sp.left, "line numbers must be left of split view");
        assert!(sp.right < st.left, "split view must be left of settings");
        assert_eq!(chrome.hit(&l1, (pin.left + pin.right) / 2, (pin.top + pin.bottom) / 2), Hit::Pin);

        // Narrow window: Pin yields so Preview still fits cleanly.
        let view_right = l1.menus[SETTINGS_MENU - 1].right;
        let pr_w = pr.right - pr.left;
        let narrow_w = view_right + pr_w + 36 + 36 + 44 + 8 * 5 + 4;
        let l2 = chrome.layout(narrow_w, 2, 0);
        assert!(l2.preview.is_some(), "preview must not be crowded out by pin");
    }

    /// Issue #124: every button of the tab strip and the menu bar, File, Edit
    /// and View included, has a two-line tooltip in English and in Chinese, and
    /// the hit at its center finds it.
    #[test]
    fn every_chrome_button_has_a_localized_tooltip() {
        use crate::i18n::{strings_for, Lang};
        let mut chrome = Chrome::new(96);
        chrome.pane = Some(false);
        chrome.auto_complete = Some(true);
        chrome.command_search = true;
        chrome.word_wrap = Some(false);
        chrome.line_numbers = Some(true);
        chrome.preview = Some(ModeButton::MarkdownPreview);
        chrome.pin = Some(false);
        chrome.show_default_btn = true;
        let l = chrome.layout(1400, 2, 0);
        let center = |r: RECT| ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        let (tab0, tab0_rect) = l.tabs[0];
        let buttons = [
            Hit::NewTab,
            Hit::TabList,
            Hit::TabClose(tab0),
            Hit::Menu(0),
            Hit::Menu(1),
            Hit::Menu(2),
            Hit::Menu(SETTINGS_MENU),
            Hit::Preview,
            Hit::AutoComplete,
            Hit::CommandSearch,
            Hit::WordWrap,
            Hit::LineNumbers,
            Hit::SplitView,
            Hit::Pin,
            Hit::DefaultApp,
            Hit::Pane,
        ];
        for lang in crate::i18n::ALL {
            let s = strings_for(lang);
            for hit in buttons {
                let r = chrome.button_rect(&l, hit).unwrap_or_else(|| panic!("{hit:?} must show at 1400 px"));
                let (x, y) = center(r);
                assert_eq!(chrome.hit(&l, x, y), hit, "the center of {hit:?} hits it");
                let tip = chrome.tooltip(s, hit).unwrap_or_else(|| panic!("{lang:?}: {hit:?} has no tooltip"));
                for line in [tip.title.as_str(), tip.text] {
                    assert!(!line.trim().is_empty() && !line.contains(['&', '\t', '\n']), "{lang:?} {hit:?}: {tip:?}");
                }
                assert_eq!(tip.joined().lines().count(), 2, "{lang:?} {hit:?}: two lines");
            }
            assert_eq!(chrome.tooltip(s, Hit::Tab(tab0)), None);
            assert_eq!(chrome.tooltip(s, Hit::Caption), None);
            assert_eq!(chrome.tooltip(s, Hit::Close), None);
        }
        let (cx, cy) = center(chrome.button_rect(&l, Hit::TabClose(tab0)).unwrap());
        assert!(contains(&tab0_rect, cx, cy), "the close button is inside its tab");
        chrome.preview = None;
        assert_eq!(chrome.tooltip(strings_for(Lang::En), Hit::Preview), None);
    }

    /// The menus show no tooltip while a menu is open (a click or the Alt key
    /// opened it), and show it again when it closes.
    #[test]
    fn menu_tooltips_hide_while_a_menu_is_open() {
        let s = crate::i18n::strings_for(crate::i18n::Lang::En);
        let mut chrome = Chrome::new(96);
        for open in [0, 2, SETTINGS_MENU] {
            chrome.open_menu = Some(open);
            for m in 0..=SETTINGS_MENU {
                assert_eq!(chrome.tooltip(s, Hit::Menu(m)), None, "menu {m} while menu {open} is open");
            }
            assert!(chrome.tooltip(s, Hit::NewTab).is_some(), "the other buttons keep theirs");
        }
        chrome.open_menu = None;
        assert_eq!(chrome.tooltip(s, Hit::Menu(0)).map(|t| t.title).as_deref(), Some("File (Alt+F)"));
    }

    /// The exact text that the owner approved on 2026-12-20, by button and state.
    /// The 5 non-Markdown mode buttons also show Ctrl+Shift+M: IDM_PREVIEW
    /// toggles the image and table views too, and the approved text had no key.
    #[test]
    fn chrome_tooltips_show_the_approved_text() {
        use crate::i18n::{strings_for, Lang};
        let approved: &[(&str, &str, &str, &str, &str)] = &[
            ("Pane", "Folder pane (Ctrl+B)", "Show or hide the list of files in this folder.", "文件夹面板 (Ctrl+B)", "显示或隐藏此文件夹中的文件列表。"),
            ("NewTab", "New tab (Ctrl+N)", "Open an empty tab for a new document.", "新建标签页 (Ctrl+N)", "打开一个空白标签页，用于新文档。"),
            ("TabList", "Tab list", "See every open tab and jump to one.", "标签页列表", "查看所有打开的标签页，并跳转到其中一个。"),
            ("TabClose", "Close tab (Ctrl+W)", "Close this tab. If it has unsaved changes, you are asked to save first.", "关闭标签页 (Ctrl+W)", "关闭此标签页。如有未保存的更改，会先询问是否保存。"),
            ("File", "File (Alt+F)", "New, open, save, print and recent files.", "文件 (Alt+F)", "新建、打开、保存、打印和最近使用的文件。"),
            ("Edit", "Edit (Alt+E)", "Undo, cut, copy, paste, find and replace, and go to a line.", "编辑 (Alt+E)", "撤销、剪切、复制、粘贴、查找和替换，以及转到行。"),
            ("View", "View (Alt+V)", "Zoom, word wrap, line numbers, folder pane and preview.", "查看 (Alt+V)", "缩放、自动换行、行号、文件夹面板和预览。"),
            ("DefaultApp", "Set as default", "Make RE:Notepad open text files when you double-click them.", "设为默认应用", "双击文本文件时使用 RE:Notepad 打开。"),
            ("Pin", "Pin to jump list", "Keep this file in the taskbar jump list, so you can open it fast.", "固定到跳转列表", "将此文件保留在任务栏跳转列表中，方便快速打开。"),
            ("Unpin", "Unpin from jump list", "Remove this file from the taskbar jump list.", "从跳转列表取消固定", "将此文件从任务栏跳转列表中移除。"),
            ("AutoComplete", "Auto-complete", "Show the rest of a word in gray while you type. Tab takes it.", "自动补全", "输入时以灰色显示单词的其余部分，按 Tab 键采用。"),
            ("LineNumbers", "Line numbers", "Show or hide the numbers at the left of each line.", "行号", "显示或隐藏每行左侧的编号。"),
            ("SplitView", "Split view", "Show panes side by side, to compare or edit two places at once.", "分屏视图", "并排显示多个窗格，可同时对比或编辑两处内容。"),
            ("Settings", "Settings", "Theme, language, font, toolbar buttons and more.", "设置", "主题、语言、字体、工具栏按钮等。"),
            ("MarkdownPreview", "Preview (Ctrl+Shift+M)", "Show this Markdown file as a formatted page.", "预览 (Ctrl+Shift+M)", "将此 Markdown 文件显示为排版后的页面。"),
            ("MarkdownEdit", "Edit (Ctrl+Shift+M)", "Go back to editing the text of this file.", "编辑 (Ctrl+Shift+M)", "返回编辑此文件的文本。"),
            ("ViewCode", "View code (Ctrl+Shift+M)", "Show the source text of this file.", "查看代码 (Ctrl+Shift+M)", "显示此文件的源文本。"),
            ("ViewHex", "View hex (Ctrl+Shift+M)", "Show the raw bytes of this file in hexadecimal.", "查看十六进制 (Ctrl+Shift+M)", "以十六进制显示此文件的原始字节。"),
            ("ViewImage", "View image (Ctrl+Shift+M)", "Show this file as a picture.", "查看图片 (Ctrl+Shift+M)", "将此文件显示为图片。"),
            ("ViewTable", "View table (Ctrl+Shift+M)", "Show this file as a table with columns.", "查看表格 (Ctrl+Shift+M)", "将此文件显示为带列的表格。"),
            ("ViewRaw", "View raw (Ctrl+Shift+M)", "Show the plain text behind this view.", "查看原文 (Ctrl+Shift+M)", "显示此视图背后的纯文本。"),
        ];
        let mut chrome = Chrome::new(96);
        for &(name, en_title, en_text, zh_title, zh_text) in approved {
            chrome.pin = Some(name == "Unpin");
            let mode = [
                ("MarkdownPreview", ModeButton::MarkdownPreview),
                ("MarkdownEdit", ModeButton::MarkdownEdit),
                ("ViewCode", ModeButton::ViewCode),
                ("ViewHex", ModeButton::ViewHex),
                ("ViewImage", ModeButton::ViewImage),
                ("ViewTable", ModeButton::ViewTable),
                ("ViewRaw", ModeButton::ViewRaw),
            ]
            .iter()
            .find(|(n, _)| *n == name)
            .map(|&(_, m)| m);
            chrome.preview = mode;
            let hit = match name {
                "Pane" => Hit::Pane,
                "NewTab" => Hit::NewTab,
                "TabList" => Hit::TabList,
                "TabClose" => Hit::TabClose(0),
                "File" => Hit::Menu(0),
                "Edit" => Hit::Menu(1),
                "View" => Hit::Menu(2),
                "DefaultApp" => Hit::DefaultApp,
                "Pin" | "Unpin" => Hit::Pin,
                "AutoComplete" => Hit::AutoComplete,
                "LineNumbers" => Hit::LineNumbers,
                "SplitView" => Hit::SplitView,
                "Settings" => Hit::Menu(SETTINGS_MENU),
                _ => Hit::Preview,
            };
            for (lang, title, text) in [(Lang::En, en_title, en_text), (Lang::ZhCn, zh_title, zh_text)] {
                let tip = chrome.tooltip(strings_for(lang), hit).unwrap_or_else(|| panic!("{lang:?} {name}: no tooltip"));
                assert_eq!((tip.title.as_str(), tip.text), (title, text), "{lang:?} {name}");
            }
        }
    }

    /// Issue #125: a hidden Pin, Auto-complete, Line numbers or Split view button leaves the
    /// layout and the hit test, and the other buttons move right into its place.
    #[test]
    fn hidden_toolbar_buttons_leave_the_layout_and_the_hit_test() {
        let mut chrome = Chrome::new(96);
        chrome.pane = Some(false);
        chrome.preview = Some(ModeButton::MarkdownPreview);
        chrome.line_numbers = Some(true);
        chrome.auto_complete = Some(true);
        chrome.pin = Some(false);
        let all = chrome.layout(1200, 1, 0);
        let ac = all.auto_complete.unwrap();
        let (pin, ln, sp, pr) = (all.pin.unwrap(), all.line_numbers.unwrap(), all.split_view.unwrap(), all.preview.unwrap());

        chrome.split_btn = false;
        let l = chrome.layout(1200, 1, 0);
        assert!(l.split_view.is_none());
        assert_eq!(chrome.hit(&l, (sp.left + sp.right) / 2, (sp.top + sp.bottom) / 2), Hit::LineNumbers, "line numbers moves into the split view place");
        chrome.split_btn = true;

        chrome.line_numbers = None; // the app does this when the setting hides it
        let l = chrome.layout(1200, 1, 0);
        assert!(l.line_numbers.is_none());
        assert_eq!(chrome.hit(&l, (ln.left + ln.right) / 2, (ln.top + ln.bottom) / 2), Hit::AutoComplete);
        chrome.line_numbers = Some(true);

        chrome.auto_complete = None;
        let l = chrome.layout(1200, 1, 0);
        assert!(l.auto_complete.is_none());
        assert_eq!(chrome.hit(&l, (ac.left + ac.right) / 2, (ac.top + ac.bottom) / 2), Hit::Preview);
        chrome.auto_complete = Some(true);

        chrome.pin = None;
        let l = chrome.layout(1200, 1, 0);
        assert!(l.pin.is_none());
        assert_eq!(chrome.hit(&l, (pin.left + pin.right) / 2, (pin.top + pin.bottom) / 2), Hit::Nothing);
        let p = l.preview.unwrap();
        assert_eq!((p.left, p.right), (pr.left, pr.right), "preview stays where it was");

        chrome.split_btn = false;
        chrome.line_numbers = None;
        let l = chrome.layout(1200, 1, 0);
        assert!(l.pin.is_none() && l.line_numbers.is_none() && l.split_view.is_none());
        assert!(l.preview.unwrap().right < l.menus[SETTINGS_MENU].left, "preview sits left of the gear");
    }

    #[test]
    fn gdi_back_buffer_reuses_on_same_size_rebuilds_on_resize_and_releases_clean() {
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            assert!(!screen.is_null());
            let mut buf = GdiBackBuffer::empty();
            assert!(buf.is_empty());
            let dc1 = buf.ensure(screen, 64, 32);
            assert!(!dc1.is_null());
            assert!(!buf.old_bmp.is_null(), "original stock bitmap must be saved for restore");
            assert_eq!(GetCurrentObject(dc1, OBJ_BITMAP as u32), buf.bmp);
            assert_eq!(buf.size(), (64, 32));
            let bmp1 = buf.bmp;
            let dc2 = buf.ensure(screen, 64, 32);
            assert_eq!(dc2, dc1);
            assert_eq!(buf.bmp, bmp1, "same-size ensure must reuse the bitmap");
            let dc3 = buf.ensure(screen, 128, 48);
            assert!(!dc3.is_null());
            assert_eq!(buf.size(), (128, 48));
            assert_eq!(GetCurrentObject(dc3, OBJ_BITMAP as u32), buf.bmp);
            assert_ne!(GetObjectW(buf.bmp, 0, std::ptr::null_mut()), 0, "resized bitmap must be live");
            buf.release();
            assert!(buf.is_empty(), "release must clear every handle");
            assert_eq!(buf.size(), (0, 0));
            buf.release();
            assert!(buf.is_empty());
            ReleaseDC(std::ptr::null_mut(), screen);
            let screen2 = GetDC(std::ptr::null_mut());
            assert!(!screen2.is_null());
            let mut held = GdiBackBuffer::empty();
            assert!(!held.ensure(screen2, 16, 16).is_null());
            drop(held);
            ReleaseDC(std::ptr::null_mut(), screen2);
        }
    }

    #[test]
    fn text_stack_fast_path_matches_encode_utf16() {
        fn encode_via_stack(s: &str) -> Vec<u16> {
            let mut buf = [0u16; 128];
            let mut heap: Vec<u16> = Vec::new();
            encode_text(s, &mut buf, &mut heap).to_vec()
        }
        for s in ["", "File", "a".repeat(127).as_str(), "a".repeat(128).as_str(), "a".repeat(129).as_str(), "ab".repeat(100).as_str()] {
            let expect: Vec<u16> = s.encode_utf16().collect();
            assert_eq!(encode_via_stack(s), expect, "stack encode mismatch for len {}", s.chars().count());
        }
    }

}
