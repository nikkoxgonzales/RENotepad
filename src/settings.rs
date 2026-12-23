//! Persistent settings. Same value names Windows 10 Notepad keeps under
//! HKCU\Software\Microsoft\Notepad, but in our own key so the real Notepad
//! is never touched. In portable mode (`crate::portable`) the same names live in
//! `portable.ini`.

use crate::{portable, wide};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE,
    REG_DWORD, REG_MULTI_SZ, REG_OPTION_NON_VOLATILE, REG_SZ,
};

/// How many files File › Recent files keeps.
pub const RECENT_MAX: usize = 10;

const KEY: &str = r"Software\RENotepad";

/// Optional Windows 11 DWM system backdrop material.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Backdrop {
    #[default]
    None = 0,
    Mica = 1,
    Acrylic = 2,
}

impl Backdrop {
    pub fn from_dword(v: i32) -> Self {
        match v {
            1 => Backdrop::Mica,
            2 => Backdrop::Acrylic,
            _ => Backdrop::None,
        }
    }

    pub fn to_dword(self) -> i32 {
        self as i32
    }
}

/// Optional modal editing keybinding preset.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ModalMode {
    #[default]
    Off = 0,
    Vim = 1,
    Helix = 2,
}

impl ModalMode {
    pub fn from_dword(v: i32) -> Self {
        match v {
            1 => ModalMode::Vim,
            2 => ModalMode::Helix,
            _ => ModalMode::Off,
        }
    }

    pub fn to_dword(self) -> i32 {
        self as i32
    }

    pub fn is_enabled(self) -> bool {
        self != ModalMode::Off
    }
}

/// The Tab width choices (Settings › Tab width). 8 is classic Notepad.
pub const TAB_WIDTHS: [usize; 3] = [2, 4, 8];
pub const TAB_WIDTH_DEFAULT: usize = 8;

/// A saved Tab width, or None when it is not one of the choices.
pub fn tab_width_from(v: i32) -> Option<usize> {
    TAB_WIDTHS.iter().copied().find(|&w| w as i32 == v)
}

/// The text zoom, in percent.
pub const ZOOM_MIN: i32 = 10;
pub const ZOOM_MAX: i32 = 500;

pub const OPACITY_MIN: i32 = 40;
pub const OPACITY_MAX: i32 = 100;

/// Clamp window opacity percentage into [40, 100].
pub fn clamp_opacity(v: i32) -> i32 {
    v.clamp(OPACITY_MIN, OPACITY_MAX)
}

/// Convert clamped opacity percentage (40..=100) into a Win32 alpha byte (0..=255).
pub fn opacity_to_alpha(pct: i32) -> u8 {
    ((clamp_opacity(pct) as u32 * 255 + 50) / 100) as u8
}

/// Where the folder pane's root came from. An automatic root follows the file
/// that opens; a chosen root stays where the user put it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum RootKind {
    #[default]
    Automatic,
    Chosen,
}

/// The saved kind: a version before the setting has no value, so automatic.
fn root_kind(chosen: Option<i32>) -> RootKind {
    if chosen.unwrap_or(0) == 0 { RootKind::Automatic } else { RootKind::Chosen }
}

/// Test hook: RENOTEPAD_KEY replaces the key, so the UI tests never touch the
/// real settings or recent files.
pub(crate) fn key_path() -> String {
    std::env::var("RENOTEPAD_KEY").unwrap_or_else(|_| KEY.to_string())
}

/// True when running under an isolated test registry key (UI tests).
pub fn is_test_mode() -> bool {
    std::env::var_os("RENOTEPAD_KEY").is_some()
}

pub struct Settings {
    pub face: String,
    /// Tenths of a point, like ChooseFont's iPointSize.
    pub point_size: i32,
    pub weight: i32,
    pub italic: bool,
    pub charset: u8,
    pub wrap: bool,
    pub status_bar: bool,
    pub dark: bool,
    /// Ask GitHub for a newer release at startup.
    pub check_updates: bool,
    /// Format a minified `.json` file when it opens.
    pub format_json: bool,
    /// Color config files (JSON, .env, INI, TOML, .properties) in the editor (View › Syntax colors).
    pub syntax: bool,
    /// Show line numbers in a gutter left of the editor (View › Line numbers).
    pub line_numbers: bool,
    pub match_case: bool,
    pub wrap_around: bool,
    /// Find's Search mode, and ". matches newline" of its Regex mode.
    pub search_mode: crate::text::SearchMode,
    pub dot_newline: bool,
    pub search_up: bool,
    pub search: String,
    pub replace: String,
    pub window: Option<(i32, i32, i32, i32)>,
    pub maximized: bool,
    /// Page margins in thousandths of an inch: left, top, right, bottom.
    pub margins: [i32; 4],
    /// The folder pane shows (when its root exists).
    pub folder_pane: bool,
    /// Folder pane width at 96 DPI.
    pub folder_width: i32,
    pub folder_root: Option<String>,
    /// The root was picked on purpose and does not move to opened files.
    pub folder_root_kind: RootKind,
    /// The folder pane lists hidden and system items too.
    pub show_hidden: bool,
    /// Forward files opened from Explorer/CLI into an existing window's tabs.
    pub open_in_existing_window: bool,
    /// Periodically autosave unsaved tabs and restore the previous session on launch.
    pub autosave: bool,
    /// Interpolate mouse-wheel scrolling smoothly on editor and preview panes.
    pub smooth_scroll: bool,
    /// The menu bar shows the Pin to jump list button (Settings › Toolbar buttons).
    pub show_pin_btn: bool,
    /// The menu bar shows the Line numbers button (Settings › Toolbar buttons).
    pub show_line_numbers_btn: bool,
    /// The menu bar shows the Split view button (Settings › Toolbar buttons).
    pub show_split_btn: bool,
    /// Opt-in modal editing preset (Off / Vim / Helix).
    pub modal_mode: ModalMode,
    /// Optional Windows 11 backdrop (None / Mica / Acrylic).
    pub backdrop: Backdrop,
    /// Window opacity percentage (40..=100; 100 = opaque / layered off).
    pub opacity: i32,
    /// UI language preference (Auto / English / Simplified Chinese).
    pub language: crate::i18n::LangPref,
    /// Columns from one tab stop to the next (2, 4 or 8), in every editor,
    /// the status bar Col and printing. Also the indent width of spaces when
    /// a file shows no clear step (issue #123).
    pub tab_width: usize,
    /// A new empty tab indents with spaces (the last choice in the status bar
    /// indent menu). Off: tabs, like Notepad.
    pub indent_spaces: bool,
    /// View › Show whitespace: faint marks for tabs and spaces in the editors.
    pub show_whitespace: bool,
    /// View › Show arrows: `->` and the other typed arrows show as real arrows.
    pub show_arrows: bool,
    /// View › Auto-complete: the rest of a word in gray after the caret.
    pub auto_complete: bool,
    pub show_auto_complete_btn: bool,
    /// The Command search button (issue #142).
    pub show_command_search_btn: bool,
    /// The Word wrap button: off by default.
    pub show_word_wrap_btn: bool,
    /// The Folder pane button at the left of File.
    pub show_pane_btn: bool,
    /// The Preview / Edit button of a Markdown or Org file. The mode buttons of
    /// other files (image, table, RTF) stay.
    pub show_preview_btn: bool,
    /// Settings › Trim trailing whitespace on save. A file's .editorconfig
    /// trim_trailing_whitespace wins over it.
    pub trim_on_save: bool,
    /// The text zoom in percent that new tabs start with: the last one the user set.
    pub zoom: i32,
    /// The Layers panel of the image editor is open.
    pub layers_panel: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            face: "Consolas".into(),
            point_size: 110,
            weight: 400,
            italic: false,
            charset: 1, // DEFAULT_CHARSET
            wrap: false,
            status_bar: true,
            dark: true,
            check_updates: true,
            format_json: true,
            syntax: true,
            line_numbers: true,
            match_case: false,
            wrap_around: false,
            search_mode: crate::text::SearchMode::Normal,
            dot_newline: false,
            search_up: false,
            search: String::new(),
            replace: String::new(),
            window: None,
            maximized: false,
            margins: [750, 1000, 750, 1000],
            folder_pane: true,
            folder_width: 240,
            folder_root: None,
            folder_root_kind: RootKind::Automatic,
            show_hidden: false,
            open_in_existing_window: true,
            autosave: false,
            smooth_scroll: false,
            show_pin_btn: true,
            show_line_numbers_btn: true,
            show_split_btn: true,
            modal_mode: ModalMode::Off,
            backdrop: Backdrop::None,
            opacity: OPACITY_MAX,
            language: crate::i18n::LangPref::Auto,
            tab_width: TAB_WIDTH_DEFAULT,
            indent_spaces: false,
            show_whitespace: false,
            show_arrows: true,
            auto_complete: true,
            show_auto_complete_btn: true,
            show_command_search_btn: true,
            show_word_wrap_btn: false,
            show_pane_btn: true,
            show_preview_btn: true,
            trim_on_save: false,
            zoom: 100,
            layers_panel: false,
        }
    }
}

/// Where the values live: the registry, or `portable.ini` next to the exe.
enum Key {
    Reg(HKEY),
    Ini(portable::Ini),
}

impl Key {
    fn open(write: bool) -> Option<Key> {
        match portable::dir() {
            Some(d) => portable::Ini::open(&d.join(portable::FILE), write).map(Key::Ini),
            None => Self::open_at(&key_path(), write),
        }
    }

    fn open_at(subkey: &str, write: bool) -> Option<Key> {
        let mut hkey: HKEY = std::ptr::null_mut();
        let access = if write { KEY_READ | KEY_WRITE } else { KEY_READ };
        let path = wide(subkey);
        // Reads only open the key; it is created on the first save.
        let rc = unsafe {
            if write {
                RegCreateKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, std::ptr::null(), REG_OPTION_NON_VOLATILE, access, std::ptr::null(), &mut hkey, std::ptr::null_mut())
            } else {
                RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, access, &mut hkey)
            }
        };
        (rc == 0).then_some(Key::Reg(hkey))
    }

    fn dword(&self, name: &str) -> Option<i32> {
        let hkey = match self {
            Key::Reg(h) => *h,
            Key::Ini(k) => return k.get(name)?.trim().parse().ok(),
        };
        let mut v: u32 = 0;
        let mut size = 4u32;
        let mut ty = 0u32;
        let n = wide(name);
        let rc = unsafe { RegQueryValueExW(hkey, n.as_ptr(), std::ptr::null(), &mut ty, (&mut v as *mut u32).cast(), &mut size) };
        (rc == 0 && ty == REG_DWORD).then_some(v as i32)
    }

    fn string(&self, name: &str) -> Option<String> {
        let hkey = match self {
            Key::Reg(h) => *h,
            Key::Ini(k) => return k.text(name),
        };
        let mut buf = [0u16; 1024];
        let mut size = (buf.len() * 2) as u32;
        let mut ty = 0u32;
        let n = wide(name);
        let rc = unsafe { RegQueryValueExW(hkey, n.as_ptr(), std::ptr::null(), &mut ty, buf.as_mut_ptr().cast(), &mut size) };
        if rc != 0 || ty != REG_SZ {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..len]))
    }

    fn multi_string(&self, name: &str) -> Vec<String> {
        let hkey = match self {
            Key::Reg(h) => *h,
            Key::Ini(k) => return k.list(name),
        };
        let n = wide(name);
        let (mut size, mut ty) = (0u32, 0u32);
        let query = |buf: *mut u8, size: &mut u32, ty: &mut u32| unsafe { RegQueryValueExW(hkey, n.as_ptr(), std::ptr::null(), ty, buf, size) };
        if query(std::ptr::null_mut(), &mut size, &mut ty) != 0 || ty != REG_MULTI_SZ {
            return Vec::new();
        }
        let mut buf = vec![0u16; size as usize / 2 + 1];
        if query(buf.as_mut_ptr().cast(), &mut size, &mut ty) != 0 {
            return Vec::new();
        }
        buf.split(|&c| c == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy).collect()
    }

    fn set_multi_string(&self, name: &str, v: &[String]) {
        let hkey = match self {
            Key::Reg(h) => *h,
            Key::Ini(k) => return k.set_list(name, v),
        };
        let n = wide(name);
        let mut data: Vec<u16> = v.iter().flat_map(|s| s.encode_utf16().chain(std::iter::once(0))).collect();
        data.push(0);
        unsafe { RegSetValueExW(hkey, n.as_ptr(), 0, REG_MULTI_SZ, data.as_ptr().cast(), (data.len() * 2) as u32) };
    }

    fn set_dword(&self, name: &str, v: i32) {
        let hkey = match self {
            Key::Reg(h) => *h,
            Key::Ini(k) => return k.set(name, &v.to_string()),
        };
        let n = wide(name);
        unsafe { RegSetValueExW(hkey, n.as_ptr(), 0, REG_DWORD, (&v as *const i32).cast(), 4) };
    }

    fn set_string(&self, name: &str, v: &str) {
        let hkey = match self {
            Key::Reg(h) => *h,
            Key::Ini(k) => return k.set_text(name, v),
        };
        let n = wide(name);
        let data = wide(v);
        unsafe { RegSetValueExW(hkey, n.as_ptr(), 0, REG_SZ, data.as_ptr().cast(), (data.len() * 2) as u32) };
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        if let Key::Reg(h) = self {
            unsafe { RegCloseKey(*h) };
        }
    }
}

impl Settings {
    pub fn load() -> Settings {
        Self::load_key(Key::open(false))
    }

    #[cfg(test)]
    pub fn load_from(subkey: &str) -> Settings {
        Self::load_key(Key::open_at(subkey, false))
    }

    fn load_key(k: Option<Key>) -> Settings {
        let mut s = Settings::default();
        let Some(k) = k else { return s };
        let flag = |name: &str, def: bool| k.dword(name).map_or(def, |v| v != 0);
        if let Some(f) = k.string("lfFaceName").filter(|f| !f.is_empty()) {
            s.face = f;
        }
        s.point_size = k.dword("iPointSize").filter(|v| (10..=7200).contains(v)).unwrap_or(s.point_size);
        s.weight = k.dword("lfWeight").unwrap_or(s.weight);
        s.italic = flag("lfItalic", s.italic);
        s.charset = k.dword("lfCharSet").map_or(s.charset, |v| v as u8);
        s.wrap = flag("fWrap", s.wrap);
        s.status_bar = flag("StatusBar", s.status_bar);
        s.dark = flag("fDarkMode", s.dark);
        s.check_updates = flag("fCheckUpdates", s.check_updates);
        s.format_json = flag("fFormatJson", s.format_json);
        s.syntax = flag("fSyntaxColors", s.syntax);
        s.line_numbers = flag("fLineNumbers", s.line_numbers);
        s.match_case = flag("fMatchCase", s.match_case);
        s.wrap_around = flag("fWrapAround", s.wrap_around);
        s.search_mode = match k.dword("iSearchMode") {
            Some(1) => crate::text::SearchMode::Extended,
            Some(2) => crate::text::SearchMode::Regex,
            _ => crate::text::SearchMode::Normal,
        };
        s.dot_newline = flag("fDotNewline", s.dot_newline);
        s.search_up = flag("fReverse", s.search_up);
        s.search = k.string("searchString").unwrap_or_default();
        s.replace = k.string("replaceString").unwrap_or_default();
        if let (Some(x), Some(y), Some(dx), Some(dy)) =
            (k.dword("iWindowPosX"), k.dword("iWindowPosY"), k.dword("iWindowPosDX"), k.dword("iWindowPosDY"))
        {
            if dx > 100 && dy > 100 {
                s.window = Some((x, y, dx, dy));
            }
        }
        s.maximized = flag("fMaximized", false);
        for (i, name) in ["iMarginLeft", "iMarginTop", "iMarginRight", "iMarginBottom"].iter().enumerate() {
            if let Some(v) = k.dword(name) {
                s.margins[i] = v;
            }
        }
        s.folder_pane = flag("fFolderPane", s.folder_pane);
        s.folder_width = k.dword("iFolderPaneWidth").filter(|v| (100..=4000).contains(v)).unwrap_or(s.folder_width);
        s.folder_root = k.string("FolderRoot").filter(|r| !r.is_empty());
        s.folder_root_kind = root_kind(k.dword("fFolderRootChosen"));
        s.show_hidden = flag("fShowHidden", s.show_hidden);
        s.open_in_existing_window = flag("fOpenInExistingWindow", s.open_in_existing_window);
        s.autosave = flag("fAutosave", s.autosave);
        s.smooth_scroll = flag("fSmoothScroll", s.smooth_scroll);
        s.show_pin_btn = flag("fPinButton", s.show_pin_btn);
        s.show_line_numbers_btn = flag("fLineNumbersButton", s.show_line_numbers_btn);
        s.show_split_btn = flag("fSplitViewButton", s.show_split_btn);
        s.modal_mode = if let Some(v) = k.dword("iModalMode") {
            ModalMode::from_dword(v)
        } else if flag("fVimMode", false) {
            ModalMode::Vim
        } else {
            ModalMode::Off
        };
        s.backdrop = k.dword("iBackdrop").map(Backdrop::from_dword).unwrap_or(s.backdrop);
        s.opacity = k.dword("iOpacity").map(clamp_opacity).unwrap_or(s.opacity);
        s.language = k.dword("iLanguage").map(crate::i18n::LangPref::from_dword).unwrap_or(s.language);
        s.tab_width = k.dword("iTabWidth").and_then(tab_width_from).unwrap_or(s.tab_width);
        s.indent_spaces = flag("fIndentSpaces", s.indent_spaces);
        s.show_whitespace = flag("fShowWhitespace", s.show_whitespace);
        s.show_arrows = flag("fShowArrows", s.show_arrows);
        s.auto_complete = flag("fAutoComplete", s.auto_complete);
        s.show_auto_complete_btn = flag("fAutoCompleteButton", s.show_auto_complete_btn);
        s.show_command_search_btn = flag("fCommandSearchButton", s.show_command_search_btn);
        s.show_word_wrap_btn = flag("fWordWrapButton", s.show_word_wrap_btn);
        s.show_pane_btn = flag("fFolderPaneButton", s.show_pane_btn);
        s.show_preview_btn = flag("fPreviewButton", s.show_preview_btn);
        s.trim_on_save = flag("fTrimOnSave", s.trim_on_save);
        s.layers_panel = flag("fLayersPanel", s.layers_panel);
        s.zoom = k.dword("iZoom").filter(|z| (ZOOM_MIN..=ZOOM_MAX).contains(z)).unwrap_or(s.zoom);
        s
    }

    pub fn save(&self) {
        self.save_key(Key::open(true));
    }

    #[cfg(test)]
    pub fn save_to(&self, subkey: &str) {
        self.save_key(Key::open_at(subkey, true));
    }

    fn save_key(&self, k: Option<Key>) {
        let Some(k) = k else { return };
        k.set_string("lfFaceName", &self.face);
        k.set_dword("iPointSize", self.point_size);
        k.set_dword("lfWeight", self.weight);
        k.set_dword("lfItalic", self.italic as i32);
        k.set_dword("lfCharSet", self.charset as i32);
        k.set_dword("fWrap", self.wrap as i32);
        k.set_dword("StatusBar", self.status_bar as i32);
        k.set_dword("fDarkMode", self.dark as i32);
        k.set_dword("fCheckUpdates", self.check_updates as i32);
        k.set_dword("fFormatJson", self.format_json as i32);
        k.set_dword("fSyntaxColors", self.syntax as i32);
        k.set_dword("fLineNumbers", self.line_numbers as i32);
        k.set_dword("fMatchCase", self.match_case as i32);
        k.set_dword("fWrapAround", self.wrap_around as i32);
        k.set_dword("iSearchMode", self.search_mode as i32);
        k.set_dword("fDotNewline", self.dot_newline as i32);
        k.set_dword("fReverse", self.search_up as i32);
        k.set_string("searchString", &self.search);
        k.set_string("replaceString", &self.replace);
        if let Some((x, y, dx, dy)) = self.window {
            k.set_dword("iWindowPosX", x);
            k.set_dword("iWindowPosY", y);
            k.set_dword("iWindowPosDX", dx);
            k.set_dword("iWindowPosDY", dy);
        }
        k.set_dword("fMaximized", self.maximized as i32);
        for (i, name) in ["iMarginLeft", "iMarginTop", "iMarginRight", "iMarginBottom"].iter().enumerate() {
            k.set_dword(name, self.margins[i]);
        }
        k.set_dword("fFolderPane", self.folder_pane as i32);
        k.set_dword("iFolderPaneWidth", self.folder_width);
        k.set_string("FolderRoot", self.folder_root.as_deref().unwrap_or(""));
        k.set_dword("fFolderRootChosen", (self.folder_root_kind == RootKind::Chosen) as i32);
        k.set_dword("fShowHidden", self.show_hidden as i32);
        k.set_dword("fOpenInExistingWindow", self.open_in_existing_window as i32);
        k.set_dword("fAutosave", self.autosave as i32);
        k.set_dword("fSmoothScroll", self.smooth_scroll as i32);
        k.set_dword("fPinButton", self.show_pin_btn as i32);
        k.set_dword("fLineNumbersButton", self.show_line_numbers_btn as i32);
        k.set_dword("fSplitViewButton", self.show_split_btn as i32);
        k.set_dword("iModalMode", self.modal_mode.to_dword());
        k.set_dword("fVimMode", (self.modal_mode == ModalMode::Vim) as i32);
        k.set_dword("iBackdrop", self.backdrop.to_dword());
        k.set_dword("iOpacity", clamp_opacity(self.opacity));
        k.set_dword("iLanguage", self.language.to_dword());
        k.set_dword("iTabWidth", self.tab_width as i32);
        k.set_dword("fIndentSpaces", self.indent_spaces as i32);
        k.set_dword("fShowWhitespace", self.show_whitespace as i32);
        k.set_dword("fShowArrows", self.show_arrows as i32);
        k.set_dword("fAutoComplete", self.auto_complete as i32);
        k.set_dword("fAutoCompleteButton", self.show_auto_complete_btn as i32);
        k.set_dword("fCommandSearchButton", self.show_command_search_btn as i32);
        k.set_dword("fWordWrapButton", self.show_word_wrap_btn as i32);
        k.set_dword("fFolderPaneButton", self.show_pane_btn as i32);
        k.set_dword("fPreviewButton", self.show_preview_btn as i32);
        k.set_dword("fTrimOnSave", self.trim_on_save as i32);
        k.set_dword("iZoom", self.zoom);
        k.set_dword("fLayersPanel", self.layers_panel as i32);
    }
}

// File › Recent files lives in the store (`Key`), not in Settings: every window is its
// own process, and each one saves Settings when it closes. Reading and writing
// the list at each change keeps the windows from undoing each other.

/// Recent files, most recent first.
pub fn recent() -> Vec<String> {
    Key::open(false).map(|k| k.multi_string("RecentFiles")).unwrap_or_default()
}

pub fn set_recent(list: &[String]) {
    if let Some(k) = Key::open(true) {
        k.set_multi_string("RecentFiles", &list[..list.len().min(RECENT_MAX)]);
    }
}

/// Put `path` at the top of the recent files.
pub fn add_recent(path: &str) {
    set_recent(&merge_recent(&[path.to_string()], &recent()));
}

pub fn remove_recent(path: &str) {
    let list: Vec<String> = recent().into_iter().filter(|p| !p.eq_ignore_ascii_case(path)).collect();
    set_recent(&list);
}

/// Notepad's recent files were imported (or the import was started once).
pub fn recent_imported() -> bool {
    Key::open(false).and_then(|k| k.dword("fRecentImported")).is_some_and(|v| v != 0)
}

pub fn set_recent_imported() {
    if let Some(k) = Key::open(true) {
        k.set_dword("fRecentImported", 1);
    }
}

/// `first`, then the entries of `then` that aren't already listed (paths compare
/// case-insensitively, like NTFS), cut to RECENT_MAX.
pub fn merge_recent(first: &[String], then: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for p in first.iter().chain(then) {
        if out.len() < RECENT_MAX && !out.iter().any(|o| o.eq_ignore_ascii_case(p)) {
            out.push(p.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn opacity_clamping_and_alpha_mapping() {
        assert_eq!(clamp_opacity(0), OPACITY_MIN);
        assert_eq!(clamp_opacity(39), OPACITY_MIN);
        assert_eq!(clamp_opacity(40), 40);
        assert_eq!(clamp_opacity(70), 70);
        assert_eq!(clamp_opacity(85), 85);
        assert_eq!(clamp_opacity(100), OPACITY_MAX);
        assert_eq!(clamp_opacity(150), OPACITY_MAX);

        assert_eq!(opacity_to_alpha(100), 255);
        assert_eq!(opacity_to_alpha(40), 102);
        assert_eq!(opacity_to_alpha(70), 179);
        assert_eq!(opacity_to_alpha(10), 102);
        assert_eq!(opacity_to_alpha(200), 255);
    }

    #[test]
    fn backdrop_dword_roundtrip_and_invalid_fallback() {
        assert_eq!(Backdrop::from_dword(Backdrop::None.to_dword()), Backdrop::None);
        assert_eq!(Backdrop::from_dword(Backdrop::Mica.to_dword()), Backdrop::Mica);
        assert_eq!(Backdrop::from_dword(Backdrop::Acrylic.to_dword()), Backdrop::Acrylic);
        assert_eq!(Backdrop::from_dword(-1), Backdrop::None);
        assert_eq!(Backdrop::from_dword(99), Backdrop::None);
    }

    #[test]
    fn opacity_clamp_and_alpha_conversion() {
        assert_eq!(clamp_opacity(0), OPACITY_MIN);
        assert_eq!(clamp_opacity(39), OPACITY_MIN);
        assert_eq!(clamp_opacity(40), 40);
        assert_eq!(clamp_opacity(73), 73);
        assert_eq!(clamp_opacity(100), 100);
        assert_eq!(clamp_opacity(140), OPACITY_MAX);
        assert_eq!(opacity_to_alpha(40), 102);
        assert_eq!(opacity_to_alpha(50), 128);
        assert_eq!(opacity_to_alpha(85), 217);
        assert_eq!(opacity_to_alpha(100), 255);
        assert_eq!(opacity_to_alpha(10), opacity_to_alpha(OPACITY_MIN));
    }

    #[test]
    fn backdrop_and_opacity_registry_roundtrip() {
        let subkey = format!(r"Software\RENotepad.Test.Backdrop.{}", std::process::id());
        let mut s = Settings::default();
        assert_eq!(s.backdrop, Backdrop::None);
        assert_eq!(s.opacity, 100);
        s.backdrop = Backdrop::Acrylic;
        s.opacity = 85;
        s.save_to(&subkey);
        let loaded = Settings::load_from(&subkey);
        assert_eq!(loaded.backdrop, Backdrop::Acrylic);
        assert_eq!(loaded.opacity, 85);

        // Out-of-range values written directly to registry clamp on load.
        if let Some(k) = Key::open_at(&subkey, true) {
            k.set_dword("iOpacity", 15);
            k.set_dword("iBackdrop", 42);
        }
        let clamped = Settings::load_from(&subkey);
        assert_eq!(clamped.opacity, OPACITY_MIN);
        assert_eq!(clamped.backdrop, Backdrop::None);

        let w = wide(&subkey);
        unsafe { windows_sys::Win32::System::Registry::RegDeleteTreeW(HKEY_CURRENT_USER, w.as_ptr()) };
    }

    #[test]
    fn vim_mode_setting_roundtrip_defaults_off() {
        let subkey = format!(r"Software\RENotepad.Test.VimMode.{}", std::process::id());
        let w = wide(&subkey);
        unsafe { windows_sys::Win32::System::Registry::RegDeleteTreeW(HKEY_CURRENT_USER, w.as_ptr()) };

        // Legacy registry key with only fVimMode=1 migrates to ModalMode::Vim.
        if let Some(k) = Key::open_at(&subkey, true) {
            k.set_dword("fVimMode", 1);
        }
        assert_eq!(Settings::load_from(&subkey).modal_mode, ModalMode::Vim);

        let mut s = Settings::default();
        assert_eq!(s.modal_mode, ModalMode::Off);
        s.modal_mode = ModalMode::Helix;
        s.save_to(&subkey);
        let loaded = Settings::load_from(&subkey);
        assert_eq!(loaded.modal_mode, ModalMode::Helix);

        s.modal_mode = ModalMode::Vim;
        s.save_to(&subkey);
        assert_eq!(Settings::load_from(&subkey).modal_mode, ModalMode::Vim);

        // Out-of-range iModalMode falls back to Off.
        if let Some(k) = Key::open_at(&subkey, true) {
            k.set_dword("iModalMode", 42);
        }
        assert_eq!(Settings::load_from(&subkey).modal_mode, ModalMode::Off);

        unsafe { windows_sys::Win32::System::Registry::RegDeleteTreeW(HKEY_CURRENT_USER, w.as_ptr()) };
    }

    #[test]
    fn modal_mode_dword_roundtrip_and_invalid_fallback() {
        assert_eq!(ModalMode::from_dword(ModalMode::Off.to_dword()), ModalMode::Off);
        assert_eq!(ModalMode::from_dword(ModalMode::Vim.to_dword()), ModalMode::Vim);
        assert_eq!(ModalMode::from_dword(ModalMode::Helix.to_dword()), ModalMode::Helix);
        assert_eq!(ModalMode::from_dword(-1), ModalMode::Off);
        assert_eq!(ModalMode::from_dword(99), ModalMode::Off);
    }

    #[test]
    fn smooth_scroll_setting_roundtrip_defaults_off() {
        let subkey = format!(r"Software\RENotepad.Test.SmoothScroll.{}", std::process::id());
        let mut s = Settings::default();
        assert!(!s.smooth_scroll);
        s.smooth_scroll = true;
        s.save_to(&subkey);
        let loaded = Settings::load_from(&subkey);
        assert!(loaded.smooth_scroll);

        let w = wide(&subkey);
        unsafe { windows_sys::Win32::System::Registry::RegDeleteTreeW(HKEY_CURRENT_USER, w.as_ptr()) };
    }

    /// View › Auto-complete and its button are on by default, and each off is kept on its own.
    #[test]
    fn auto_complete_settings_default_on_and_roundtrip() {
        let subkey = format!(r"Software\RENotepad.Test.AutoComplete.{}", std::process::id());
        let on = |s: Settings| (s.auto_complete, s.show_auto_complete_btn);
        assert_eq!((on(Settings::default()), on(Settings::load_from(&subkey))), ((true, true), (true, true)));
        for want in [(false, true), (true, false)] {
            Settings { auto_complete: want.0, show_auto_complete_btn: want.1, ..Default::default() }.save_to(&subkey);
            assert_eq!(on(Settings::load_from(&subkey)), want);
        }
        unsafe { windows_sys::Win32::System::Registry::RegDeleteTreeW(HKEY_CURRENT_USER, wide(&subkey).as_ptr()) };
    }

    /// Issue #141: the text zoom is kept, and a value out of range reads 100.
    #[test]
    fn zoom_defaults_to_100_and_roundtrips() {
        let subkey = format!(r"Software\RENotepad.Test.Zoom.{}", std::process::id());
        assert_eq!(Settings::load_from(&subkey).zoom, 100);
        for (set, want) in [(150, 150), (10, 10), (500, 500), (0, 100), (9999, 100)] {
            Settings { zoom: set, ..Default::default() }.save_to(&subkey);
            assert_eq!(Settings::load_from(&subkey).zoom, want);
        }
        unsafe { windows_sys::Win32::System::Registry::RegDeleteTreeW(HKEY_CURRENT_USER, wide(&subkey).as_ptr()) };
    }

    #[test]
    fn find_mode_and_layers_panel_roundtrip() {
        use crate::text::SearchMode;
        let subkey = format!(r"Software\RENotepad.Test.FindMode.{}", std::process::id());
        let get = |s: Settings| (s.search_mode, s.dot_newline, s.layers_panel);
        assert_eq!(get(Settings::load_from(&subkey)), (SearchMode::Normal, false, false));
        for want in [(SearchMode::Extended, true, false), (SearchMode::Regex, false, true), (SearchMode::Normal, false, false)] {
            Settings { search_mode: want.0, dot_newline: want.1, layers_panel: want.2, ..Default::default() }.save_to(&subkey);
            assert_eq!(get(Settings::load_from(&subkey)), want);
        }
        unsafe { windows_sys::Win32::System::Registry::RegDeleteTreeW(HKEY_CURRENT_USER, wide(&subkey).as_ptr()) };
    }

    /// Issue #142: the Command search button is on by default, the Word wrap button off.
    #[test]
    fn command_search_and_wrap_buttons_default_and_roundtrip() {
        let subkey = format!(r"Software\RENotepad.Test.NewButtons.{}", std::process::id());
        let get = |s: Settings| (s.show_command_search_btn, s.show_word_wrap_btn, s.show_pane_btn, s.show_preview_btn);
        assert_eq!(get(Settings::load_from(&subkey)), (true, false, true, true));
        Settings { show_command_search_btn: false, show_word_wrap_btn: true, show_pane_btn: false, show_preview_btn: false, ..Default::default() }.save_to(&subkey);
        assert_eq!(get(Settings::load_from(&subkey)), (false, true, false, false));
        unsafe { windows_sys::Win32::System::Registry::RegDeleteTreeW(HKEY_CURRENT_USER, wide(&subkey).as_ptr()) };
    }

    /// View › Show arrows is on by default, also for a key of an older version, and off is kept.
    #[test]
    fn show_arrows_setting_defaults_on_and_roundtrips() {
        let subkey = format!(r"Software\RENotepad.Test.ShowArrows.{}", std::process::id());
        let w = wide(&subkey);
        assert!(Settings::default().show_arrows && Settings::load_from(&subkey).show_arrows);
        for on in [false, true] {
            Settings { show_arrows: on, ..Default::default() }.save_to(&subkey);
            assert_eq!(Settings::load_from(&subkey).show_arrows, on);
        }
        unsafe { windows_sys::Win32::System::Registry::RegDeleteTreeW(HKEY_CURRENT_USER, w.as_ptr()) };
    }

    /// Issue #125: the 3 toolbar buttons show by default, and each hide is kept on its own.
    #[test]
    fn toolbar_button_settings_default_on_and_roundtrip() {
        let subkey = format!(r"Software\RENotepad.Test.ToolbarButtons.{}", std::process::id());
        let w = wide(&subkey);
        let d = Settings::default();
        assert!(d.show_pin_btn && d.show_line_numbers_btn && d.show_split_btn);
        // A key with no values (an older version saved it) keeps them on.
        let none = Settings::load_from(&subkey);
        assert!(none.show_pin_btn && none.show_line_numbers_btn && none.show_split_btn);
        for k in 0..3 {
            let mut s = Settings::default();
            match k {
                0 => s.show_pin_btn = false,
                1 => s.show_line_numbers_btn = false,
                _ => s.show_split_btn = false,
            }
            s.save_to(&subkey);
            let l = Settings::load_from(&subkey);
            assert_eq!([l.show_pin_btn, l.show_line_numbers_btn, l.show_split_btn], [k != 0, k != 1, k != 2]);
            assert!(l.line_numbers, "hiding the button does not turn line numbers off");
        }
        unsafe { windows_sys::Win32::System::Registry::RegDeleteTreeW(HKEY_CURRENT_USER, w.as_ptr()) };
    }

    /// Issue #123: Tab width defaults to 8 (an older key with no value too),
    /// keeps each choice, and a value that is not a choice reads 8.
    #[test]
    fn tab_width_and_indent_default_and_roundtrip() {
        let subkey = format!(r"Software\RENotepad.Test.TabWidth.{}", std::process::id());
        let w = wide(&subkey);
        unsafe { windows_sys::Win32::System::Registry::RegDeleteTreeW(HKEY_CURRENT_USER, w.as_ptr()) };
        let d = Settings::default();
        assert_eq!((d.tab_width, d.indent_spaces), (8, false));
        // An older version's key: other values, no iTabWidth.
        if let Some(k) = Key::open_at(&subkey, true) {
            k.set_dword("fWrap", 1);
        }
        let old = Settings::load_from(&subkey);
        assert_eq!((old.tab_width, old.indent_spaces), (8, false));
        for tw in TAB_WIDTHS {
            let s = Settings { tab_width: tw, indent_spaces: tw == 4, ..Default::default() };
            s.save_to(&subkey);
            let l = Settings::load_from(&subkey);
            assert_eq!((l.tab_width, l.indent_spaces), (tw, tw == 4));
        }
        for bad in [0, 1, 3, 5, 16, -8] {
            if let Some(k) = Key::open_at(&subkey, true) {
                k.set_dword("iTabWidth", bad);
            }
            assert_eq!(Settings::load_from(&subkey).tab_width, 8, "iTabWidth={bad}");
        }
        assert_eq!(tab_width_from(4), Some(4));
        assert_eq!(tab_width_from(6), None);
        unsafe { windows_sys::Win32::System::Registry::RegDeleteTreeW(HKEY_CURRENT_USER, w.as_ptr()) };
    }

    #[test]
    fn merge_puts_first_on_top_and_drops_duplicates() {
        let got = merge_recent(&s(&[r"C:\b.txt"]), &s(&[r"C:\a.txt", r"c:\B.TXT", r"C:\c.txt"]));
        assert_eq!(got, s(&[r"C:\b.txt", r"C:\a.txt", r"C:\c.txt"]));
    }

    #[test]
    fn merge_keeps_at_most_recent_max() {
        let many: Vec<String> = (0..25).map(|i| format!(r"C:\{i}.txt")).collect();
        let got = merge_recent(&s(&[r"C:\new.txt"]), &many);
        assert_eq!(got.len(), RECENT_MAX);
        assert_eq!(got[0], r"C:\new.txt");
        assert_eq!(got[1], r"C:\0.txt");
    }

    #[test]
    fn a_root_with_no_saved_kind_is_automatic() {
        assert_eq!(root_kind(None), RootKind::Automatic);
        assert_eq!(root_kind(Some(0)), RootKind::Automatic);
        assert_eq!(root_kind(Some(1)), RootKind::Chosen);
        assert_eq!(Settings::default().folder_root_kind, RootKind::Automatic);
    }
}
