//! Main window: tabs, menus, edit controls, commands. Behavior follows
//! docs/WIN10-NOTEPAD-SPEC.md; the look (custom title bar with tabs, flat menu
//! bar, status bar) follows Windows 11 Notepad and is drawn by chrome.rs.

mod files;
mod find;
use find::*;
pub use find::find_key;
mod folder;
mod hint;
mod keep;
pub(crate) mod marks;
use hint::{HINT_RETRY_TIMER, HINT_TIMER, WM_HINT_TEST, WM_WORDS_READ};
mod paint;
mod panes;
mod reopen;
use reopen::WM_TAB_TEST;
pub use panes::{drop_apply, drop_over, drop_over_end};
use panes::{SECOND_PANE, WM_DROP_APPLY, WM_DROP_PROBE, WM_PANE_HEADER};

use crate::{outline, quick_open};
use crate::chrome::{self, Chrome, Hit, Layout, ModeButton, TabView, MENU_COUNT, SETTINGS_MENU};
use crate::dialogs::{self, Template, BUTTON, EDIT, LABEL_OFFSET};
use crate::encoding::{self, Encoding};
use crate::explorer::{self, Explorer};
use crate::settings::{self, Settings};
use crate::status::{self, Status};
use crate::gutter::{self, Gutter};
use crate::{assoc, bookmarks, docx_view, dragdrop, editorconfig, filedlg, pane_overlay, gate, i18n, image_view, ipc, json, jumplist, lines, markdown, muldiv, org, pdf_view, preview, print, session, smooth_scroll, split, syntax, table_view, text, theme, undo, update, vim, wide};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Storage::FileSystem::{ReplaceFileW, REPLACEFILE_IGNORE_MERGE_ERRORS};
use windows_sys::Win32::System::DataExchange::{IsClipboardFormatAvailable, COPYDATASTRUCT};
use windows_sys::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows_sys::Win32::UI::Controls::Dialogs::{ChooseFontW, CF_ENABLEHOOK, CF_INITTOLOGFONTSTRUCT, CF_NOVERTFONTS, CF_SCREENFONTS, CHOOSEFONTW};
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetCapture, GetFocus, IsWindowEnabled, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, VK_DOWN,
    GetKeyState, VK_BACK, VK_C, VK_CONTROL, VK_DELETE, VK_ESCAPE, VK_INSERT, VK_LEFT, VK_MENU, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_UP,
};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, DragAcceptFiles, DragFinish, DragQueryFileW, DragQueryPoint, PathCompactPathExW, SetWindowSubclass, HDROP};
use windows_sys::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const APP_NAME: &str = "RENotepad";

// Menu commands.
const IDM_NEW: u16 = 1;
const IDM_NEW_WINDOW: u16 = 2;
const IDM_OPEN: u16 = 3;
const IDM_SAVE: u16 = 4;
const IDM_SAVE_AS: u16 = 5;
const IDM_PAGE_SETUP: u16 = 6;
const IDM_PRINT: u16 = 7;
const IDM_EXIT: u16 = 8;
const IDM_SAVE_ALL: u16 = 9;
const IDM_CLOSE_TAB: u16 = 10;
const IDM_CLOSE_WINDOW: u16 = 11;
const IDM_NEXT_TAB: u16 = 12;
const IDM_PREV_TAB: u16 = 13;
const IDM_UNDO: u16 = 16;
const IDM_CUT: u16 = 17;
const IDM_COPY: u16 = 18;
const IDM_PASTE: u16 = 19;
const IDM_DELETE: u16 = 20;
const IDM_FIND: u16 = 21;
const IDM_FIND_NEXT: u16 = 22;
const IDM_FIND_PREV: u16 = 23;
const IDM_REPLACE: u16 = 24;
const IDM_GOTO: u16 = 25;
const IDM_SELECT_ALL: u16 = 26;
const IDM_TIME_DATE: u16 = 27;
const IDM_REDO: u16 = 28;
const IDM_DUPLICATE: u16 = 29;
const IDM_FORMAT_JSON: u16 = 30;
const IDM_WRAP: u16 = 32;
const IDM_FONT: u16 = 33;
const IDM_ZOOM_IN: u16 = 40;
const IDM_ZOOM_OUT: u16 = 41;
const IDM_ZOOM_RESET: u16 = 42;
const IDM_STATUS_BAR: u16 = 43;
const IDM_DARK: u16 = 44;
const IDM_ABOUT: u16 = 48;
const IDM_CHECK_UPDATES: u16 = 49;
const IDM_AUTO_UPDATES: u16 = 50;
const IDM_IMPORT_PINS: u16 = 51;
const IDM_PIN: u16 = 52;
const IDM_CLEAR_RECENT: u16 = 53;
const IDM_PREVIEW: u16 = 54;
const IDM_OPEN_FOLDER: u16 = 55;
/// View › Folder pane and the menu-bar button: show or hide.
const IDM_FOLDER_PANE: u16 = 56;
/// Ctrl+Shift+E: show the pane, then focus it, then hide it.
const IDM_FOLDER_PANE_KEY: u16 = 57;
const IDM_AUTO_FORMAT_JSON: u16 = 58;
const IDM_SYNTAX: u16 = 59;
const IDM_FOLLOW_TAIL: u16 = 60;
const IDM_QUICK_OPEN: u16 = 61;
const IDM_LINE_NUMBERS: u16 = 62;
const IDM_FILE_ASSOC: u16 = 63;
const IDM_SET_DEFAULT: u16 = 64;
const IDM_REVEAL_FILE: u16 = 65;
const IDM_OPEN_IN_EXISTING: u16 = 66;
const IDM_AUTOSAVE: u16 = 67;
const IDM_BACKDROP_NONE: u16 = 68;
const IDM_BACKDROP_MICA: u16 = 69;
const IDM_BACKDROP_ACRYLIC: u16 = 70;
const IDM_OPACITY_100: u16 = 71;
const IDM_OPACITY_95: u16 = 72;
const IDM_OPACITY_90: u16 = 73;
const IDM_OPACITY_85: u16 = 74;
const IDM_OPACITY_80: u16 = 75;
const IDM_OPACITY_70: u16 = 76;
const IDM_LANG_AUTO: u16 = 77;
/// The items of i18n::CHOICES.
const IDM_LANG: [u16; i18n::CHOICES.len()] = [78, 79, 172, 173, 174, 175, 181, 190];
const IDM_SPLIT_MARKDOWN: u16 = 80;
const IDM_SPLIT_TABS: u16 = 81;
const IDM_SPLIT_OFF: u16 = 82;
const IDM_SPLIT_COLUMNS: u16 = 83;
const IDM_SPLIT_ROWS: u16 = 84;
const IDM_SPLIT_GRID: u16 = 85;
const IDM_SPLIT_BSP: u16 = 86;
const IDM_SPLIT_MAIN_STACK: u16 = 87;
const IDM_SPLIT_ADD_PANE: u16 = 88;
const IDM_SPLIT_CLOSE_PANE: u16 = 89;
const IDM_SMOOTH_SCROLL: u16 = 90;
const IDM_OPACITY_DIALOG: u16 = 92;
const IDM_MODAL_OFF: u16 = 93;
const IDM_MODAL_VIM: u16 = 94;
const IDM_MODAL_HELIX: u16 = 95;
const IDM_OUTLINE: u16 = 96;
/// Settings › Toolbar buttons: show or hide the Pin, Line numbers and Split view buttons.
const IDM_TOOLBAR_PIN: u16 = 97;
const IDM_TOOLBAR_LINE_NUMBERS: u16 = 98;
const IDM_TOOLBAR_SPLIT: u16 = 99;
const IDM_EOL_CRLF: u16 = 120;
const IDM_EOL_LF: u16 = 121;
const IDM_EOL_CR: u16 = 122;
const IDM_ENC_UTF8: u16 = 123;
const IDM_ENC_UTF8_BOM: u16 = 124;
const IDM_ENC_UTF16_LE: u16 = 125;
const IDM_ENC_UTF16_BE: u16 = 126;
const IDM_ENC_ANSI: u16 = 127;
const IDM_LINE_REMOVE_EMPTY: u16 = 130;
const IDM_LINE_REMOVE_BLANK: u16 = 131;
const IDM_LINE_REMOVE_DUPES: u16 = 132;
const IDM_LINE_SORT_ASC: u16 = 133;
const IDM_LINE_SORT_DESC: u16 = 134;
const IDM_LINE_TRIM_TRAILING: u16 = 135;
const IDM_BOOKMARK_TOGGLE: u16 = 140;
const IDM_BOOKMARK_NEXT: u16 = 141;
const IDM_BOOKMARK_PREV: u16 = 142;
const IDM_BOOKMARK_CLEAR: u16 = 143;
const IDM_BOOKMARK_DELETE_LINES: u16 = 144;
const IDM_BOOKMARK_REMOVE_UNBOOKMARKED: u16 = 145;
const IDM_NEW_IMAGE: u16 = 150;
const IDM_NEW_IMAGE_CLIPBOARD: u16 = 151;
const IDM_REVEAL_EXPLORER: u16 = 152;
const IDM_PROPERTIES: u16 = 153;
const IDM_PASTE_LAYER: u16 = 154;
const IDM_CLEAR_CANVAS: u16 = 155;
const IDM_FIT_WINDOW: u16 = 156;
const IDM_LAYERS_PANEL: u16 = 157;
/// Settings › Tab width (issue #123), also in the status bar indent menu.
const IDM_TAB_WIDTH_2: u16 = 158;
const IDM_TAB_WIDTH_4: u16 = 159;
const IDM_TAB_WIDTH_8: u16 = 160;
/// The status bar indent menu: this tab's indent, and the convert commands.
const IDM_INDENT_SPACES: u16 = 161;
const IDM_INDENT_TABS: u16 = 162;
const IDM_CONVERT_TO_SPACES: u16 = 163;
const IDM_CONVERT_TO_TABS: u16 = 164;
/// View › Show whitespace and Settings › Trim trailing whitespace on save.
const IDM_SHOW_WHITESPACE: u16 = 165;
const IDM_TRIM_ON_SAVE: u16 = 166;
/// File › Reopen closed tab (Ctrl+Shift+T).
const IDM_REOPEN_TAB: u16 = 167;
/// View › Command search...: Quick open with ">" typed.
const IDM_COMMAND_SEARCH: u16 = 168;
/// View › Show arrows.
const IDM_SHOW_ARROWS: u16 = 169;
/// View › Auto-complete, and Settings › Toolbar buttons › Auto-complete.
const IDM_AUTO_COMPLETE: u16 = 170;
const IDM_TOOLBAR_AUTO_COMPLETE: u16 = 171;
const IDM_TOOLBAR_COMMAND_SEARCH: u16 = 176;
const IDM_TOOLBAR_WORD_WRAP: u16 = 177;
const IDM_TOOLBAR_FOLDER_PANE: u16 = 178;
const IDM_TOOLBAR_PREVIEW: u16 = 179;
/// Edit › Find in files (Ctrl+Shift+F).
const IDM_FIND_IN_FILES: u16 = 180;
/// View › Right-to-left text.
const IDM_RTL: u16 = 182;
/// File › Recent files: IDM_RECENT + index into settings::recent().
const IDM_RECENT: u16 = 100;
/// File › Recent files › Pin recent file to jump list: IDM_RECENT_PIN + index.
const IDM_RECENT_PIN: u16 = 300;

const EDIT_ID: usize = 15;
const PREVIEW_ID: usize = 14;
const TREE_ID: usize = 13;
/// Folder pane geometry at 96 DPI: the splitter, the narrowest pane, and the
/// window width under which the pane hides.
const SPLIT_W: i32 = 5;
const PANE_MIN: i32 = 160;
const PANE_HIDE_BELOW: i32 = 520;
/// Editor text inset at 96 DPI (Windows 11 Notepad: 16 px left and top).
const EDIT_PAD: i32 = 16;
/// The padding around GitHub's rendered Markdown: above, under and (at most) at the sides.
const PREVIEW_PAD: i32 = 32;
/// Renders the preview again after its width stops changing.
const PREVIEW_TIMER: usize = 7;
/// Polls the active tab's file while Follow tail is enabled.
const TAIL_TIMER: usize = 8;
const AUTOSAVE_TIMER: usize = 9;
const LIVE_PREVIEW_TIMER: usize = 10;
const STARTUP_DEFER_TIMER: usize = 11;
/// The folder pane filter waits this long after the last key before it filters.
const FILTER_TIMER: usize = 13;
const FILTER_DEBOUNCE_MS: u32 = 100;
/// A text search reads the files, so it waits a little longer.
const FILES_DEBOUNCE_MS: u32 = 250;

// Edit control extensions (Windows 10 1809+, commctrl.h ECM_FIRST = 0x1500).
const EM_SETEXTENDEDSTYLE: u32 = 0x150A;
const EM_SETTABSTOPS: u32 = 0x00CB;
const EM_SETENDOFLINE: u32 = 0x150C;
const EM_GETENDOFLINE: u32 = 0x150D;
const EM_GETCARETINDEX: u32 = 0x1512;
const EM_FILELINEFROMCHAR: u32 = 0x1513;
const EM_FILELINEINDEX: u32 = 0x1514;
const EM_GETFILELINECOUNT: u32 = 0x1517;
const EM_GETZOOM: u32 = 0x04E0;
const EM_SETZOOM: u32 = 0x04E1;
const EM_SETREADONLY: u32 = 0x00CF;
const ES_EX_ALLOWEOL_ALL: usize = 0x3;
const ES_EX_CONVERT_EOL_ON_PASTE: usize = 0x4;
const ES_EX_ZOOMABLE: usize = 0x10;
const EC_ENDOFLINE_DETECTFROMCONTENT: usize = 0;
const EC_ENDOFLINE_CRLF: usize = 1;
const EC_ENDOFLINE_CR: usize = 2;
const EC_ENDOFLINE_LF: usize = 3;

const MAX_FILE: u64 = 1 << 30;

/// A clicked preview link, posted to ourselves: LPARAM = Box<String> (the URL).
/// Opening a tab inside RichEdit's own click notification is not safe.
const WM_OPEN_LINK: u32 = WM_APP + 3;
/// A folder pane action, posted out of the tree's notification: LPARAM = Box<explorer::Action>.
const WM_FOLDER_ACTION: u32 = WM_APP + 6;
/// Deferred external-file-change check posted from WM_ACTIVATEAPP.
const WM_CHECK_EXTERNAL: u32 = WM_APP + 7;
/// UI-test hook (tests/ui/toolbar.ps1): wparam = an index into `TIP_BUTTONS`. The app
/// hovers that chrome button as a mouse move would (`set_hover`), and answers 0 when
/// the button does not show or has no tooltip now, else a global atom with its tooltip
/// text ("title\ntext") in bits 0..16 and the client x and y of its middle in bits
/// 16..32 and 32..48. The caller deletes the atom. lparam 1 also shows the real
/// tooltip under the button at once (a tracking tool, for screenshots): no real
/// cursor is over the window, so the hover delay never ends. The next hover change hides it.
const WM_CHROME_TIP: u32 = WM_APP + 62;
/// One display frame of smooth scrolling, from `smooth_scroll::FrameClock`.
const WM_SMOOTH_FRAME: u32 = WM_APP + 73;
/// Test probe of the live split preview (`test_preview`), for tests/ui/scroll_pacing.ps1.
const WM_PREVIEW_TEST: u32 = WM_APP + 74;
/// The id of the one tool of the chrome tooltip.
const CHROME_TIP_ID: usize = 1;
/// The id of the tracking tool that WM_CHROME_TIP adds to show the tooltip at once.
const CHROME_TIP_TRACK_ID: usize = 2;
/// The chrome buttons that WM_CHROME_TIP knows, in its wparam order. TabClose is the active tab's.
const TIP_BUTTONS: [Hit; 16] = [Hit::NewTab, Hit::TabList, Hit::TabClose(0), Hit::Menu(SETTINGS_MENU), Hit::Preview, Hit::LineNumbers, Hit::SplitView, Hit::Pin, Hit::DefaultApp, Hit::Pane, Hit::Menu(0), Hit::Menu(1), Hit::Menu(2), Hit::AutoComplete, Hit::CommandSearch, Hit::WordWrap];
/// The width at which line 2 of a chrome tooltip wraps, at 96 DPI.
const CHROME_TIP_WIDTH: i32 = 320;

/// The tooltip of the chrome buttons, with one tool on the owner. Its rect follows
/// the hovered button (`move_chrome_tip`) and its text comes from TTN_GETDISPINFOW.
unsafe fn create_chrome_tip(owner: HWND) -> HWND {
    let tip = CreateWindowExW(WS_EX_TOPMOST, TOOLTIPS_CLASSW, std::ptr::null(), WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX, CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT, owner, std::ptr::null_mut(), dialogs::hinstance(), std::ptr::null());
    if tip.is_null() {
        return tip;
    }
    let mut ti: TTTOOLINFOW = std::mem::zeroed();
    ti.cbSize = std::mem::size_of::<TTTOOLINFOW>() as u32;
    ti.hwnd = owner;
    ti.uId = CHROME_TIP_ID;
    ti.lpszText = -1isize as *mut u16; // LPSTR_TEXTCALLBACKW
    SendMessageW(tip, TTM_ADDTOOLW, 0, &ti as *const TTTOOLINFOW as isize);
    tip
}

// Find / Replace dialog control ids.
const IDC_FIND_TEXT: u16 = 1152;
const IDC_REPLACE_TEXT: u16 = 1153;
const IDC_MATCH_CASE: u16 = 1041;
const IDC_WRAP_AROUND: u16 = 1042;
/// All, Up and Down: one row of radio buttons, so the numbers follow each other.
const IDC_ALL: u16 = 1055;
const IDC_UP: u16 = 1056;
const IDC_DOWN: u16 = 1057;
const IDC_REPLACE_ONE: u16 = 1024;
const IDC_REPLACE_ALL: u16 = 1025;
const IDC_COUNT: u16 = 1026;
/// Shift+Enter in the search box: no control, only a command of the dialogs.
const IDC_FIND_OTHER_WAY: u16 = 1027;
const IDC_WHOLE_WORD: u16 = 1045;
const IDC_IN_SELECTION: u16 = 1043;
const IDC_DOT_NEWLINE: u16 = 1044;
const IDC_MODE_NORMAL: u16 = 1060;
const IDC_MODE_EXTENDED: u16 = 1061;
const IDC_MODE_REGEX: u16 = 1062;
const IDC_FIND_STATUS: u16 = 1063;

/// One tab: its own edit control (so undo stays per tab), file and encoding.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum DocKind {
    Text,
    Markdown,
    Rtf,
    Docx,
    Csv,
    Spreadsheet,
    Zip,
    Pdf,
    Image(image_view::ImageKind),
}

pub(crate) fn route_doc_kind(path: &str) -> DocKind {
    if let Some(k) = image_view::detect(path) {
        return DocKind::Image(k);
    }
    if pdf_view::is_pdf(path) {
        return DocKind::Pdf;
    }
    if table_view::is_csv_tsv(path) {
        return DocKind::Csv;
    }
    if table_view::is_spreadsheet(path) {
        return DocKind::Spreadsheet;
    }
    if table_view::is_zip(path) {
        return DocKind::Zip;
    }
    if preview::is_rtf(path) {
        return DocKind::Rtf;
    }
    if docx_view::is_docx(path) {
        return DocKind::Docx;
    }
    if markdown::is_markdown(path) {
        return DocKind::Markdown;
    }
    DocKind::Text
}

impl Doc {
    /// The session keeps this tab's unsaved text. A hex dump, a decoded binary
    /// or the empty editor behind a gate is not kept: it would come back as
    /// editable text of that file.
    fn session_keeps(&self) -> bool {
        matches!(self.kind, DocKind::Text | DocKind::Markdown | DocKind::Csv | DocKind::Rtf) && !self.binary_readonly && !self.image_hex_readonly && self.gate.is_null()
    }
}

impl Doc {
    /// How the tab shows its text, for the session and Reopen closed tab.
    /// `live`: its preview belongs to the live split, which makes its own. A
    /// Word or RTF file opens in its preview by itself.
    fn view_state(&self, live: bool) -> session::TabState {
        session::TabState {
            zoom: Some(self.zoom),
            bookmarks: self.bookmarks.line_numbers(),
            follow_tail: self.follow_tail,
            preview: !self.preview.is_null() && !live && matches!(self.kind, DocKind::Text | DocKind::Markdown),
            table: table_view::saved_view(self.table_view),
        }
    }
}

/// What the last Markdown render of a tab's preview showed.
#[derive(Default)]
struct PreviewMap {
    /// The editor text that it rendered.
    src: Vec<u16>,
    /// (source line, character position) of each block.
    blocks: Vec<(u32, i32)>,
    /// The revision of `src`.
    rev: u64,
    /// (rev, caret line) at the last caret event, for `preview_follow_caret`.
    follow: Option<(u64, u32)>,
    /// The caret moved while `src` was old: follow it after the next render.
    follow_later: bool,
}

struct Doc {
    edit: HWND,
    kind: DocKind,
    /// The RichEdit preview (Markdown, RTF, or DOCX) while this tab shows it, else null.
    preview: HWND,
    image_view: HWND,
    image_kind: Option<image_view::ImageKind>,
    table_view: HWND,
    pdf_view: HWND,
    docx_doc: Option<docx_view::Document>,
    image_hex_readonly: bool,
    binary_readonly: bool,
    gate: HWND,
    pending_gate: Option<(String, Option<Encoding>, gate::GateKind)>,
    large_mode: bool,
    path: Option<String>,
    encoding: Encoding,
    zoom: i32,
    /// The preview's `<details>` blocks that the user toggled (opened or closed).
    details: Vec<u32>,
    /// A copy of the editor text, kept current at each EN_CHANGE. The diff
    /// against it gives each change to `hist`, and line commands read it.
    shadow: Vec<u16>,
    hist: undo::History,
    /// Per-tab 0-based bookmarked file line indices.
    bookmarks: bookmarks::Bookmarks,
    /// The bracket at the caret and its partner, outlined in the editor.
    brackets: Option<(usize, usize)>,
    /// Last seen (mtime, len) on disk when loaded or saved, for change detection.
    disk_stamp: Option<(std::time::SystemTime, u64)>,
    /// Watch the file on disk and auto-reload to the bottom when it changes.
    follow_tail: bool,
    /// Monotonic edit revision; invalidates the viewport span cache.
    rev: u64,
    /// The block map of the last Markdown preview render, for scroll anchoring.
    pmap: PreviewMap,
    /// Stable per-tab ID used for session recovery buffer filenames.
    session_id: u64,
    /// Last edit revision flushed to the session recovery buffer.
    saved_session_rev: u64,
    /// First visible (visual) line when this tab was last left; `None` until
    /// the tab has been left once. Restored instead of scrolling to the caret.
    saved_top_line: Option<i32>,
    /// How the Tab key indents in this tab, and who decided it.
    indent: lines::IndentStyle,
    indent_source: IndentSource,
    /// `rev` when the detector last read this tab's text.
    indent_rev: u64,
    /// The .editorconfig properties of this tab's file: read at open, at
    /// reload and when Save As gives the tab another file.
    ec: editorconfig::Props,
}

/// Who set a tab's indent style. The precedence: the user's choice (status
/// bar indent menu) > .editorconfig > the detector > the saved default.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum IndentSource {
    /// No indented line yet: the saved default (Settings `indent_spaces`).
    Default,
    /// From the text, when the file opened.
    Detected,
    /// From the .editorconfig files of the file's folder and above.
    EditorConfig,
    User,
}

/// The indent of a tab, by the precedence of `IndentSource`. `user`: the
/// user's choice for this tab, if any.
fn pick_indent(user: Option<lines::IndentStyle>, ec: &editorconfig::Props, detected: Option<lines::IndentStyle>, default: lines::IndentStyle) -> (lines::IndentStyle, IndentSource) {
    if let Some(st) = user {
        return (st, IndentSource::User);
    }
    if let Some(st) = ec.indent(detected.unwrap_or(default)) {
        return (st, IndentSource::EditorConfig);
    }
    match detected {
        Some(st) => (st, IndentSource::Detected),
        None => (default, IndentSource::Default),
    }
}

impl Doc {
    /// The detector reads the text when it opens: tabs, or spaces with the
    /// step the file shows. A text with no indented line keeps `default`.
    /// .editorconfig wins over both; a choice of the user for this tab wins
    /// over all.
    fn detect_indent(&mut self, default: lines::IndentStyle) {
        self.indent_rev = self.rev;
        let user = (self.indent_source == IndentSource::User).then_some(self.indent);
        (self.indent, self.indent_source) = pick_indent(user, &self.ec, lines::detect_indent(&self.shadow), default);
    }
}

/// Where `capture` puts the change that it found.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Route {
    /// A change of the user: a new undo step.
    Record,
    /// Undo took a step back: the change becomes a redo step.
    Undone,
    /// Redo took a step back: the change becomes an undo step.
    Redone,
}

/// Menu-bar keyboard/mouse navigation while a popup is open. Written by the
/// message hook and WM_MENUSELECT *during* TrackPopupMenuEx, so it lives
/// outside App: `track_menu` holds `&mut self` across that call, and the
/// optimizer may assume nothing else changes `self` meanwhile (it did, in release).
#[derive(Default, Clone, Copy)]
struct MenuNav {
    current: usize,
    next: Option<usize>,
    from_keyboard: bool,
    /// The highlighted item opens a submenu (Right should open it, not switch).
    on_popup_item: bool,
    /// Focus is inside a submenu (Left should close it, not switch).
    in_submenu: bool,
}

thread_local! {
    static NAV: std::cell::Cell<MenuNav> = std::cell::Cell::new(MenuNav::default());
    /// `fit_scrollbars` is running. Out of App for the same reason as NAV: it is
    /// read by a re-entrant call while the outer one holds `&mut self`.
    static FITTING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// `confirm_close` is prompting. A second close request (taskbar, a queued
    /// Ctrl+Shift+W) reaches us through the prompt's message loop.
    static CLOSING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// A method that holds `&mut self` changes the editor text and captures the
    /// change itself: EN_CHANGE must not change the Doc meanwhile (see NAV).
    static SUPPRESS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// A typed character on its way into the editor: (selection start, end,
    /// text length, character) from before it. The control replaces the
    /// selection with the character, so `capture` needs no diff (2 ms at 5 MB).
    static TYPED: std::cell::Cell<Option<(usize, usize, usize, u16)>> = const { std::cell::Cell::new(None) };
    /// A colored editor runs a message with redraw off (`quiet`); nested
    /// messages run inside it as they are.
    static QUIET: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// The editor sent EN_CHANGE inside `quiet`: with word wrap on, a change
    /// of the same length (a selection replaced) can still move the wrap below.
    static EDITED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn nav() -> MenuNav {
    NAV.with(|n| n.get())
}

fn update_nav(f: impl FnOnce(&mut MenuNav)) {
    NAV.with(|n| {
        let mut v = n.get();
        f(&mut v);
        n.set(v);
    });
}

pub struct App {
    pub hwnd: HWND,
    docs: Vec<Doc>,
    cur: usize,
    pub status: Status,
    pub find_dlg: HWND,
    find_is_replace: bool,
    in_selection: bool,
    /// The part of the text that "In selection" searches.
    find_range: Option<find::FindRange>,
    /// Where the user dragged Find or Replace, in screen pixels: it opens there again.
    find_pos: Option<(i32, i32)>,
    /// What the last search said ("Found next from the top"), for the line of the dialog.
    find_note: &'static str,
    /// The line of the dialog has an answer ("5 matches") that no count writes over.
    find_line_done: bool,
    /// The next count is for an action in the dialog, not for a change in the editor.
    find_asked: bool,
    /// The matches that the editor marks while Find or Replace is open.
    marks: marks::Marks,
    font: HFONT,
    dpi: u32,
    pub settings: Settings,
    chrome: Chrome,
    menus: [HMENU; MENU_COUNT],
    /// File › Recent files, filled each time it opens (init_menu).
    recent_menu: HMENU,
    window_active: bool,
    tracking_mouse: bool,
    /// Scrollbars the active editor needs (vertical, horizontal); the rest are
    /// pushed under the window edge / status bar, as Windows 11 shows none at rest.
    bars: (bool, bool),
    shown_title: String,
    hook: HWINEVENTHOOK,
    pub accel: HACCEL,
    /// The bracket outlines last drawn (client coordinates of the editor), and
    /// the scroll position then (first visible line, horizontal position).
    bracket_rects: [Option<RECT>; 2],
    bracket_scroll: (isize, i32),
    /// Smart Word Highlighting cached viewport occurrences & rects (reused to avoid per-paint allocs).
    word_hl_hits: Vec<(usize, usize)>,
    word_hl_rects: Vec<RECT>,
    word_hl_key: Option<paint::WordHlKey>,
    word_hl_count: usize,
    word_hl_msg_active: bool,
    /// The message part shows a viewer's own text (an image's layer and tool).
    view_msg: bool,
    /// Until this tick (GetTickCount64) a viewer leaves an app message in place.
    msg_hold_until: u64,
    gutter: Gutter,
    explorer: Explorer,
    /// Dragging the pane splitter: (pointer x minus pane width at press, current physical width, starting logical width).
    split_drag: Option<(i32, i32, i32)>,
    /// Pointer is hovering over the folder pane splitter.
    split_hover: bool,
    /// Vertical side-by-side split view state (Off by default).
    view_split: split::SplitState,
    view_split_drag: Option<usize>,
    view_split_hover: Option<usize>,
    split_clone_edit: HWND,
    split_syncing: bool,
    /// Sidebar header button hover & press states.
    pane_hdr_hover: Option<chrome::PaneHeaderBtn>,
    pane_switch_hover: Option<chrome::PaneSwitch>,
    pane_hdr_pressed: Option<chrome::PaneHeaderBtn>,
    /// Dragging a file out of the folder pane.
    drag_file: Option<std::path::PathBuf>,
    /// The hover, press and held close preview of the split pane headers.
    split_hdr: split::HeaderState,
    /// The picture over a pane: "Open here" during a drag, "Closes this pane" before a close.
    overlay: pane_overlay::Overlay,
    /// The pane (or the whole editor) that a drag points at now.
    drop_hl: Option<split::DropTarget>,
    /// The tab path the pane last showed in bold (None = show it again).
    revealed: Option<Option<String>>,
    /// The focus was in the folder pane when the window was deactivated.
    tree_had_focus: bool,
    /// The editor font scaled to the editor's zoom, for the syntax colors, and
    /// what it was made for (base font, zoom numerator, denominator).
    syn_font: HFONT,
    syn_key: (usize, i32, i32),
    /// Segoe UI Symbol at the size of `syn_font`, for the arrows that the editor
    /// font does not have. Null until one shows.
    arrow_font: HFONT,
    /// The memory bitmap of the colored paint: DC, bitmap, restored handle, width, height.
    paint_buf: paint::PaintBuf,
    /// Reusable gutter back buffer (kept across paints; released in WM_DESTROY).
    gutter_buf: chrome::GdiBackBuffer,
    /// The cached 1x1 alpha-blend surface of the word highlights.
    word_hl_surf: paint::WordHlSurface,
    /// The editor in which an IME composition runs: it paints plain meanwhile.
    /// An editor, not a flag: a tab switch during a composition must not
    /// leave the other tabs plain.
    composing: HWND,
    /// The last editor paint had a layer that stays (`layers_on`).
    colored_painted: bool,
    /// The line height and the y of the first visible line for `quiet` and the paint layers.
    paint_line: (i32, i32),
    /// Re-entrancy guard while the external-change reload prompt is open.
    prompting_reload: bool,
    /// Cached viewport syntax spans (O(1) hit on unchanged repaints).
    span_cache: syntax::SpanCache,
    /// Reusable scratch buffers for colored painting (0 allocs per steady paint).
    paint_vs: Vec<usize>,
    paint_xs: Vec<i32>,
    paint_dx: Vec<i32>,
    /// A newer release was found; shows a subtle dot on Settings › Check for updates.
    update_available: bool,
    /// Cached premultiplied ARGB dot bitmap attached to IDM_CHECK_UPDATES.
    update_dot_bmp: HBITMAP,
    /// Monotonic generator for per-tab session IDs.
    next_session_id: u64,
    /// True when tab list or buffer contents changed since last session flush.
    session_dirty: bool,
    /// This process's own session directory (`session root/p{pid}`), resolved
    /// once at window creation so every save/prune/clear stays inside this
    /// window's own subdirectory and can never touch a sibling window's.
    session_dir: std::path::PathBuf,
    starting_up: bool,
    pending_startup_follow: bool,
    pending_startup_root: Option<std::path::PathBuf>,
    pending_shell_recent: Vec<String>,
    smooth_scroll: smooth_scroll::SmoothScroller,
    frame_clock: smooth_scroll::FrameClock,
    /// The tooltip of the chrome buttons (issue #124): one tool that follows the hovered button.
    chrome_tip: HWND,
    /// The text that the tooltip shows now, kept alive for TTN_GETDISPINFOW.
    chrome_tip_text: Vec<u16>,
    /// The title (line 1) that the chrome tooltip has now, so TTM_SETTITLEW goes only on a change.
    chrome_tip_title: String,
    /// WM_CHROME_TIP with lparam 1 shows the tooltip as a tracking tool until the next hover change.
    chrome_tip_tracking: bool,
    vim: vim::VimState,
    /// Files pinned to the taskbar jump list, as jumplist::pin_key keys. Read again
    /// from the jump list when the window becomes active (refresh_pins).
    pinned_paths: std::collections::HashSet<String>,
    /// Path being pinned or toggled in a child process (/PinToJumpList, /ToggleJumpListPin).
    pending_pin_path: Option<String>,
    /// A /ListJumpListPins query is running: never start a second one.
    pin_sync_running: bool,
    /// When the last query started: at most one each PIN_SYNC_GAP.
    pin_sync_at: Option<std::time::Instant>,
    /// Goes up at each pin or toggle. A query that started before it is stale.
    pin_gen: usize,
    /// The last tabs closed in this window, for Reopen closed tab.
    closed_tabs: crate::closed_tabs::ClosedTabs,
}

/// The shortest time between two reads of the jump list's pins.
const PIN_SYNC_GAP: std::time::Duration = std::time::Duration::from_secs(2);

static mut APP: *mut App = std::ptr::null_mut();

#[cfg(test)]
impl App {
    fn from_raw_parts_for_test(docs: Vec<Doc>) -> Self {
        let mut a = App {
            hwnd: std::ptr::null_mut(),
            docs,
            cur: 0,
            status: Status::empty(),
            find_dlg: std::ptr::null_mut(),
            find_is_replace: false,
            in_selection: false,
            find_note: "",
            find_line_done: false,
            find_asked: false,
            marks: marks::Marks::default(),
            find_range: None,
            find_pos: None,
            font: std::ptr::null_mut(),
            dpi: 96,
            settings: Settings::default(),
            chrome: Chrome::empty(),
            menus: [std::ptr::null_mut(); MENU_COUNT],
            recent_menu: std::ptr::null_mut(),
            window_active: true,
            tracking_mouse: false,
            bars: (true, true),
            shown_title: String::new(),
            hook: std::ptr::null_mut(),
            accel: std::ptr::null_mut(),
            bracket_rects: [None, None],
            bracket_scroll: (0, 0),
            word_hl_hits: Vec::new(),
            word_hl_rects: Vec::new(),
            word_hl_key: None,
            word_hl_count: 0,
            word_hl_msg_active: false,
            view_msg: false,
            msg_hold_until: 0,
            gutter: Gutter::empty(),
            explorer: Explorer::empty(),
            split_drag: None,
            split_hover: false,
            view_split: split::SplitState::default(),
            view_split_drag: None,
            view_split_hover: None,
            split_clone_edit: std::ptr::null_mut(),
            split_syncing: false,
            pane_hdr_hover: None,
            pane_switch_hover: None,
            pane_hdr_pressed: None,
            drag_file: None,
            split_hdr: split::HeaderState::default(),
            overlay: pane_overlay::Overlay::empty(),
            drop_hl: None,
            revealed: None,
            tree_had_focus: false,
            syn_font: std::ptr::null_mut(),
            syn_key: (0, 0, 0),
            arrow_font: std::ptr::null_mut(),
            paint_buf: paint::PaintBuf::empty(),
            gutter_buf: chrome::GdiBackBuffer::empty(),
            word_hl_surf: paint::WordHlSurface::empty(),
            composing: std::ptr::null_mut(),
            colored_painted: false,
            paint_line: (16, 0),
            prompting_reload: false,
            span_cache: syntax::SpanCache::default(),
            paint_vs: Vec::new(),
            paint_xs: Vec::new(),
            paint_dx: Vec::new(),
            update_available: false,
            update_dot_bmp: std::ptr::null_mut(),
            next_session_id: 1,
            session_dirty: false,
            starting_up: false,
            pending_startup_follow: false,
            pending_startup_root: None,
            pending_shell_recent: Vec::new(),
            smooth_scroll: smooth_scroll::SmoothScroller::default(),
            frame_clock: smooth_scroll::FrameClock::default(),
            chrome_tip: std::ptr::null_mut(),
            chrome_tip_text: Vec::new(),
            chrome_tip_title: String::new(),
            chrome_tip_tracking: false,
            session_dir: std::path::PathBuf::new(),
            vim: vim::VimState::default(),
            pinned_paths: std::collections::HashSet::new(),
            pending_pin_path: None,
            pin_sync_running: false,
            pin_sync_at: None,
            pin_gen: 0,
            closed_tabs: Default::default(),
        };
        if !a.settings.autosave {
            a.settings.autosave = true;
        }
        let _ = &mut a;
        a
    }
}

/// The single UI-thread app state (one main window per process).
pub fn app() -> &'static mut App {
    unsafe { &mut *APP }
}

pub fn try_app() -> Option<&'static mut App> {
    unsafe { APP.as_mut() }
}

pub fn create(cmd_show: i32, args: &text::Args, settings: Settings) -> Option<()> {
    unsafe {
        i18n::set_language(settings.language);
        theme::set_app_dark(settings.dark);
        let hinst = dialogs::hinstance();
        let class = wide(APP_NAME);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinst,
            hIcon: LoadIconW(hinst, 1 as _),
            hIconSm: LoadImageW(hinst, 1 as _, IMAGE_ICON, 16, 16, LR_DEFAULTCOLOR) as HICON,
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassExW(&wc);

        let initial_modal = settings.modal_mode;
        let a = Box::new(App {
            hwnd: std::ptr::null_mut(),
            docs: Vec::new(),
            cur: 0,
            status: Status::empty(),
            find_dlg: std::ptr::null_mut(),
            find_is_replace: false,
            in_selection: false,
            find_note: "",
            find_line_done: false,
            find_asked: false,
            marks: marks::Marks::default(),
            find_range: None,
            find_pos: None,
            font: std::ptr::null_mut(),
            dpi: 96,
            settings,
            chrome: Chrome::empty(),
            menus: [std::ptr::null_mut(); MENU_COUNT],
            recent_menu: std::ptr::null_mut(),
            window_active: true,
            tracking_mouse: false,
            bars: (true, true),
            shown_title: String::new(),
            hook: std::ptr::null_mut(),
            accel: accelerators(),
            bracket_rects: [None, None],
            bracket_scroll: (0, 0),
            word_hl_hits: Vec::new(),
            word_hl_rects: Vec::new(),
            word_hl_key: None,
            word_hl_count: 0,
            word_hl_msg_active: false,
            view_msg: false,
            msg_hold_until: 0,
            gutter: Gutter::empty(),
            explorer: Explorer::empty(),
            split_drag: None,
            split_hover: false,
            view_split: split::SplitState::default(),
            view_split_drag: None,
            view_split_hover: None,
            split_clone_edit: std::ptr::null_mut(),
            split_syncing: false,
            pane_hdr_hover: None,
            pane_switch_hover: None,
            pane_hdr_pressed: None,
            drag_file: None,
            split_hdr: split::HeaderState::default(),
            overlay: pane_overlay::Overlay::empty(),
            drop_hl: None,
            revealed: None,
            tree_had_focus: false,
            syn_font: std::ptr::null_mut(),
            syn_key: (0, 0, 0),
            arrow_font: std::ptr::null_mut(),
            paint_buf: paint::PaintBuf::empty(),
            gutter_buf: chrome::GdiBackBuffer::empty(),
            word_hl_surf: paint::WordHlSurface::empty(),
            composing: std::ptr::null_mut(),
            colored_painted: false,
            paint_line: (16, 0),
            prompting_reload: false,
            span_cache: syntax::SpanCache::default(),
            paint_vs: Vec::new(),
            paint_xs: Vec::new(),
            paint_dx: Vec::new(),
            update_available: false,
            update_dot_bmp: std::ptr::null_mut(),
            next_session_id: 1,
            session_dirty: false,
            starting_up: false,
            pending_startup_follow: false,
            pending_startup_root: None,
            pending_shell_recent: Vec::new(),
            smooth_scroll: smooth_scroll::SmoothScroller::default(),
            frame_clock: smooth_scroll::FrameClock::default(),
            chrome_tip: std::ptr::null_mut(),
            chrome_tip_text: Vec::new(),
            chrome_tip_title: String::new(),
            chrome_tip_tracking: false,
            session_dir: match session::default_session_dir() {
                Some(root) => session::own_session_dir(&root),
                None => {
                    let mut d = std::env::temp_dir();
                    d.push(format!("renotepad_session_p{}", std::process::id()));
                    d
                }
            },
            vim: vim::VimState::with_preset(if initial_modal == settings::ModalMode::Helix {
                vim::Preset::Helix
            } else {
                vim::Preset::Vim
            }),
            pinned_paths: std::collections::HashSet::new(),
            pending_pin_path: None,
            pin_sync_running: false,
            pin_sync_at: None,
            pin_gen: 0,
            closed_tabs: Default::default(),
        });
        APP = Box::into_raw(a);
        let a = app();

        let title = wide(APP_NAME);
        let hwnd = CreateWindowExW(
            0, class.as_ptr(), title.as_ptr(), WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT,
            std::ptr::null_mut(), std::ptr::null_mut(), hinst, std::ptr::null(),
        );
        if hwnd.is_null() {
            return None;
        }
        a.hwnd = hwnd;
        ipc::mark_window(hwnd);
        a.dpi = GetDpiForWindow(hwnd).max(96);
        a.chrome.set_dpi(a.dpi);
        theme::apply_window(hwnd);
        if a.settings.opacity < settings::OPACITY_MAX {
            theme::apply_opacity(hwnd, a.settings.opacity);
        }
        if let Some((x, y, dx, dy)) = a.settings.window {
            let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
            wp.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
            wp.rcNormalPosition = RECT { left: x, top: y, right: x + dx, bottom: y + dy };
            wp.showCmd = SW_HIDE as u32;
            SetWindowPlacement(hwnd, &wp);
        }
        // Re-run WM_NCCALCSIZE now that the title bar is ours.
        SetWindowPos(hwnd, std::ptr::null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
        DragAcceptFiles(hwnd, 1);
        // OLE drops keep File Explorer's drag picture over the window; WM_DROPFILES stays the way in if OLE refuses.
        dragdrop::register(hwnd);
        a.status = Status::create(hwnd, a.dpi);
        if a.settings.backdrop != settings::Backdrop::None {
            a.apply_backdrop();
        }
        a.gutter = Gutter::create(hwnd);
        a.chrome_tip = create_chrome_tip(hwnd);
        a.style_chrome_tip();
        if a.settings.folder_pane {
            // The pane comes back with a root that still exists. If the saved
            // root is gone, the pane stays on and the first file opened roots it.
            match a.settings.folder_root.clone().map(std::path::PathBuf::from).filter(|r| r.is_dir()) {
                Some(root) => a.pending_startup_root = Some(root),
                None => {
                    a.settings.folder_root = None;
                    a.settings.folder_root_kind = settings::RootKind::Automatic;
                }
            }
        }
        a.chrome.show_default_btn = !assoc::is_default_txt();
        a.make_font();
        a.new_tab();
        a.hook = SetWinEventHook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, std::ptr::null_mut(), Some(caret_event), GetCurrentProcessId(), GetCurrentThreadId(), WINEVENT_OUTOFCONTEXT);

        if args.print {
            // /P: print and leave without ever showing the window.
            if let Some(f) = &args.file {
                if a.load(f, None) {
                    a.print(false);
                }
            }
            DestroyWindow(hwnd);
            return Some(());
        }
        let show = if a.settings.maximized && a.settings.window.is_some() { SW_SHOWMAXIMIZED } else { cmd_show };
        ShowWindow(hwnd, show);
        UpdateWindow(hwnd);
        // An update can leave an old icon on the user's file types (issue #138).
        // A portable copy writes nothing to the registry on its own.
        if !crate::portable::on() {
            std::thread::spawn(|| {
                if let Ok(exe) = std::env::current_exe() {
                    assoc::fix_file_icons(&exe);
                }
            });
        }
        if a.settings.autosave {
            a.adopt_orphaned_sessions();
            a.restore_session();
        }
        if !args.files.is_empty() {
            let forced = if args.force_ansi {
                Some(Encoding::Ansi)
            } else if args.force_unicode {
                Some(Encoding::Utf16Le)
            } else {
                None
            };
            a.starting_up = true;
            for f in &args.files {
                if !a.open_from_command_line(f, forced) {
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                }
            }
            a.starting_up = false;
        }
        SetTimer(hwnd, STARTUP_DEFER_TIMER, 16, None);
        SetFocus(a.view());
        Some(())
    }
}

fn accelerators() -> HACCEL {
    let table: Vec<ACCEL> = accel_list().iter().map(|&(f, k, cmd)| ACCEL { fVirt: f, key: k, cmd }).collect();
    unsafe { CreateAcceleratorTableW(table.as_ptr(), table.len() as i32) }
}

/// The accelerator table: (FVIRTKEY flags, key, command). The chrome tooltips
/// name some of these keys (`chrome::tip_shortcut`); a test checks them here.
fn accel_list() -> Vec<(u8, u16, u16)> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    let c = FVIRTKEY | FCONTROL;
    let cs = c | FSHIFT;
    vec![
        (FVIRTKEY, VK_F3, IDM_FIND_NEXT),
        (FVIRTKEY | FSHIFT, VK_F3, IDM_FIND_PREV),
        (c, b'N' as u16, IDM_NEW),
        (c, b'T' as u16, IDM_NEW),
        (cs, b'N' as u16, IDM_NEW_WINDOW),
        (c, b'O' as u16, IDM_OPEN),
        (c, b'S' as u16, IDM_SAVE),
        (cs, b'S' as u16, IDM_SAVE_AS),
        (c, b'P' as u16, IDM_PRINT),
        (c, b'W' as u16, IDM_CLOSE_TAB),
        (c, VK_F4, IDM_CLOSE_TAB),
        (cs, b'W' as u16, IDM_CLOSE_WINDOW),
        (cs, b'T' as u16, IDM_REOPEN_TAB),
        (c, VK_TAB, IDM_NEXT_TAB),
        (cs, VK_TAB, IDM_PREV_TAB),
        (c, VK_NEXT, IDM_NEXT_TAB),
        (c, VK_PRIOR, IDM_PREV_TAB),
        (c, b'F' as u16, IDM_FIND),
        (cs, b'F' as u16, IDM_FIND_IN_FILES),
        (c, b'H' as u16, IDM_REPLACE),
        (c, b'G' as u16, IDM_GOTO),
        (cs, b'M' as u16, IDM_PREVIEW),
        (FVIRTKEY | FCONTROL | FALT, b'M' as u16, IDM_SPLIT_MARKDOWN),
        (FVIRTKEY | FCONTROL | FALT, b'S' as u16, IDM_SPLIT_TABS),
        (c, b'B' as u16, IDM_FOLDER_PANE),
        (cs, b'E' as u16, IDM_FOLDER_PANE_KEY),
        (cs, b'P' as u16, IDM_QUICK_OPEN),
        (cs, b'V' as u16, IDM_NEW_IMAGE_CLIPBOARD),
        (cs, b'O' as u16, IDM_OUTLINE),
        (c, b'A' as u16, IDM_SELECT_ALL),
        // Ours, not the Edit control's: Ctrl+Z reached it as a typed character.
        (c, b'Z' as u16, IDM_UNDO),
        (cs, b'Z' as u16, IDM_REDO),
        (c, b'Y' as u16, IDM_REDO),
        (c, b'D' as u16, IDM_DUPLICATE),
        (FVIRTKEY | FSHIFT | FALT, b'F' as u16, IDM_FORMAT_JSON),
        // No F2 entries here: a table accelerator swallows F2 before the
        // focused control sees it, which broke the folder tree's rename.
        // The editor subclass handles F2 (see bookmark_key_command).
        (FVIRTKEY | FSHIFT | FALT, b'S' as u16, IDM_LINE_TRIM_TRAILING),
        (FVIRTKEY, VK_F5, IDM_TIME_DATE),
        (c, VK_OEM_PLUS, IDM_ZOOM_IN),
        (c, VK_ADD, IDM_ZOOM_IN),
        (c, VK_OEM_MINUS, IDM_ZOOM_OUT),
        (c, VK_SUBTRACT, IDM_ZOOM_OUT),
        (c, b'0' as u16, IDM_ZOOM_RESET),
        (c, VK_NUMPAD0, IDM_ZOOM_RESET),
    ]
}

/// Milliseconds since Windows started.
fn now_ms() -> u64 {
    unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() }
}

/// The popups behind File, Edit, View and the settings gear (sentence case, as in Windows 11).
fn build_menus() -> ([HMENU; MENU_COUNT], HMENU) {
    unsafe {
        let add = |m: HMENU, id: u16, s: &str| {
            let w = i18n::menu_text(s);
            AppendMenuW(m, MF_STRING, id as usize, w.as_ptr());
        };
        let sep = |m: HMENU| {
            AppendMenuW(m, MF_SEPARATOR, 0, std::ptr::null());
        };

        let tr = i18n::tr();
        let file = CreatePopupMenu();
        add(file, IDM_NEW, tr.file_new_tab);
        add(file, IDM_NEW_WINDOW, tr.file_new_window);
        add(file, IDM_NEW_IMAGE, tr.file_new_image);
        add(file, IDM_NEW_IMAGE_CLIPBOARD, tr.file_new_image_clipboard);
        add(file, IDM_OPEN, tr.file_open);
        add(file, IDM_OPEN_FOLDER, tr.file_open_folder);
        add(file, IDM_QUICK_OPEN, tr.file_quick_open);
        let recent = CreatePopupMenu();
        let w = i18n::menu_text(tr.file_recent);
        AppendMenuW(file, MF_POPUP, recent as usize, w.as_ptr());
        add(file, IDM_SAVE, tr.file_save);
        add(file, IDM_SAVE_AS, tr.file_save_as);
        add(file, IDM_SAVE_ALL, tr.file_save_all);
        sep(file);
        add(file, IDM_PIN, tr.file_pin);
        add(file, IDM_REVEAL_EXPLORER, tr.file_reveal_explorer);
        add(file, IDM_PROPERTIES, tr.file_properties);
        sep(file);
        add(file, IDM_PAGE_SETUP, tr.file_page_setup);
        add(file, IDM_PRINT, tr.file_print);
        sep(file);
        add(file, IDM_CLOSE_TAB, tr.file_close_tab);
        add(file, IDM_REOPEN_TAB, tr.file_reopen_tab);
        add(file, IDM_CLOSE_WINDOW, tr.file_close_window);
        add(file, IDM_EXIT, tr.file_exit);

        let edit = CreatePopupMenu();
        add(edit, IDM_UNDO, tr.edit_undo);
        add(edit, IDM_REDO, tr.edit_redo);
        sep(edit);
        add(edit, IDM_CUT, tr.edit_cut);
        add(edit, IDM_COPY, tr.edit_copy);
        add(edit, IDM_PASTE, tr.edit_paste);
        add(edit, IDM_PASTE_LAYER, tr.edit_paste_layer);
        add(edit, IDM_DELETE, tr.edit_delete);
        add(edit, IDM_CLEAR_CANVAS, tr.edit_clear_canvas);
        sep(edit);
        add(edit, IDM_FIND, tr.edit_find);
        add(edit, IDM_FIND_IN_FILES, tr.edit_find_in_files);
        add(edit, IDM_FIND_NEXT, tr.edit_find_next);
        add(edit, IDM_FIND_PREV, tr.edit_find_prev);
        add(edit, IDM_REPLACE, tr.edit_replace);
        add(edit, IDM_GOTO, tr.edit_goto);
        sep(edit);
        add(edit, IDM_SELECT_ALL, tr.edit_select_all);
        add(edit, IDM_TIME_DATE, tr.edit_time_date);
        add(edit, IDM_DUPLICATE, tr.edit_duplicate);
        add(edit, IDM_FORMAT_JSON, tr.edit_format_json);
        let bm_menu = CreatePopupMenu();
        add(bm_menu, IDM_BOOKMARK_TOGGLE, tr.edit_bookmark_toggle);
        add(bm_menu, IDM_BOOKMARK_NEXT, tr.edit_bookmark_next);
        add(bm_menu, IDM_BOOKMARK_PREV, tr.edit_bookmark_prev);
        sep(bm_menu);
        add(bm_menu, IDM_BOOKMARK_CLEAR, tr.edit_bookmark_clear);
        sep(bm_menu);
        add(bm_menu, IDM_BOOKMARK_DELETE_LINES, tr.edit_bookmark_delete_lines);
        add(bm_menu, IDM_BOOKMARK_REMOVE_UNBOOKMARKED, tr.edit_bookmark_remove_unbookmarked);
        let bmw = i18n::menu_text(tr.edit_bookmarks);
        AppendMenuW(edit, MF_POPUP, bm_menu as usize, bmw.as_ptr());
        let line_ops = CreatePopupMenu();
        add(line_ops, IDM_LINE_REMOVE_EMPTY, tr.edit_line_remove_empty);
        add(line_ops, IDM_LINE_REMOVE_BLANK, tr.edit_line_remove_blank);
        add(line_ops, IDM_LINE_REMOVE_DUPES, tr.edit_line_remove_dupes);
        sep(line_ops);
        add(line_ops, IDM_LINE_SORT_ASC, tr.edit_line_sort_asc);
        add(line_ops, IDM_LINE_SORT_DESC, tr.edit_line_sort_desc);
        sep(line_ops);
        add(line_ops, IDM_LINE_TRIM_TRAILING, tr.edit_line_trim_trailing);
        let low = i18n::menu_text(tr.edit_line_ops);
        AppendMenuW(edit, MF_POPUP, line_ops as usize, low.as_ptr());
        sep(edit);
        add(edit, IDM_FONT, tr.edit_font);

        let view = CreatePopupMenu();
        let zoom = CreatePopupMenu();
        add(zoom, IDM_ZOOM_IN, tr.view_zoom_in);
        add(zoom, IDM_ZOOM_OUT, tr.view_zoom_out);
        add(zoom, IDM_ZOOM_RESET, tr.view_zoom_reset);
        let w = i18n::menu_text(tr.view_zoom);
        AppendMenuW(view, MF_POPUP, zoom as usize, w.as_ptr());
        add(view, IDM_FIT_WINDOW, tr.view_fit_window);
        add(view, IDM_LAYERS_PANEL, tr.view_layers_panel);
        add(view, IDM_STATUS_BAR, tr.view_status_bar);
        add(view, IDM_WRAP, tr.view_word_wrap);
        add(view, IDM_RTL, tr.view_rtl);
        add(view, IDM_SYNTAX, tr.view_syntax);
        add(view, IDM_SHOW_WHITESPACE, tr.view_show_whitespace);
        add(view, IDM_SHOW_ARROWS, tr.view_show_arrows);
        add(view, IDM_AUTO_COMPLETE, tr.view_auto_complete);
        add(view, IDM_FOLLOW_TAIL, tr.view_follow_tail);
        add(view, IDM_LINE_NUMBERS, tr.view_line_numbers);
        add(view, IDM_OUTLINE, tr.view_outline);
        add(view, IDM_COMMAND_SEARCH, tr.view_command_search);
        sep(view);
        add(view, IDM_FOLDER_PANE, tr.view_folder_pane);
        add(view, IDM_REVEAL_FILE, tr.view_reveal_file);
        add(view, IDM_PREVIEW, tr.view_markdown_preview);
        add(view, IDM_SPLIT_MARKDOWN, tr.view_split_markdown);
        add(view, IDM_SPLIT_TABS, tr.view_split_tabs);
        let split_menu = CreatePopupMenu();
        add(split_menu, IDM_SPLIT_OFF, tr.split_single);
        sep(split_menu);
        add(split_menu, IDM_SPLIT_COLUMNS, tr.split_columns);
        add(split_menu, IDM_SPLIT_ROWS, tr.split_rows);
        add(split_menu, IDM_SPLIT_GRID, tr.split_grid);
        add(split_menu, IDM_SPLIT_BSP, tr.split_bsp);
        add(split_menu, IDM_SPLIT_MAIN_STACK, tr.split_main_stack);
        sep(split_menu);
        add(split_menu, IDM_SPLIT_ADD_PANE, tr.split_add_pane);
        add(split_menu, IDM_SPLIT_CLOSE_PANE, tr.split_close_pane);
        let sw = i18n::menu_text(tr.btn_split_view);
        AppendMenuW(view, MF_POPUP, split_menu as usize, sw.as_ptr());

        let settings = CreatePopupMenu();
        add(settings, IDM_DARK, tr.settings_dark_mode);
        let backdrop_menu = CreatePopupMenu();
        add(backdrop_menu, IDM_BACKDROP_NONE, tr.settings_backdrop_none);
        add(backdrop_menu, IDM_BACKDROP_MICA, tr.settings_backdrop_mica);
        add(backdrop_menu, IDM_BACKDROP_ACRYLIC, tr.settings_backdrop_acrylic);
        let bw = i18n::menu_text(tr.settings_backdrop);
        AppendMenuW(settings, MF_POPUP, backdrop_menu as usize, bw.as_ptr());
        add(settings, IDM_OPACITY_DIALOG, tr.settings_opacity);
        let lang_menu = CreatePopupMenu();
        add(lang_menu, IDM_LANG_AUTO, tr.settings_lang_auto);
        for (id, (_, name)) in IDM_LANG.into_iter().zip(i18n::CHOICES) {
            add(lang_menu, id, name);
        }
        let lw = i18n::menu_text(tr.settings_language);
        AppendMenuW(settings, MF_POPUP, lang_menu as usize, lw.as_ptr());
        let toolbar_menu = CreatePopupMenu();
        add(toolbar_menu, IDM_TOOLBAR_PIN, tr.toolbar_btn_pin);
        add(toolbar_menu, IDM_TOOLBAR_COMMAND_SEARCH, tr.toolbar_btn_command_search);
        add(toolbar_menu, IDM_TOOLBAR_WORD_WRAP, tr.toolbar_btn_word_wrap);
        add(toolbar_menu, IDM_TOOLBAR_AUTO_COMPLETE, tr.toolbar_btn_auto_complete);
        add(toolbar_menu, IDM_TOOLBAR_LINE_NUMBERS, tr.toolbar_btn_line_numbers);
        add(toolbar_menu, IDM_TOOLBAR_SPLIT, tr.toolbar_btn_split_view);
        add(toolbar_menu, IDM_TOOLBAR_FOLDER_PANE, tr.toolbar_btn_folder_pane);
        add(toolbar_menu, IDM_TOOLBAR_PREVIEW, tr.toolbar_btn_preview);
        let tw = i18n::menu_text(tr.settings_toolbar_buttons);
        AppendMenuW(settings, MF_POPUP, toolbar_menu as usize, tw.as_ptr());
        sep(settings);
        add(settings, IDM_CHECK_UPDATES, tr.settings_check_updates);
        add(settings, IDM_AUTO_UPDATES, tr.settings_auto_updates);
        sep(settings);
        add(settings, IDM_AUTO_FORMAT_JSON, tr.settings_format_json);
        add(settings, IDM_OPEN_IN_EXISTING, tr.settings_open_in_existing);
        add(settings, IDM_AUTOSAVE, tr.settings_autosave);
        add(settings, IDM_SMOOTH_SCROLL, tr.settings_smooth_scroll);
        add(settings, IDM_TRIM_ON_SAVE, tr.settings_trim_on_save);
        let tab_menu = CreatePopupMenu();
        for (id, n) in [(IDM_TAB_WIDTH_2, 2), (IDM_TAB_WIDTH_4, 4), (IDM_TAB_WIDTH_8, 8)] {
            add(tab_menu, id, &format!("&{n}"));
        }
        let tww = i18n::menu_text(tr.settings_tab_width);
        AppendMenuW(settings, MF_POPUP, tab_menu as usize, tww.as_ptr());
        let modal_menu = CreatePopupMenu();
        add(modal_menu, IDM_MODAL_OFF, tr.settings_modal_off);
        add(modal_menu, IDM_MODAL_VIM, tr.settings_modal_vim);
        add(modal_menu, IDM_MODAL_HELIX, tr.settings_modal_helix);
        let mw = i18n::menu_text(tr.settings_modal_mode);
        AppendMenuW(settings, MF_POPUP, modal_menu as usize, mw.as_ptr());
        sep(settings);
        add(settings, IDM_IMPORT_PINS, tr.settings_import_pins);
        add(settings, IDM_FILE_ASSOC, tr.settings_file_assoc);
        sep(settings);
        add(settings, IDM_ABOUT, &tr.settings_about.replace("{app}", APP_NAME));
        ([file, edit, view, settings], recent)
    }
}

/// Zero-allocation decimal formatter: writes the digits of n as UTF-16
/// into a caller 20-unit stack buffer and returns the filled slice.
/// 20 units covers usize::MAX (20 digits); no heap, no String.
fn fmt_u32_u16(n: usize, buf: &mut [u16; 20]) -> &[u16] {
    let mut rev = [0u16; 20];
    let mut v = n;
    let mut rlen = 0usize;
    loop {
        rev[rlen] = b'0' as u16 + (v % 10) as u16;
        rlen += 1;
        v /= 10;
        if v == 0 { break; }
    }
    for i in 0..rlen {
        buf[i] = rev[rlen - 1 - i];
    }
    &buf[..rlen]
}

impl App {
    fn s(&self, v: i32) -> i32 {
        muldiv(v, self.dpi as i32, 96)
    }

    fn doc(&self) -> &Doc {
        &self.docs[self.cur]
    }

    fn doc_mut(&mut self) -> &mut Doc {
        &mut self.docs[self.cur]
    }

    /// The active tab's edit control.
    pub fn edit(&self) -> HWND {
        self.docs.get(self.cur).map_or(std::ptr::null_mut(), |d| d.edit)
    }

    /// The active tab's Markdown preview: over its editor, or beside it in the live split.
    /// Null while the tab shows only the editor.
    fn preview(&self) -> HWND {
        self.docs.get(self.cur).map_or(std::ptr::null_mut(), |d| d.preview)
    }

    fn image_view(&self) -> HWND {
        self.docs.get(self.cur).map_or(std::ptr::null_mut(), |d| d.image_view)
    }

    fn table_view(&self) -> HWND {
        self.docs.get(self.cur).map_or(std::ptr::null_mut(), |d| d.table_view)
    }

    fn pdf_view(&self) -> HWND {
        self.docs.get(self.cur).map_or(std::ptr::null_mut(), |d| d.pdf_view)
    }

    fn gate(&self) -> HWND {
        self.docs.get(self.cur).map_or(std::ptr::null_mut(), |d| d.gate)
    }

    /// The preview stands over the editor. In the live split it stands beside the editor,
    /// and the user edits the text there.
    fn preview_covers(&self) -> bool {
        !self.preview().is_null() && !self.view_split.is_markdown_live()
    }

    fn overlay_active(&self) -> bool {
        self.preview_covers()
            || !self.image_view().is_null()
            || !self.table_view().is_null()
            || !self.pdf_view().is_null()
            || !self.gate().is_null()
    }

    fn view(&self) -> HWND {
        self.doc_view(self.cur)
    }

    /// What gets the focus when the window does: the active tab's view, or the
    /// second pane of its file when that had it.
    fn focus_view(&self) -> HWND {
        let pane = self.pane_edit();
        if pane != self.edit() { pane } else { self.view() }
    }

    /// What tab `k` shows: its gate, PDF, table or image viewer, its Markdown
    /// preview (not in the live split), else its editor.
    fn doc_view(&self, k: usize) -> HWND {
        let Some(d) = self.docs.get(k) else { return std::ptr::null_mut() };
        for h in [d.gate, d.pdf_view, d.table_view, d.image_view] {
            if !h.is_null() {
                return h;
            }
        }
        if d.preview.is_null() || self.view_split.is_markdown_live() { d.edit } else { d.preview }
    }

    fn make_font(&mut self) {
        unsafe {
            if !self.font.is_null() {
                DeleteObject(self.font);
            }
            let mut lf: LOGFONTW = std::mem::zeroed();
            lf.lfHeight = -muldiv(self.settings.point_size, self.dpi as i32, 720);
            lf.lfWeight = self.settings.weight;
            lf.lfItalic = self.settings.italic as u8;
            lf.lfCharSet = self.settings.charset;
            for (d, s) in lf.lfFaceName.iter_mut().zip(self.settings.face.encode_utf16().take(31)) {
                *d = s;
            }
            self.font = CreateFontIndirectW(&lf);
            // A new font may reuse the old handle's value.
            self.syn_key = (0, 0, 0);
            for d in &self.docs {
                SendMessageW(d.edit, WM_SETFONT, self.font as usize, 1);
                set_tab_stops(d.edit, self.settings.tab_width);
            }
            if !self.split_clone_edit.is_null() {
                SendMessageW(self.split_clone_edit, WM_SETFONT, self.font as usize, 1);
                set_tab_stops(self.split_clone_edit, self.settings.tab_width);
            }
        }
        self.layout();
        self.fit_scrollbars();
    }

    /// A new edit control (hidden). Word wrap is decided by WS_HSCROLL, so
    /// toggling it means making new controls and carrying the text across.
    fn make_edit(&self, text: &[u16], sel: (usize, usize), modified: bool, zoom: i32) -> HWND {
        unsafe {
            let mut style = WS_CHILD | WS_CLIPSIBLINGS | WS_VSCROLL | ES_MULTILINE as u32 | ES_NOHIDESEL as u32;
            if !self.settings.wrap {
                style |= WS_HSCROLL;
            }
            let class = wide("Edit");
            // At the editor's size before the text goes in: at width 0 a wrapped
            // text breaks after each character, and 500 KB took 9 s to wrap.
            let (x, y, w, h) = self.edit_rect();
            // Right-to-left editing. The control does not mirror itself: it turns this
            // style into right-aligned text, right-to-left reading and a scrollbar at
            // the left. Its client coordinates still start at the left.
            let ex_style = if self.settings.rtl { WS_EX_LAYOUTRTL } else { 0 };
            let edit = CreateWindowExW(ex_style, class.as_ptr(), std::ptr::null(), style, x, y, w, h, self.hwnd, EDIT_ID as HMENU, dialogs::hinstance(), std::ptr::null());
            SendMessageW(edit, EM_SETEXTENDEDSTYLE, ES_EX_ALLOWEOL_ALL | ES_EX_CONVERT_EOL_ON_PASTE | ES_EX_ZOOMABLE, (ES_EX_ALLOWEOL_ALL | ES_EX_CONVERT_EOL_ON_PASTE | ES_EX_ZOOMABLE) as isize);
            SendMessageW(edit, EM_SETLIMITTEXT, 0, 0);
            SendMessageW(edit, WM_SETFONT, self.font as usize, 0);
            SendMessageW(edit, EM_SETMARGINS, (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize, 0);
            set_tab_stops(edit, self.settings.tab_width);
            SendMessageW(edit, EM_SETENDOFLINE, if text.is_empty() { EC_ENDOFLINE_CRLF } else { EC_ENDOFLINE_DETECTFROMCONTENT }, 0);
            SetWindowSubclass(edit, Some(edit_subclass), 1, 0);
            theme::apply_control(edit, "DarkMode_Explorer");
            self.pad_edit(edit);
            if !text.is_empty() {
                set_edit_text(edit, text);
            }
            SendMessageW(edit, EM_SETMODIFY, modified as usize, 0);
            SendMessageW(edit, EM_SETSEL, sel.0, sel.1 as isize);
            if zoom != 100 {
                SendMessageW(edit, EM_SETZOOM, zoom as usize, 100);
            }
            // The status bar must stay above editors that reach under it.
            SetWindowPos(self.status.hwnd, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            edit
        }
    }

    fn client_width(&self) -> i32 {
        let mut rc: RECT = unsafe { std::mem::zeroed() };
        unsafe { GetClientRect(self.hwnd, &mut rc) };
        rc.right
    }

    pub fn active_edit(&self) -> HWND {
        if self.docs.is_empty() || self.preview_covers() {
            std::ptr::null_mut()
        } else {
            self.edit()
        }
    }

    fn gutter_width(&mut self) -> i32 {
        if !self.settings.line_numbers || self.docs.is_empty() || self.overlay_active() || self.gutter.hwnd.is_null() {
            return 0;
        }
        let e = self.edit();
        if e.is_null() {
            return 0;
        }
        let lines = unsafe { SendMessageW(e, EM_GETFILELINECOUNT, 0, 0).max(1) as usize };
        let font = self.syntax_font(e);
        gutter::calc_width(self.gutter.hwnd, font, self.dpi, lines)
    }

    fn sync_gutter(&mut self) {
        if !self.settings.line_numbers || self.docs.is_empty() || self.overlay_active() {
            return;
        }
        let w = self.gutter_width();
        if w != self.gutter.width {
            self.layout();
        } else {
            self.gutter.invalidate();
        }
    }

    pub fn paint_gutter(&mut self, hwnd: HWND) {
        unsafe {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            self.paint_gutter_dc(hwnd, hdc);
            EndPaint(hwnd, &ps);
        }
    }

    pub fn paint_gutter_dc(&mut self, hwnd: HWND, hdc: HDC) {
        let e = self.active_edit();
        unsafe {
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            let (w, h) = (rc.right.max(1), rc.bottom.max(1));
            let mem = self.gutter_buf.ensure(hdc, w, h);
            if mem.is_null() { return; }

            let p = theme::palette();
            let (bg, _) = theme::syntax_colors();
            theme::fill(mem, &rc, bg);
            // The line is at the side of the text, the bookmarks at the other side.
            let rtl = self.settings.rtl;
            let line_x = if rtl { 0 } else { rc.right - 1 };
            theme::fill(mem, &RECT { left: line_x, top: 0, right: line_x + 1, bottom: rc.bottom }, p.separator);

            if !e.is_null() {
                let font = self.syntax_font(e);
                let old_font = SelectObject(mem, font);
                SetBkMode(mem, TRANSPARENT as i32);
                let mut tm: TEXTMETRICW = std::mem::zeroed();
                GetTextMetricsW(mem, &mut tm);
                let line_h = tm.tmHeight.max(1);

                let mut view: RECT = std::mem::zeroed();
                SendMessageW(e, EM_GETRECT, 0, &mut view as *mut RECT as isize);

                let first_vis = SendMessageW(e, EM_GETFIRSTVISIBLELINE, 0, 0).max(0) as usize;
                let total_vis = SendMessageW(e, EM_GETLINECOUNT, 0, 0).max(1) as usize;
                let (sel_start, _) = self.sel();
                let caret_line = SendMessageW(e, EM_FILELINEFROMCHAR, sel_start, 0).max(0) as usize;

                let mut prev_file_line = if first_vis > 0 {
                    let prev_ch = SendMessageW(e, EM_LINEINDEX, first_vis - 1, 0);
                    (prev_ch >= 0).then(|| SendMessageW(e, EM_FILELINEFROMCHAR, prev_ch as usize, 0).max(0) as usize)
                } else {
                    None
                };

                let right_pad = if rtl { self.s(16) } else { self.s(10) + 1 };
                let mark_x = if rtl { rc.right - self.s(4) - self.s(7) } else { self.s(4) };
                let mut vis = first_vis;
                while vis < total_vis {
                    let y = view.top + (vis - first_vis) as i32 * line_h;
                    if y >= rc.bottom {
                        break;
                    }
                    let ch = SendMessageW(e, EM_LINEINDEX, vis, 0);
                    if ch < 0 {
                        break;
                    }
                    let file_line = SendMessageW(e, EM_FILELINEFROMCHAR, ch as usize, 0).max(0) as usize;
                    if prev_file_line != Some(file_line) && y + line_h > 0 {
                        if self.doc().bookmarks.contains(file_line) {
                            gutter::paint_bookmark_marker(mem, mark_x, y, line_h, self.dpi, theme::is_dark());
                        }
                        let mut label_buf = [0u16; 20];
                        let label_w = fmt_u32_u16(file_line + 1, &mut label_buf);
                        SetTextColor(mem, if file_line == caret_line { p.text_secondary } else { p.text_inactive });
                        let mut tr = RECT { left: 0, top: y, right: (rc.right - right_pad).max(0), bottom: y + line_h };
                        DrawTextW(mem, label_w.as_ptr(), label_w.len() as i32, &mut tr, DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
                    }
                    prev_file_line = Some(file_line);
                    vis += 1;
                }
                SelectObject(mem, old_font);
            }

            BitBlt(hdc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
        }
    }

    pub fn click_gutter(&mut self, y: i32) {
        let e = self.active_edit();
        if e.is_null() {
            return;
        }
        let font = self.syntax_font(e);
        unsafe {
            let dc = GetDC(e);
            let old = SelectObject(dc, font);
            let mut tm: TEXTMETRICW = std::mem::zeroed();
            GetTextMetricsW(dc, &mut tm);
            SelectObject(dc, old);
            ReleaseDC(e, dc);
            let line_h = tm.tmHeight.max(1);
            let mut view: RECT = std::mem::zeroed();
            SendMessageW(e, EM_GETRECT, 0, &mut view as *mut RECT as isize);
            let first_vis = SendMessageW(e, EM_GETFIRSTVISIBLELINE, 0, 0).max(0) as i32;
            let total_vis = SendMessageW(e, EM_GETLINECOUNT, 0, 0).max(1) as i32;
            let vis = (first_vis + (y - view.top).div_euclid(line_h)).clamp(0, total_vis - 1) as usize;
            let ch = SendMessageW(e, EM_LINEINDEX, vis, 0);
            if ch >= 0 {
                let file_line = SendMessageW(e, EM_FILELINEFROMCHAR, ch as usize, 0).max(0) as usize;
                self.doc_mut().bookmarks.toggle(file_line);
                self.schedule_autosave();
                SetFocus(e);
                SendMessageW(e, EM_SETSEL, ch as usize, ch as isize);
                SendMessageW(e, EM_SCROLLCARET, 0, 0);
            }
        }
        self.update_status();
        self.update_brackets();
        self.gutter.invalidate();
    }

    fn layout(&mut self) {
        let gw = self.gutter_width();
        self.gutter.width = gw;
        unsafe {
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(self.hwnd, &mut rc);
            let top = self.chrome.top_height();
            let sh = if self.settings.status_bar { self.status.height() } else { 0 };
            let height = (rc.bottom - sh - top).max(0);
            let pane = self.pane_width();
            let left = self.editor_left();
            let dragging = self.split_drag.is_some() || self.view_split_drag.is_some();
            let multi_geo = self.multi_split_geo();
            let chromes = self.pane_chromes();
            let tree = self.explorer.hwnd;
            let edit = self.edit();
            let p = self.preview();
            let iv = self.image_view();
            let tv = self.table_view();
            let pdf = self.pdf_view();
            let g = self.gate();

            let flags = SWP_NOZORDER | SWP_NOACTIVATE;
            let mut hdwp = BeginDeferWindowPos(13);
            // The style, not IsWindowVisible: that is false while the main window is hidden.
            let styled = |h: HWND| !h.is_null() && (GetWindowLongW(h, GWL_STYLE) as u32 & WS_VISIBLE != 0);
            let main = self.hwnd;
            let mut defer = |h: HWND, x: i32, y: i32, w: i32, ht: i32, f: u32| {
                // Already there: SWP_NOCOPYBITS would repaint the whole view for a
                // layout that moves nothing (a click in the other split pane).
                let shown = styled(h);
                if (shown || f & SWP_SHOWWINDOW == 0) && (!shown || f & SWP_HIDEWINDOW == 0) {
                    let mut r: RECT = std::mem::zeroed();
                    GetWindowRect(h, &mut r);
                    MapWindowPoints(std::ptr::null_mut(), main, (&mut r as *mut RECT).cast(), 2);
                    if (r.left, r.top, r.right - r.left, r.bottom - r.top) == (x, y, w, ht) {
                        return;
                    }
                }
                if !hdwp.is_null() {
                    hdwp = DeferWindowPos(hdwp, h, std::ptr::null_mut(), x, y, w, ht, f);
                } else {
                    SetWindowPos(h, std::ptr::null_mut(), x, y, w, ht, f);
                }
            };

            let (fbox, pbox, results) = (self.explorer.filter_edit, self.explorer.pattern_edit, self.explorer.results);
            if pane > 0 && !tree.is_null() {
                let hdr = self.pane_filter_rect().bottom - top;
                let [switch, first, second] = self.pane_filter_rows();
                for (h, row) in [(fbox, first), (pbox, second)] {
                    if h.is_null() {
                        continue;
                    }
                    let (_, er, _) = self.chrome.pane_filter_parts(&row);
                    let show = if row.bottom > row.top { SWP_SHOWWINDOW } else if styled(h) { SWP_HIDEWINDOW } else { 0 };
                    defer(h, er.left, er.top, (er.right - er.left).max(0), (er.bottom - er.top).max(0), flags | show);
                }
                let toggles = self.chrome.pane_switch_parts(&switch);
                self.explorer.place_toggle_tips(if self.explorer.text_mode() { [toggles[2].1, toggles[3].1] } else { [std::mem::zeroed(); 2] });
                // The tree and the filter view share one place; the filter state picks the one that shows.
                let (show, hide) = if self.explorer.filter_active() { (results, tree) } else { (tree, results) };
                defer(show, 0, top + hdr, pane, (height - hdr).max(0), flags | SWP_SHOWWINDOW);
                if !hide.is_null() {
                    defer(hide, 0, top + hdr, pane, (height - hdr).max(0), flags | if styled(hide) { SWP_HIDEWINDOW } else { 0 });
                }
            } else if styled(tree) || styled(fbox) || styled(pbox) || styled(results) {
                let focus = GetFocus();
                self.explorer.place_toggle_tips([std::mem::zeroed(); 2]);
                for h in [tree, results, fbox, pbox] {
                    if !h.is_null() {
                        ShowWindow(h, SW_HIDE);
                    }
                }
                if self.explorer.owns(focus) {
                    SetFocus(self.view());
                }
            }

            let gut_vis = !self.gutter.hwnd.is_null() && (GetWindowLongW(self.gutter.hwnd, GWL_STYLE) as u32 & WS_VISIBLE != 0);
            if gw > 0 {
                let gp = if self.view_split.is_multi() { self.view_split.active_pane().min(chromes.len().saturating_sub(1)) } else { 0 };
                let (gx, gy, gwid, gh) = match chromes.get(gp) {
                    Some(c) => (c.content.left, c.content.top, c.content.width(), c.content.height()),
                    None => (left, top, (rc.right - left).max(0), height),
                };
                // Right-to-left: the numbers sit at the edge the text starts from.
                let gx = if self.settings.rtl { gx + (gwid - gw).max(0) } else { gx };
                defer(self.gutter.hwnd, gx, gy, gw, gh, flags | SWP_NOCOPYBITS | if gut_vis { 0 } else { SWP_SHOWWINDOW });
            } else if gut_vis {
                ShowWindow(self.gutter.hwnd, SW_HIDE);
            }

            let multi_on = self.view_split.is_multi() && multi_geo.is_some();
            if let (true, Some(ref mg)) = (self.view_split.is_multi(), &multi_geo) {
                let panes = self.view_split.panes().to_vec();
                let active_pane = self.view_split.active_pane().min(mg.panes.len().saturating_sub(1));
                for (pane_idx, &tab_idx) in panes.iter().enumerate() {
                    if pane_idx < mg.panes.len() && tab_idx < self.docs.len() {
                        let pr = chromes.get(pane_idx).map_or(mg.panes[pane_idx], |c| c.content);
                        let h = self.docs[tab_idx].edit;
                        // A viewer (table, image, PDF, gate, preview) fills
                        // its own pane, not the whole editor area.
                        let top = self.doc_view(tab_idx);
                        if !top.is_null() && top != h {
                            defer(top, pr.left, pr.top, pr.width(), pr.height(), flags | SWP_NOCOPYBITS | SWP_SHOWWINDOW);
                            continue;
                        }
                        if !h.is_null() {
                            let (ex, ew) = if pane_idx == active_pane && gw > 0 {
                                // The gutter takes the left edge, or the right edge in RTL.
                                let x = if self.settings.rtl { pr.left } else { pr.left + gw };
                                (x, (pr.width() - gw).max(0))
                            } else {
                                (pr.left, pr.width())
                            };
                            defer(h, ex, pr.top, ew, pr.height(), flags | SWP_NOCOPYBITS | SWP_SHOWWINDOW);
                        }
                    }
                }
            } else if !edit.is_null() {
                let (x, y, w, h) = self.edit_rect();
                let ef = if dragging { flags | SWP_NOCOPYBITS } else { flags };
                defer(edit, x, y, w, h, ef);
            }
            if !p.is_null() && !multi_on {
                // RichEdit re-wraps on a resize but repaints only the new strip;
                // without NOCOPYBITS the old wrap stays on screen while the user drags.
                let (px, py, pw, ph) = match (self.view_split.is_markdown_live(), chromes.get(1)) {
                    (true, Some(c)) => (c.content.left, c.content.top, c.content.width(), c.content.height()),
                    _ => (left, top, (rc.right - left).max(0), height),
                };
                defer(p, px, py, pw, ph, flags | SWP_NOCOPYBITS);
            }
            if !self.split_clone_edit.is_null() { if let (true, Some(c)) = (self.view_split.is_same_doc(), chromes.get(1)) { defer(self.split_clone_edit, c.content.left, c.content.top, c.content.width(), c.content.height(), flags | SWP_NOCOPYBITS | SWP_SHOWWINDOW); } else { ShowWindow(self.split_clone_edit, SW_HIDE); } }
            // In a multi-pane split the pane loop above placed the viewers.
            for v in [iv, tv, pdf, g] {
                if !v.is_null() && !multi_on {
                    defer(v, left, top, (rc.right - left).max(0), height, flags | SWP_NOCOPYBITS);
                }
            }
            if !dragging {
                let st_vis = GetWindowLongW(self.status.hwnd, GWL_STYLE) as u32 & WS_VISIBLE != 0;
                let st_flag = if self.settings.status_bar {
                    if st_vis { 0 } else { SWP_SHOWWINDOW }
                } else if st_vis {
                    SWP_HIDEWINDOW
                } else {
                    0
                };
                defer(self.status.hwnd, 0, rc.bottom - sh, rc.right, sh, flags | st_flag);
            }
            if !hdwp.is_null() {
                EndDeferWindowPos(hdwp);
            }

            if pane > 0 && !dragging {
                InvalidateRect(self.hwnd, &self.splitter_rect(), 0);
                InvalidateRect(self.hwnd, &self.pane_header_rect(), 0);
                InvalidateRect(self.hwnd, &self.pane_filter_rect(), 0);
            }
            if let Some(ref mg) = multi_geo {
                for h in &mg.handles {
                    let hr = pane_rect_to_win(h.rect);
                    InvalidateRect(self.hwnd, &hr, 0);
                }
            }
            for c in &chromes {
                InvalidateRect(self.hwnd, &pane_rect_to_win(c.pane), 0);
            }
            if gw > 0 {
                self.gutter.invalidate();
            }
            if !edit.is_null() {
                self.pad_edit(edit);
            }
            self.pad_edit(self.split_clone_edit);
            if self.view_split.is_multi() {
                for &tab_idx in self.view_split.panes() {
                    if tab_idx != self.cur && tab_idx < self.docs.len() && !self.docs[tab_idx].edit.is_null() {
                        self.pad_edit(self.docs[tab_idx].edit);
                    }
                }
            }
            if !p.is_null() {
                self.pad_edit(p);
                if preview::width_changed(p) {
                    SetTimer(self.hwnd, PREVIEW_TIMER, 150, None);
                }
            }
        }
        // A pane moved: the overlay follows it (or goes).
        self.refresh_pane_overlay();
    }

    /// Where the active editor goes: (x, y, width, height) in the client area.
    fn edit_rect(&self) -> (i32, i32, i32, i32) {
        unsafe {
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(self.hwnd, &mut rc);
            let top = self.chrome.top_height();
            let sh = if self.settings.status_bar { self.status.height() } else { 0 };
            let height = (rc.bottom - sh - top).max(0);
            let area_left = self.editor_left();
            // RTL: the gutter sits on the right, so the editor keeps the left edge.
            let (gut_l, gut_r) = if self.settings.rtl { (0, self.gutter.width) } else { (self.gutter.width, 0) };
            if let Some(mg) = self.multi_split_geo() {
                let ap = if self.view_split.is_multi() {
                    self.view_split.active_pane().min(mg.panes.len().saturating_sub(1))
                } else {
                    0
                };
                let pr = self.pane_chromes().get(ap).map_or(mg.panes[ap], |c| c.content);
                let left = pr.left + gut_l;
                let (_, h) = self.bars;
                let extra_h = if h || self.settings.wrap { 0 } else { GetSystemMetricsForDpi(SM_CYHSCROLL, self.dpi) };
                return (left, pr.top, (pr.right - left - gut_r).max(0), pr.height() + extra_h);
            }
            let split_geo = self.view_split.compute_layout(area_left, (rc.right - area_left).max(0), self.s(SPLIT_W), self.s(split::MIN_PANE_PX));
            let left = area_left + gut_l;
            let pane_right = split_geo.map_or(rc.right, |g| g.left.0 + g.left.1);
            // An unneeded scrollbar is pushed past the window edge / under the status bar.
            let (v, h) = self.bars;
            // RTL has the vertical bar at the left. Beside the folder pane there is no
            // window edge to push it past: there it stays, and shows disabled.
            let no_edge = split_geo.is_some() || (self.settings.rtl && area_left > 0);
            let extra_w = if v || no_edge { 0 } else { GetSystemMetricsForDpi(SM_CXVSCROLL, self.dpi) };
            let extra_h = if h || self.settings.wrap { 0 } else { GetSystemMetricsForDpi(SM_CYHSCROLL, self.dpi) };
            let left = if self.settings.rtl { left - extra_w } else { left };
            (left, top, (pane_right - area_left - self.gutter.width).max(0) + extra_w, height + extra_h)
        }
    }

    /// The pane shows: turned on, with a root, in a window wide enough.
    fn pane_shown(&self) -> bool {
        self.settings.folder_pane && self.explorer.root().is_some() && self.client_width() >= self.s(PANE_HIDE_BELOW)
    }

    /// Width of the folder pane in pixels, 0 when it is hidden.
    fn pane_width(&self) -> i32 {
        if !self.pane_shown() {
            return 0;
        }
        let max = (self.client_width() * 2 / 5).max(self.s(PANE_MIN));
        match self.split_drag {
            Some((_, 0, _)) => 0,
            Some((_, cur_px, _)) => cur_px.clamp(self.s(PANE_MIN), max),
            None => self.s(self.settings.folder_width).clamp(self.s(PANE_MIN), max),
        }
    }

    /// Where the editor starts: right of the pane and its splitter.
    fn editor_left(&self) -> i32 {
        let w = self.pane_width();
        if w > 0 { w + self.s(SPLIT_W) } else { 0 }
    }

    fn pane_header_rect(&self) -> RECT {
        let w = self.pane_width();
        let top = self.chrome.top_height();
        RECT { left: 0, top, right: w, bottom: if w > 0 { top + self.chrome.pane_header_height() } else { top } }
    }

    /// The rows under the pane header: the switch between names and text, the box,
    /// and the box of the file names, which is empty in names mode.
    fn pane_filter_rows(&self) -> [RECT; 3] {
        let h = self.pane_header_rect();
        let on = h.right > h.left;
        let row = self.chrome.pane_filter_height();
        let mut top = h.bottom;
        [(on, self.chrome.pane_switch_height()), (on, row), (on && self.explorer.text_mode(), row)].map(|(shows, height)| {
            let r = RECT { left: h.left, top, right: h.right, bottom: top + if shows { height } else { 0 } };
            top = r.bottom;
            r
        })
    }

    /// All rows of the filter under the pane header.
    fn pane_filter_rect(&self) -> RECT {
        let [first, _, last] = self.pane_filter_rows();
        RECT { bottom: last.bottom, ..first }
    }

    fn paint_pane_filter(&mut self, hdc: HDC) {
        let [switch, first, second] = self.pane_filter_rows();
        if switch.right <= switch.left {
            return;
        }
        let s = &self.settings;
        let look = chrome::SwitchLook { text: self.explorer.text_mode(), case: s.files_match_case, regex: s.files_regex, hover: self.pane_switch_hover };
        self.chrome.paint_pane_switch(hdc, &switch, look);
        for (row, f, pattern) in [(first, self.explorer.filter_edit, false), (second, self.explorer.pattern_edit, true)] {
            if row.bottom > row.top {
                let has_text = !f.is_null() && unsafe { GetWindowTextLengthW(f) } > 0;
                let focused = !f.is_null() && unsafe { GetFocus() } == f;
                self.chrome.paint_pane_filter(hdc, &row, has_text, focused, pattern);
            }
        }
    }

    /// A click on the rows of the filter. false = it was elsewhere.
    fn pane_filter_down(&mut self, x: i32, y: i32) -> bool {
        let inside = |r: &RECT| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
        let [switch, first, second] = self.pane_filter_rows();
        if inside(&switch) {
            if let Some(part) = self.chrome.pane_switch_hit(&switch, self.explorer.text_mode(), x, y) {
                self.pane_switch(part);
                unsafe { SetFocus(self.explorer.filter_edit) };
            }
            return true;
        }
        for (row, edit) in [(first, self.explorer.filter_edit), (second, self.explorer.pattern_edit)] {
            if !inside(&row) {
                continue;
            }
            let (_, _, clear) = self.chrome.pane_filter_parts(&row);
            unsafe {
                if inside(&clear) && GetWindowTextLengthW(edit) > 0 {
                    if edit == self.explorer.filter_edit {
                        KillTimer(self.hwnd, FILTER_TIMER);
                        self.explorer.clear_filter();
                    } else {
                        dialogs::set_text(edit, "");
                    }
                }
                SetFocus(edit);
                InvalidateRect(self.hwnd, &row, 0);
            }
            return true;
        }
        false
    }

    /// Filter now, without waiting for the debounce timer.
    pub(super) fn flush_filter(&mut self) {
        unsafe { KillTimer(self.hwnd, FILTER_TIMER) };
        self.run_filter(false);
    }

    /// A key that a box of the pane gave to the app. false = the key is not for us.
    fn filter_key(&mut self, vk: u16, from: HWND) -> bool {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_DOWN, VK_ESCAPE, VK_RETURN, VK_TAB};
        let text_mode = self.explorer.text_mode();
        let has_text = if text_mode { !self.explorer.filter_text().is_empty() } else { !self.explorer.filter_text().trim().is_empty() };
        match vk {
            VK_TAB if text_mode => {
                let other = if from == self.explorer.filter_edit { self.explorer.pattern_edit } else { self.explorer.filter_edit };
                unsafe {
                    SetFocus(other);
                    SendMessageW(other, EM_SETSEL, 0, -1);
                }
            }
            0x43 if text_mode => self.pane_switch(chrome::PaneSwitch::Case), // Alt+C
            0x52 if text_mode => self.pane_switch(chrome::PaneSwitch::Regex), // Alt+R
            VK_TAB | 0x43 | 0x52 => return false,
            VK_ESCAPE if has_text || self.explorer.filter_active() => {
                unsafe { KillTimer(self.hwnd, FILTER_TIMER) };
                self.explorer.clear_filter();
                unsafe { InvalidateRect(self.hwnd, &self.pane_filter_rect(), 0) };
            }
            VK_ESCAPE => unsafe {
                SetFocus(self.view());
            },
            VK_DOWN if has_text => {
                self.flush_filter();
                self.explorer.focus_results();
            }
            VK_DOWN => unsafe {
                SetFocus(self.explorer.hwnd);
            },
            VK_RETURN if has_text && text_mode => {
                // Enter starts a new search at once. When it is the one that shows, it opens the first match.
                let current = self.explorer.text_current(&self.files_query());
                self.flush_filter();
                if let Some(h) = self.explorer.first_hit().filter(|_| current) {
                    self.open_hit(&h);
                }
            }
            VK_RETURN if has_text => {
                self.flush_filter();
                if let Some(p) = self.explorer.first_match() {
                    self.open_path(&p.to_string_lossy(), None);
                }
            }
            _ => {}
        }
        true
    }

    fn paint_pane_header(&mut self, hdc: HDC) {
        let r = self.pane_header_rect();
        if r.right > r.left {
            let title = self.explorer.root_name().unwrap_or("");
            self.chrome.paint_pane_header(hdc, &r, title, self.pane_hdr_hover, self.pane_hdr_pressed);
        }
    }

    fn split_area(&self) -> split::PaneRect {
        let mut rc: RECT = unsafe { std::mem::zeroed() };
        unsafe { GetClientRect(self.hwnd, &mut rc) };
        let top = self.chrome.top_height();
        let sh = if self.settings.status_bar { self.status.height() } else { 0 };
        let area_left = self.editor_left();
        split::PaneRect::new(area_left, top, rc.right.max(area_left), (rc.bottom - sh).max(top))
    }

    fn multi_split_geo(&self) -> Option<split::MultiSplitGeometry> {
        self.view_split.compute_multi_layout(self.split_area(), self.s(SPLIT_W), self.s(split::MIN_PANE_PX))
    }

    fn hit_split_handle(&self, x: i32, y: i32) -> Option<usize> {
        let mg = self.multi_split_geo()?;
        mg.handles.iter().position(|h| h.rect.contains(x, y))
    }

    fn view_splitter_rect(&self) -> RECT {
        let Some(mg) = self.multi_split_geo() else {
            return RECT { left: 0, top: 0, right: 0, bottom: 0 };
        };
        let mut iter = mg.handles.iter();
        let Some(first) = iter.next() else {
            return RECT { left: 0, top: 0, right: 0, bottom: 0 };
        };
        let mut u = pane_rect_to_win(first.rect);
        for h in iter {
            let r = pane_rect_to_win(h.rect);
            u.left = u.left.min(r.left);
            u.top = u.top.min(r.top);
            u.right = u.right.max(r.right);
            u.bottom = u.bottom.max(r.bottom);
        }
        u
    }

    fn paint_view_splitter(&mut self, hdc: HDC) {
        let Some(mg) = self.multi_split_geo() else {
            return;
        };
        let p = theme::palette();
        for (idx, h) in mg.handles.iter().enumerate() {
            let r = pane_rect_to_win(h.rect);
            if r.right <= r.left || r.bottom <= r.top {
                continue;
            }
            theme::fill_opaque(hdc, &r, p.surface);
            let active = self.view_split_drag == Some(idx) || self.view_split_hover == Some(idx);
            let col = if active { p.accent } else { p.line };
            let bar = if active { self.s(2).max(2) } else { self.s(1).max(1) };
            let line_r = match h.axis {
                split::SplitAxis::Vertical => {
                    let x = r.left + (r.right - r.left - bar) / 2;
                    RECT { left: x, top: r.top, right: x + bar, bottom: r.bottom }
                }
                split::SplitAxis::Horizontal => {
                    let y = r.top + (r.bottom - r.top - bar) / 2;
                    RECT { left: r.left, top: y, right: r.right, bottom: y + bar }
                }
            };
            theme::fill_opaque(hdc, &line_r, col);
        }
    }

    fn apply_split_visibility(&mut self) {
        self.schedule_autosave();
        // A pane went: its header hover, press and preview go too.
        self.split_hdr.clamp(if self.view_split.is_open() { self.view_split.pane_count() } else { 0 });
        let md_live = self.view_split.is_markdown_live();
        let multi_panes: Vec<usize> = self.view_split.panes().to_vec();
        unsafe {
            for (k, d) in self.docs.iter().enumerate() {
                let in_multi = !multi_panes.is_empty() && multi_panes.contains(&k);
                let has_overlay = (!d.preview.is_null() && !(k == self.cur && md_live))
                    || !d.image_view.is_null()
                    || !d.table_view.is_null()
                    || !d.pdf_view.is_null()
                    || !d.gate.is_null();
                let show_edit = (k == self.cur || in_multi) && !has_overlay;
                ShowWindow(d.edit, if show_edit { SW_SHOW } else { SW_HIDE });
                // A tab in a split pane shows its viewer there (layout places
                // it); a tab that left the panes hides its viewer.
                if k != self.cur && !in_multi {
                    for v in [d.preview, d.image_view, d.table_view, d.pdf_view, d.gate] {
                        if !v.is_null() {
                            ShowWindow(v, SW_HIDE);
                        }
                    }
                }
            }
        }
        if !self.view_split.is_same_doc() {
            self.destroy_split_clone_edit();
        }
        self.layout();
        self.fit_scrollbars();
        // A pane change can change the active tab (close pane, display in
        // split view): the title and the folder pane's bold file follow it.
        self.update_title();
        self.follow_tab();
        self.invalidate_chrome();
        self.update_status();
    }

    /// The live preview split can show tab `i`: its editor holds the text.
    fn live_preview_fits(&self, i: usize) -> bool {
        self.docs[i].gate.is_null() && matches!(self.docs[i].kind, DocKind::Text | DocKind::Markdown | DocKind::Rtf)
    }

    /// The live preview split ends for tab `i`: its preview pane goes. An RTF
    /// tab keeps it, as its viewer.
    fn drop_live_preview(&mut self, i: usize) {
        unsafe { KillTimer(self.hwnd, LIVE_PREVIEW_TIMER) };
        if self.docs[i].kind == DocKind::Rtf {
            return;
        }
        let p = std::mem::replace(&mut self.docs[i].preview, std::ptr::null_mut());
        if !p.is_null() {
            unsafe { DestroyWindow(p) };
        }
    }

    /// The live preview split ends: each tab loses the preview pane that it gave
    /// it. Only a Word tab's is its viewer.
    /// Ceiling: a full preview that the user opened in another tab before the split goes too.
    fn drop_live_previews(&mut self) {
        for k in 0..self.docs.len() {
            if self.docs[k].kind != DocKind::Docx {
                self.drop_live_preview(k);
            }
        }
    }

    fn turn_off_split(&mut self) {
        if self.view_split.is_markdown_live() {
            self.drop_live_previews();
        }
        self.view_split.close();
        self.apply_split_visibility();
        unsafe { SetFocus(self.view()) };
    }

    fn set_split_layout(&mut self, layout: split::SplitLayout) {
        if self.view_split.is_markdown_live() {
            self.drop_live_previews();
        }
        self.destroy_split_clone_edit();
        let mut panes = if self.view_split.is_multi() {
            self.view_split.panes().to_vec()
        } else {
            vec![self.cur]
        };
        let desired_min = match layout {
            split::SplitLayout::Columns | split::SplitLayout::Rows => 2,
            split::SplitLayout::Grid | split::SplitLayout::Bsp | split::SplitLayout::MainStack => {
                self.docs.len().clamp(2, split::MAX_PANES)
            }
        };
        for idx in 0..self.docs.len() {
            if panes.len() >= desired_min {
                break;
            }
            if !panes.contains(&idx) {
                panes.push(idx);
            }
        }
        let saved_cur = self.cur;
        while panes.len() < 2 {
            self.new_tab();
            let new_idx = self.cur;
            if !panes.contains(&new_idx) {
                panes.push(new_idx);
            }
        }
        self.cur = saved_cur.min(self.docs.len() - 1);
        let active_pane = panes.iter().position(|&t| t == self.cur).unwrap_or(0);
        self.view_split.set_multi_layout(layout, panes, active_pane);
        self.apply_split_visibility();
        unsafe { SetFocus(self.view()) };
    }

    fn add_split_pane(&mut self) {
        if self.view_split.pane_count() >= split::MAX_PANES {
            return;
        }
        if !self.view_split.is_multi() {
            self.set_split_layout(split::SplitLayout::Columns);
            return;
        }
        let layout = self.view_split.layout_kind().unwrap_or(split::SplitLayout::Columns);
        let mut panes = self.view_split.panes().to_vec();
        let next_tab = (0..self.docs.len()).find(|i| !panes.contains(i)).unwrap_or_else(|| {
            self.new_tab();
            self.cur
        });
        panes.push(next_tab);
        let new_active = panes.len() - 1;
        self.cur = next_tab;
        self.view_split.set_multi_layout(layout, panes, new_active);
        self.apply_split_visibility();
        unsafe { SetFocus(self.view()) };
    }

    fn close_split_pane(&mut self) {
        if self.view_split.is_markdown_live() {
            self.turn_off_split();
            return;
        }
        if let Some(keep_tab) = self.view_split.close_active_pane() {
            if keep_tab < self.docs.len() {
                self.cur = keep_tab;
            }
        }
        self.apply_split_visibility();
        unsafe { SetFocus(self.view()) };
    }

    /// Close a specific split pane (e.g. from its right-click context menu)
    /// without closing the underlying tab or losing unsaved changes.
    fn close_specific_split_pane(&mut self, pane: usize) {
        if self.view_split.is_markdown_live() || self.view_split.is_same_doc() {
            self.turn_off_split();
            return;
        }
        if let Some(keep_tab) = self.view_split.close_pane(pane) {
            if keep_tab < self.docs.len() {
                self.cur = keep_tab;
            }
        }
        self.apply_split_visibility();
        self.invalidate_chrome();
        unsafe { SetFocus(self.view()) };
    }

    /// Return the split pane index that owns `hwnd` when split view is active.
    fn pane_for_hwnd(&self, hwnd: HWND) -> Option<usize> {
        if !self.view_split.is_open() || hwnd.is_null() {
            return None;
        }
        if self.view_split.is_markdown_live() {
            if hwnd == self.edit() {
                return Some(0);
            }
            if hwnd == self.preview() {
                return Some(1);
            }
            return None;
        }
        if self.view_split.is_same_doc() {
            if hwnd == self.edit() {
                return Some(0);
            }
            if hwnd == self.split_clone_edit {
                return Some(1);
            }
            return None;
        }
        for (pane_idx, &tab_idx) in self.view_split.panes().iter().enumerate() {
            if let Some(doc) = self.docs.get(tab_idx) {
                if doc.edit == hwnd || doc.preview == hwnd {
                    return Some(pane_idx);
                }
            }
        }
        None
    }

    /// Make the tab shown in split pane `pane` the active tab, as the
    /// EN_SETFOCUS case in WM_COMMAND does, so capture()/undo() (which track
    /// self.edit()) act on that pane's document. No-op for the same-document
    /// clone and the Markdown-live preview: both already track the active tab.
    fn activate_split_pane(&mut self, pane: usize) {
        if self.view_split.is_same_doc() || self.view_split.is_markdown_live() {
            return;
        }
        if let Some(&tab_idx) = self.view_split.panes().get(pane) {
            self.focus_split_pane(tab_idx, pane);
        }
    }

    /// Make split pane `pane` (showing tab `tab_idx`) the active one: the
    /// gutter, title, status bar and the folder pane's bold file follow it.
    fn focus_split_pane(&mut self, tab_idx: usize, pane: usize) {
        if tab_idx >= self.docs.len() || (tab_idx == self.cur && self.view_split.active_pane() == pane) {
            return;
        }
        // Same reset switch_to does on a tab switch: a pending g/d/y (and
        // Helix anchor/head) from the other pane must not survive the move.
        if tab_idx != self.cur && self.settings.modal_mode.is_enabled() {
            self.vim.reset_to_normal();
        }
        self.cur = tab_idx;
        self.view_split.set_active_pane(pane);
        self.layout();
        self.fit_scrollbars();
        self.update_title();
        self.follow_tab();
        self.invalidate_chrome();
        self.update_status();
    }

    /// Show the editor/preview context menu in split view with standard edit
    /// actions plus "Close this pane".
    unsafe fn show_split_pane_context_menu(&mut self, target: HWND, pane: usize, lparam: LPARAM) {
        use windows_sys::Win32::System::DataExchange::IsClipboardFormatAvailable;
        const CF_UNICODETEXT_: u32 = 13;
        const CMD_UNDO: u32 = 1;
        const CMD_CUT: u32 = 2;
        const CMD_COPY: u32 = 3;
        const CMD_PASTE: u32 = 4;
        const CMD_DELETE: u32 = 5;
        const CMD_SELECT_ALL: u32 = 6;
        const CMD_CLOSE_PANE: u32 = 1000;

        let tr = crate::i18n::tr();
        fn strip_tab(s: &str) -> &str {
            s.split('\t').next().unwrap_or(s)
        }
        let style = GetWindowLongW(target, GWL_STYLE) as u32;
        let readonly = (style & ES_READONLY as u32) != 0 || target == self.preview();
        // The control's own undo buffer is emptied at each capture, so ask the
        // document history of the pane's tab, not EM_CANUNDO on the control.
        let can_undo = !readonly
            && if self.view_split.is_same_doc() {
                self.doc().hist.can_undo()
            } else if let Some(&tab_idx) = self.view_split.panes().get(pane) {
                self.docs.get(tab_idx).is_some_and(|d| d.hist.can_undo())
            } else {
                SendMessageW(target, EM_CANUNDO, 0, 0) != 0
            };
        let (mut sel_s, mut sel_e) = (0u32, 0u32);
        SendMessageW(target, EM_GETSEL, &mut sel_s as *mut u32 as usize, &mut sel_e as *mut u32 as isize);
        let has_sel = sel_e > sel_s;
        let can_paste = !readonly && IsClipboardFormatAvailable(CF_UNICODETEXT_) != 0;
        let has_text = GetWindowTextLengthW(target) > 0;

        let menu = CreatePopupMenu();
        let add_item = |id: u32, label: &str, enabled: bool| {
            let w = i18n::menu_text(label);
            let flags = MF_STRING | if enabled { 0 } else { MF_GRAYED };
            AppendMenuW(menu, flags, id as usize, w.as_ptr());
        };
        add_item(CMD_UNDO, strip_tab(tr.edit_undo), can_undo);
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        add_item(CMD_CUT, strip_tab(tr.edit_cut), !readonly && has_sel);
        add_item(CMD_COPY, strip_tab(tr.edit_copy), has_sel);
        add_item(CMD_PASTE, strip_tab(tr.edit_paste), can_paste);
        add_item(CMD_DELETE, strip_tab(tr.edit_delete), !readonly && has_sel);
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        add_item(CMD_SELECT_ALL, strip_tab(tr.edit_select_all), has_text);
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        add_item(CMD_CLOSE_PANE, tr.ctx_close_this_pane, true);

        let (x, y) = if lparam == -1 {
            let mut r: RECT = std::mem::zeroed();
            GetWindowRect(target, &mut r);
            ((r.left + r.right) / 2, (r.top + r.bottom) / 2)
        } else {
            ((lparam & 0xFFFF) as i16 as i32, ((lparam >> 16) & 0xFFFF) as i16 as i32)
        };

        let chosen = TrackPopupMenuEx(menu, TPM_RIGHTBUTTON | TPM_RETURNCMD, x, y, self.hwnd, std::ptr::null()) as u32;
        DestroyMenu(menu);
        // Route edits through App: capture()/undo() track only self.edit(), so a
        // raw message to a non-active pane's control would desync its shadow,
        // history, bookmarks and modified state. Activate the pane's tab first
        // (multi-pane), then let EN_CHANGE capture as usual. The same-document
        // clone stays on its own control: its EN_CHANGE goes through
        // sync_split_edit(true), which captures against the one document.
        let clone_pane = self.view_split.is_same_doc() && pane == 1 && target == self.split_clone_edit;
        match chosen {
            CMD_UNDO => {
                self.activate_split_pane(pane);
                self.on_pane(target, |a| a.undo(false));
                if self.view_split.is_same_doc() {
                    self.sync_split_edit(false);
                }
                SetFocus(target);
            }
            CMD_CUT => {
                self.activate_split_pane(pane);
                SendMessageW(if clone_pane { target } else { self.edit() }, WM_CUT, 0, 0);
                SetFocus(target);
            }
            CMD_COPY => {
                SendMessageW(target, WM_COPY, 0, 0);
            }
            CMD_PASTE => {
                self.activate_split_pane(pane);
                SendMessageW(if clone_pane { target } else { self.edit() }, WM_PASTE, 0, 0);
                SetFocus(target);
            }
            CMD_DELETE => {
                self.activate_split_pane(pane);
                SendMessageW(if clone_pane { target } else { self.edit() }, WM_CLEAR, 0, 0);
                SetFocus(target);
            }
            CMD_SELECT_ALL => {
                SendMessageW(target, EM_SETSEL, 0, -1);
            }
            CMD_CLOSE_PANE => self.close_specific_split_pane(pane),
            _ => {}
        }
    }

    /// The folder pane's *Display in split view*: open `path` and show it in
    /// split pane `slot` (0-based), or in a new pane when `slot` is None.
    /// Each tab shows in one pane at most (see `split::place_in_pane`).
    pub(super) fn open_path_in_split_pane(&mut self, path: &str, slot: Option<usize>) {
        let prev_cur = self.cur;
        let prev_mode = self.view_split.mode.clone();
        let prev_layout = self.view_split.layout_kind().unwrap_or(split::SplitLayout::Columns);
        let prev_panes: Vec<usize> = self.view_split.panes().to_vec();
        let was_multi = self.view_split.is_multi();
        // A split needs a second tab. open_path reuses an untouched Untitled
        // tab; when that tab is the only one, keep it as the partner pane.
        if self.docs.len() == 1 && self.is_pristine(self.cur) {
            self.new_tab();
        }
        let tabs_before = self.docs.len();
        self.open_path(path, None);
        let opened = self.cur;
        let ok = self.docs.get(opened).and_then(|d| d.path.as_deref()).is_some_and(|p| p.eq_ignore_ascii_case(path));
        if !ok {
            // The open failed (the error was shown): put the split back as it was.
            if self.docs.len() < tabs_before && prev_cur < self.docs.len() {
                self.cur = prev_cur;
            }
            self.view_split.mode = prev_mode;
            self.apply_split_visibility();
            return;
        }
        if self.view_split.is_markdown_live() {
            self.drop_live_previews();
        }
        self.destroy_split_clone_edit();
        let start = if was_multi {
            prev_panes
        } else if prev_cur < self.docs.len() {
            vec![prev_cur]
        } else {
            Vec::new()
        };
        let (panes, target) = split::place_in_pane(start, opened, slot, self.docs.len(), prev_cur);
        if panes.len() >= 2 {
            self.view_split.set_multi_layout(prev_layout, panes, target);
        } else {
            self.view_split.close();
        }
        self.cur = opened;
        self.apply_split_visibility();
        unsafe { SetFocus(self.view()) };
    }

    fn show_split_menu(&mut self) {
        let l = self.chrome_layout();
        let Some(r) = l.split_view else { return };
        unsafe {
            let m = CreatePopupMenu();
            let tr = i18n::tr();
            let add = |id: u16, s: &str, checked: bool, enabled: bool| {
                let w = i18n::menu_text(s);
                let mut flags = MF_STRING;
                if checked {
                    flags |= MF_CHECKED;
                }
                if !enabled {
                    flags |= MF_GRAYED;
                }
                AppendMenuW(m, flags, id as usize, w.as_ptr());
            };
            let sep = || {
                AppendMenuW(m, MF_SEPARATOR, 0, std::ptr::null());
            };
            let lk = self.view_split.layout_kind();
            add(IDM_SPLIT_OFF, tr.split_single, !self.view_split.is_open(), true);
            sep();
            add(IDM_SPLIT_COLUMNS, tr.split_columns, lk == Some(split::SplitLayout::Columns), true);
            add(IDM_SPLIT_ROWS, tr.split_rows, lk == Some(split::SplitLayout::Rows), true);
            add(IDM_SPLIT_GRID, tr.split_grid, lk == Some(split::SplitLayout::Grid), true);
            add(IDM_SPLIT_BSP, tr.split_bsp, lk == Some(split::SplitLayout::Bsp), true);
            add(IDM_SPLIT_MAIN_STACK, tr.split_main_stack, lk == Some(split::SplitLayout::MainStack), true);
            sep();
            let is_md = self.docs.get(self.cur).and_then(|d| d.path.as_deref()).is_some_and(markdown::is_markdown);
            add(IDM_SPLIT_MARKDOWN, tr.view_split_markdown, self.view_split.is_markdown_live(), is_md);
            sep();
            add(IDM_SPLIT_ADD_PANE, tr.split_add_pane, false, self.view_split.pane_count() < split::MAX_PANES);
            add(IDM_SPLIT_CLOSE_PANE, tr.split_close_pane, false, self.view_split.is_open());

            let mut pt = POINT { x: r.left, y: r.bottom };
            ClientToScreen(self.hwnd, &mut pt);
            let cmd = TrackPopupMenuEx(m, TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD | TPM_NONOTIFY, pt.x, pt.y, self.hwnd, std::ptr::null());
            DestroyMenu(m);
            if cmd != 0 {
                self.command(cmd as u16);
            }
        }
    }

    fn destroy_split_clone_edit(&mut self) {
        let h = std::mem::replace(&mut self.split_clone_edit, std::ptr::null_mut());
        SECOND_PANE.with(|s| s.set(false));
        if !h.is_null() {
            unsafe { DestroyWindow(h) };
        }
    }

    fn ensure_split_clone_edit(&mut self) {
        let text = get_edit_text(self.edit());
        let zoom = self.doc().zoom;
        let clone = self.make_edit(&text, (0, 0), false, zoom);
        // The old one goes after the new one is ready: no empty pane in between.
        self.destroy_split_clone_edit();
        self.split_clone_edit = clone;
        unsafe {
            SendMessageW(clone, EM_SETREADONLY, self.view_only() as usize, 0);
            ShowWindow(clone, SW_SHOW);
        }
    }

    fn sync_split_edit(&mut self, from_right: bool) {
        if self.split_syncing || !self.view_split.is_same_doc() || self.split_clone_edit.is_null() {
            return;
        }
        self.split_syncing = true;
        let (src, dst) = if from_right { (self.split_clone_edit, self.edit()) } else { (self.edit(), self.split_clone_edit) };
        let text = get_edit_text(src);
        unsafe {
            let (mut s, mut e) = (0u32, 0u32);
            SendMessageW(dst, EM_GETSEL, &mut s as *mut u32 as usize, &mut e as *mut u32 as isize);
            let top_line = SendMessageW(dst, EM_GETFIRSTVISIBLELINE, 0, 0) as i32;
            SendMessageW(dst, WM_SETREDRAW, 0, 0);
            set_edit_text(dst, &text);
            let len = text.len() as u32;
            SendMessageW(dst, EM_SETSEL, s.min(len) as usize, e.min(len) as isize);
            let cur_top = SendMessageW(dst, EM_GETFIRSTVISIBLELINE, 0, 0) as i32;
            if top_line != cur_top {
                SendMessageW(dst, EM_LINESCROLL, 0, (top_line - cur_top) as isize);
            }
            SendMessageW(dst, WM_SETREDRAW, 1, 0);
            InvalidateRect(dst, std::ptr::null(), 0);
            if from_right {
                SendMessageW(dst, EM_SETMODIFY, 1, 0);
            }
        }
        if from_right {
            EDITED.with(|f| f.set(true));
            self.doc_mut().rev = self.doc().rev.wrapping_add(1);
            if !SUPPRESS.with(|f| f.get()) {
                self.capture(Route::Record);
            }
            self.schedule_autosave();
            self.update_title();
            self.update_status();
            self.update_brackets();
        }
        self.split_syncing = false;
    }

    fn toggle_markdown_live_split(&mut self) {
        if !self.view_split.is_markdown_live() && (self.view_only() || !self.live_preview_fits(self.cur)) {
            return;
        }
        self.schedule_autosave();
        self.destroy_split_clone_edit();
        let turning_on = self.view_split.toggle_markdown_live();
        if turning_on {
            if self.preview().is_null() {
                unsafe {
                    let p = preview::create(self.hwnd, PREVIEW_ID);
                    SetWindowSubclass(p, Some(preview_subclass), 1, 0);
                    theme::apply_control(p, "DarkMode_Explorer");
                    let zoom = self.doc().zoom;
                    if zoom != 100 {
                        SendMessageW(p, EM_SETZOOM, zoom as usize, 100);
                    }
                    SetWindowPos(self.status.hwnd, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                    self.doc_mut().preview = p;
                }
            }
            unsafe {
                ShowWindow(self.edit(), SW_SHOW);
                ShowWindow(self.preview(), SW_SHOW);
            }
            self.layout();
            self.render_preview(self.cur);
            unsafe { SetFocus(self.edit()) };
        } else {
            self.drop_live_previews();
            self.apply_split_visibility();
            unsafe { SetFocus(self.view()) };
        }
        self.fit_scrollbars();
        self.invalidate_chrome();
        self.update_status();
    }

    fn toggle_tab_split(&mut self) {
        if self.view_split.is_markdown_live() {
            self.drop_live_previews();
        }
        self.view_split.toggle_tab_split(self.cur, self.docs.len());
        if self.view_split.is_same_doc() {
            self.ensure_split_clone_edit();
        }
        self.apply_split_visibility();
    }

    fn splitter_rect(&self) -> RECT {
        let mut rc: RECT = unsafe { std::mem::zeroed() };
        unsafe { GetClientRect(self.hwnd, &mut rc) };
        let sh = if self.settings.status_bar { self.status.height() } else { 0 };
        let w = self.pane_width();
        RECT { left: w, top: self.chrome.top_height(), right: if w > 0 { w + self.s(SPLIT_W) } else { 0 }, bottom: rc.bottom - sh }
    }

    fn on_splitter(&self, x: i32, y: i32) -> bool {
        let r = self.splitter_rect();
        r.right > r.left && x >= r.left && x < r.right && y >= r.top && y < r.bottom
    }

    fn paint_splitter(&mut self, hdc: HDC) {
        let r = self.splitter_rect();
        if r.right > r.left {
            let p = theme::palette();
            theme::fill_opaque(hdc, &r, p.surface);
            if self.split_hover || self.split_drag.is_some() {
                let bar_w = self.s(2).max(2).min(r.right - r.left);
                theme::fill_opaque(hdc, &RECT { left: r.right - bar_w, ..r }, p.accent);
            } else {
                theme::fill_opaque(hdc, &RECT { left: r.right - 1, ..r }, p.line);
            }
        }
    }

    /// Does the active editor need its (vertical, horizontal) scrollbar? The
    /// control keeps the ranges current because the bars always exist.
    fn scrollbar_need(&self) -> (bool, bool) {
        let need = |bar| unsafe {
            let mut si: SCROLLINFO = std::mem::zeroed();
            si.cbSize = std::mem::size_of::<SCROLLINFO>() as u32;
            si.fMask = SIF_ALL;
            GetScrollInfo(self.edit(), bar, &mut si) != 0 && si.nPage > 0 && (si.nMax - si.nMin + 1 > si.nPage as i32 || si.nPos > si.nMin)
        };
        (need(SB_VERT), !self.settings.wrap && need(SB_HORZ))
    }

    /// Show only the scrollbars there is something to scroll for. Showing one
    /// narrows the text, which can only add lines, so this settles in a pass or two.
    fn fit_scrollbars(&mut self) {
        // Resizing the editor makes it send EN_VSCROLL / EN_HSCROLL back before the
        // new layout settles. Refitting from that half-done state flipped the bar
        // back every time and recursed until the stack overflowed; the loop below
        // re-checks once the layout has settled, so the nested call has nothing to do.
        if FITTING.with(|f| f.replace(true)) {
            return;
        }
        for _ in 0..3 {
            let need = self.scrollbar_need();
            if need == self.bars {
                break;
            }
            self.bars = need;
            self.layout();
            // Resizing re-insets the text without re-scrolling; keep the caret in view.
            unsafe { SendMessageW(self.edit(), EM_SCROLLCARET, 0, 0) };
        }
        FITTING.with(|f| f.set(false));
    }

    /// Inset the text like Windows 11 Notepad. The control resets this rect on
    /// every resize, font change and zoom, so it is re-applied after each.
    fn pad_edit(&self, edit: HWND) {
        if edit.is_null() {
            return;
        }
        unsafe {
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(edit, &mut rc);
            let is_preview = self.docs.iter().any(|d| d.preview == edit);
            let pad = self.s(if is_preview { PREVIEW_PAD } else { EDIT_PAD });
            if is_preview {
                rc = preview_text_rect(rc, pad, self.s(920));
            } else {
                rc.left += pad;
                rc.top += pad;
                rc.right = (rc.right - pad).max(rc.left + 1);
            }
            // The same rect again still wraps the whole text again (about 240 ms
            // for a 500 KB line), and layout runs after each tab switch.
            let mut now: RECT = std::mem::zeroed();
            SendMessageW(edit, EM_GETRECT, 0, &mut now as *mut RECT as isize);
            if (now.left, now.top, now.right, now.bottom) == (rc.left, rc.top, rc.right, rc.bottom) {
                return;
            }
            SendMessageW(edit, EM_SETRECTNP, 0, &rc as *const RECT as isize);
        }
    }

    fn invalidate_chrome(&self) {
        if self.hwnd.is_null() {
            return; // a unit test's App: InvalidateRect(NULL) would repaint the desktop
        }
        unsafe {
            let rc = RECT { left: 0, top: 0, right: self.client_width(), bottom: self.chrome.top_height() };
            InvalidateRect(self.hwnd, &rc, 0);
        }
    }

    fn chrome_layout(&mut self) -> Layout {
        let w = self.client_width();
        let md = self.docs.get(self.cur).and_then(|d| d.path.as_deref()).is_some_and(markdown::is_markdown);
        let org_doc = self.docs.get(self.cur).and_then(|d| d.path.as_deref()).is_some_and(org::is_org);
        let doc_kind = self.docs.get(self.cur).map_or(DocKind::Text, |d| d.kind);
        self.chrome.preview = if !self.gate().is_null() {
            None
        } else if let Some(kind) = self.docs.get(self.cur).and_then(|d| d.image_kind) {
            if !self.image_view().is_null() {
                let packed = self.doc().path.as_deref().is_some_and(|p| p.to_ascii_lowercase().ends_with(".svgz"));
                Some(if kind.is_svg() && !packed { ModeButton::ViewCode } else { ModeButton::ViewHex })
            } else {
                Some(ModeButton::ViewImage)
            }
        } else if doc_kind == DocKind::Csv {
            Some(if !self.table_view().is_null() { ModeButton::ViewRaw } else { ModeButton::ViewTable })
        } else if doc_kind == DocKind::Rtf {
            Some(if !self.preview().is_null() { ModeButton::ViewRaw } else { ModeButton::MarkdownPreview })
        } else if (md || org_doc) && self.settings.show_preview_btn {
            Some(if self.preview().is_null() { ModeButton::MarkdownPreview } else { ModeButton::MarkdownEdit })
        } else {
            None
        };
        // Settings › Toolbar buttons hides a button; its menu command still works.
        self.chrome.line_numbers = (self.settings.show_line_numbers_btn && !self.overlay_active()).then_some(self.settings.line_numbers);
        self.chrome.auto_complete = (self.settings.show_auto_complete_btn && self.layers() && !self.overlay_active()).then_some(self.settings.auto_complete);
        self.chrome.command_search = self.settings.show_command_search_btn;
        self.chrome.word_wrap = (self.settings.show_word_wrap_btn && !self.overlay_active()).then_some(self.settings.wrap);
        self.chrome.split_active = self.view_split.is_open();
        self.chrome.split_btn = self.settings.show_split_btn;
        self.chrome.pin = if self.settings.show_pin_btn { self.docs.get(self.cur).and_then(|d| d.path.is_some().then(|| self.active_pinned())) } else { None };
        // The setting, not the width: in a narrow window the pane is on but hidden,
        // and the button and the menu check must still offer to turn it off.
        self.chrome.pane = self.settings.show_pane_btn.then(|| self.pane_on());
        self.chrome.layout(w, self.docs.len(), self.cur)
    }

    fn hit(&mut self, x: i32, y: i32) -> Hit {
        let l = self.chrome_layout();
        self.chrome.hit(&l, x, y)
    }

    fn set_hover(&mut self, h: Hit) {
        if self.chrome.hover != h {
            let prev = self.chrome.hover;
            self.chrome.hover = h;
            if h == Hit::Pin {
                let tr = crate::i18n::tr();
                let pinned = self.chrome.pin == Some(true);
                self.set_message(if pinned { tr.tip_unpin_jumplist } else { tr.tip_pin_jumplist });
            } else if prev == Hit::Pin {
                self.set_message("");
            }
            self.invalidate_chrome();
            self.move_chrome_tip();
        }
    }

    /// Put the chrome tooltip's tool on the hovered button, or make it empty
    /// when the hovered thing has no tooltip. The shown tip hides first, so the
    /// next button waits for the hover delay again, as in a toolbar.
    fn move_chrome_tip(&mut self) {
        if self.chrome_tip.is_null() {
            return;
        }
        let l = self.chrome_layout();
        let hit = self.chrome.hover;
        let r = self.pane_close_tip_rect().or_else(|| self.chrome.tooltip(i18n::tr(), hit).and_then(|_| self.chrome.button_rect(&l, hit))).unwrap_or(RECT { left: 0, top: 0, right: 0, bottom: 0 });
        unsafe {
            SendMessageW(self.chrome_tip, TTM_POP, 0, 0);
            if self.chrome_tip_tracking {
                // End the test hook's tracking tool.
                self.chrome_tip_tracking = false;
                let mut tt = self.chrome_tool();
                tt.uId = CHROME_TIP_TRACK_ID;
                SendMessageW(self.chrome_tip, TTM_TRACKACTIVATE, 0, &tt as *const TTTOOLINFOW as isize);
                SendMessageW(self.chrome_tip, TTM_DELTOOLW, 0, &tt as *const TTTOOLINFOW as isize);
            }
            let mut ti = self.chrome_tool();
            ti.rect = r;
            SendMessageW(self.chrome_tip, TTM_NEWTOOLRECTW, 0, &ti as *const TTTOOLINFOW as isize);
        }
    }

    /// The one tool of the chrome tooltip, with its text from TTN_GETDISPINFOW.
    fn chrome_tool(&self) -> TTTOOLINFOW {
        let mut ti: TTTOOLINFOW = unsafe { std::mem::zeroed() };
        ti.cbSize = std::mem::size_of::<TTTOOLINFOW>() as u32;
        ti.hwnd = self.hwnd;
        ti.uId = CHROME_TIP_ID;
        ti.lpszText = -1isize as *mut u16; // LPSTR_TEXTCALLBACKW
        ti
    }

    /// The fonts of the DPI and the language, and all that is measured with them.
    fn set_ui_fonts(&mut self) {
        self.chrome.set_dpi(self.dpi);
        self.style_chrome_tip();
        self.status.set_dpi(self.dpi);
        self.explorer.set_dpi(self.dpi);
        for d in &self.docs {
            if !d.table_view.is_null() {
                table_view::set_dpi(d.table_view, self.dpi);
            }
            if !d.pdf_view.is_null() {
                pdf_view::set_dpi(d.pdf_view, self.dpi);
            }
            if !d.image_view.is_null() {
                unsafe { InvalidateRect(d.image_view, std::ptr::null(), 0) };
            }
        }
    }

    /// The look of the chrome tooltip: line 2 wraps at CHROME_TIP_WIDTH (scaled
    /// for the DPI), and the colors follow the app's theme. At the start, on a
    /// theme change and on a DPI change.
    fn style_chrome_tip(&self) {
        if self.chrome_tip.is_null() {
            return;
        }
        theme::apply_control(self.chrome_tip, "DarkMode_Explorer");
        let w = self.s(CHROME_TIP_WIDTH);
        unsafe { SendMessageW(self.chrome_tip, TTM_SETMAXTIPWIDTH, 0, w as isize) };
    }

    /// Hide the chrome tooltip at once and keep it off while a menu is open.
    fn suspend_chrome_tip(&mut self, off: bool) {
        if self.chrome_tip.is_null() {
            return;
        }
        unsafe {
            if off {
                self.move_chrome_tip();
                // TTM_POP fades the tip out for about 0.5 s, over the open menu.
                ShowWindow(self.chrome_tip, SW_HIDE);
            }
            SendMessageW(self.chrome_tip, TTM_ACTIVATE, (!off) as usize, 0);
        }
    }

    /// The text of the chrome tooltip now (TTN_GETDISPINFOW): the state and the
    /// language of the moment, so a pin or a language change shows at once.
    /// Line 1 goes in the tooltip's title, which Windows draws bold above line 2.
    /// The tooltip asks for the text before it measures the title and itself.
    fn chrome_tip_text(&mut self) -> *mut u16 {
        let (title, text) = if self.pane_close_tip_rect().is_some() {
            let both = i18n::tr().tip_close_pane;
            let (a, b) = both.split_once('\n').unwrap_or((both, ""));
            (a.to_string(), b)
        } else {
            self.chrome.tooltip(i18n::tr(), self.chrome.hover).map_or((String::new(), ""), |t| (t.title, t.text))
        };
        if title != self.chrome_tip_title && !self.chrome_tip.is_null() {
            let w = wide(&title);
            unsafe { SendMessageW(self.chrome_tip, TTM_SETTITLEW, TTI_NONE as usize, w.as_ptr() as isize) };
            self.chrome_tip_title = title;
        }
        self.chrome_tip_text = wide(text);
        self.chrome_tip_text.as_mut_ptr()
    }

    /// The tooltip sees the mouse messages of the main window, as TTM_RELAYEVENT asks.
    fn relay_chrome_tip(&self, msg: u32, wparam: WPARAM, lparam: LPARAM) {
        if self.chrome_tip.is_null() {
            return;
        }
        unsafe {
            let (x, y) = point(lparam);
            let mut pt = POINT { x, y };
            ClientToScreen(self.hwnd, &mut pt);
            let m = MSG { hwnd: self.hwnd, message: msg, wParam: wparam, lParam: lparam, time: GetMessageTime() as u32, pt };
            SendMessageW(self.chrome_tip, TTM_RELAYEVENT, 0, &m as *const MSG as isize);
        }
    }

    /// WM_CHROME_TIP: hover button `k` of `TIP_BUTTONS` and give its tooltip back.
    /// `show` also shows the real tooltip under the button, as a tracking tool.
    fn test_chrome_tip(&mut self, k: usize, show: bool) -> isize {
        let Some(&hit) = TIP_BUTTONS.get(k) else { return 0 };
        let hit = if let Hit::TabClose(_) = hit { Hit::TabClose(self.cur) } else { hit };
        let l = self.chrome_layout();
        let (Some(r), Some(text)) = (self.chrome.button_rect(&l, hit), self.chrome.tooltip(i18n::tr(), hit)) else { return 0 };
        let (x, y) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        if self.chrome.hit(&l, x, y) != hit {
            return 0;
        }
        self.set_hover(hit);
        if show && !self.chrome_tip.is_null() {
            unsafe {
                let mut ti = self.chrome_tool();
                ti.uId = CHROME_TIP_TRACK_ID;
                ti.uFlags = TTF_TRACK | TTF_ABSOLUTE;
                ti.rect = r;
                SendMessageW(self.chrome_tip, TTM_ADDTOOLW, 0, &ti as *const TTTOOLINFOW as isize);
                let mut pt = POINT { x: r.left, y: r.bottom + self.s(4) };
                ClientToScreen(self.hwnd, &mut pt);
                SendMessageW(self.chrome_tip, TTM_TRACKPOSITION, 0, ((pt.x & 0xFFFF) | ((pt.y & 0xFFFF) << 16)) as isize);
                SendMessageW(self.chrome_tip, TTM_TRACKACTIVATE, 1, &ti as *const TTTOOLINFOW as isize);
            }
            self.chrome_tip_tracking = true;
        }
        let w = wide(&text.joined());
        let atom = unsafe { windows_sys::Win32::System::DataExchange::GlobalAddAtomW(w.as_ptr()) };
        if atom == 0 {
            return 0;
        }
        (atom as isize) | ((x as isize & 0xFFFF) << 16) | ((y as isize & 0xFFFF) << 32)
    }

    fn paint_chrome(&mut self, hdc: HDC) {
        let tabs: Vec<TabView> = (0..self.docs.len()).map(|i| TabView { title: self.tab_title(i), modified: self.doc_modified(i) }).collect();
        let l = self.chrome_layout();
        let maximized = unsafe { IsZoomed(self.hwnd) } != 0;
        self.chrome.paint(hdc, &l, self.client_width(), &tabs, self.cur, self.window_active, maximized);
    }

    fn apply_backdrop(&self) {
        let top = self.chrome.top_height();
        let bottom = if self.settings.status_bar { self.status.height() } else { 0 };
        theme::apply_backdrop(self.hwnd, self.settings.backdrop, top, bottom);
        unsafe {
            if !self.status.hwnd.is_null() {
                InvalidateRect(self.status.hwnd, std::ptr::null(), 0);
            }
        }
    }

    fn doc_modified(&self, i: usize) -> bool {
        if !self.docs[i].pdf_view.is_null() {
            return pdf_view::is_modified(self.docs[i].pdf_view);
        }
        if !self.docs[i].image_view.is_null() {
            return image_view::is_modified(self.docs[i].image_view);
        }
        unsafe { SendMessageW(self.docs[i].edit, EM_GETMODIFY, 0, 0) != 0 }
    }

    fn modified(&self) -> bool {
        self.doc_modified(self.cur)
    }

    fn tab_title(&self, i: usize) -> String {
        match &self.docs[i].path {
            Some(p) => std::path::Path::new(p).file_name().map_or(p.clone(), |n| n.to_string_lossy().into_owned()),
            None => i18n::tr().untitled.into(),
        }
    }

    /// Window title (taskbar, Alt+Tab) and the tab strip, when anything shown changed.
    fn update_title(&mut self) {
        let m = self.modified();
        let t = format!("{}{} - {APP_NAME}", if m { "*" } else { "" }, self.tab_title(self.cur));
        if t != self.shown_title {
            // Only the unsaved mark changed: the text needs no paint.
            let renamed = t.trim_start_matches('*') != self.shown_title.trim_start_matches('*');
            dialogs::set_text(self.hwnd, &t);
            self.shown_title = t;
            self.invalidate_chrome();
            self.invalidate_split_panes();
            // Save as or a rename to HTML, XML or Markdown: `-->` is no arrow there.
            if renamed && self.arrows_for(self.edit()) {
                unsafe { InvalidateRect(self.edit(), std::ptr::null(), 0) };
            }
        }
        self.follow_tab();
        // A save as, a rename or a load can move the tab into or out of a colored file type.
        if self.layers_on() != self.colored_painted {
            unsafe { InvalidateRect(self.edit(), std::ptr::null(), 0) };
        }
    }

    /// The folder pane shows the active tab's file in bold (only when it changed).
    /// An automatic root also moves to the file's folder, so a file opened from
    /// another folder is in the tree. A chosen root stays. A rename in progress
    /// in the tree keeps the root where it is.
    fn follow_tab(&mut self) {
        if self.starting_up {
            self.pending_startup_follow = true;
            return;
        }
        let path = self.docs.get(self.cur).and_then(|d| d.path.clone());
        if self.settings.folder_pane && !self.explorer.editing() {
            if let Some(file) = path.as_deref().map(std::path::Path::new) {
                let kind = self.settings.folder_root_kind;
                if let Some((kind, root)) = explorer::follow_root(self.explorer.root(), kind, file) {
                    let pane_was = self.pane_on();
                    self.assign_root(Some(root), kind);
                    if self.pane_on() != pane_was {
                        self.relayout();
                    }
                }
            }
        }
        if self.revealed.as_ref() != Some(&path) {
            self.revealed = Some(path.clone());
            self.explorer.reveal(path.as_deref().map(std::path::Path::new));
        }
    }

    /// (Ln, Col) of the caret in the pane that has the focus, 1-based. Col counts a tab to the next tab
    /// stop, as the editor draws it (Settings › Tab width).
    fn caret(&self) -> (usize, usize) {
        unsafe {
            let e = self.pane_edit();
            let idx = SendMessageW(e, EM_GETCARETINDEX, 0, 0) as usize;
            let line = SendMessageW(e, EM_FILELINEFROMCHAR, idx, 0) as usize;
            let start = SendMessageW(e, EM_FILELINEINDEX, line, 0) as usize;
            let tab = self.settings.tab_width;
            let col = with_edit_text(e, |t| {
                let (a, b) = (start.min(t.len()), idx.min(t.len()));
                lines::display_col(&t[a.min(b)..b], tab)
            });
            (line + 1, col + 1)
        }
    }

    /// New empty tabs indent with tabs, unless the user saved spaces.
    fn default_indent(&self) -> lines::IndentStyle {
        if self.settings.indent_spaces { lines::IndentStyle::SPACES } else { lines::IndentStyle::TABS }
    }

    /// An untitled tab that still has the default indent reads its text again
    /// after each change, so text pasted with spaces indents with spaces (as
    /// before issue #123). Files are read once, when they open.
    fn refresh_default_indent(&mut self) {
        if self.docs.is_empty() {
            return;
        }
        let def = self.default_indent();
        let d = self.doc_mut();
        if d.indent_source == IndentSource::Default && d.path.is_none() && d.indent_rev != d.rev {
            d.detect_indent(def);
        }
    }

    /// The status bar indent label: "Spaces: 4" or "Tab: 8". Empty in a
    /// read-only hex or binary view.
    fn indent_label(&self) -> String {
        let d = self.doc();
        if d.image_hex_readonly || d.binary_readonly {
            return String::new();
        }
        let tr = i18n::tr();
        let n = d.indent.width(self.settings.tab_width);
        let label = (if d.indent.spaces { tr.status_indent_spaces } else { tr.status_indent_tab }).replace("{n}", &n.to_string());
        if d.indent_source == IndentSource::EditorConfig {
            // A small mark; the indent menu says what it means.
            tr.status_indent_ec_mark.replace("{label}", &label)
        } else {
            label
        }
    }

    /// Settings › Tab width: every editor and the split clone at once. Col,
    /// the colored paint and the highlights measure tabs from the control or
    /// from the setting, so they follow on the next paint.
    fn set_tab_width(&mut self, width: usize) {
        let Some(width) = settings::tab_width_from(width as i32) else { return };
        self.settings.tab_width = width;
        let edits: Vec<HWND> = self.docs.iter().map(|d| d.edit).chain(std::iter::once(self.split_clone_edit)).filter(|e| !e.is_null()).collect();
        for e in edits {
            set_tab_stops(e, width);
            unsafe { InvalidateRect(e, std::ptr::null(), 0) };
        }
        // An explicit width is the user's choice for this tab: spaces follow it.
        if !self.docs.is_empty() && self.doc().indent.spaces && self.doc().indent.step.is_some() {
            let d = self.doc_mut();
            d.indent.step = None;
            d.indent_source = IndentSource::User;
        }
        self.fit_scrollbars();
        self.update_brackets();
        self.update_status();
    }

    /// Status bar › Indent using spaces / tabs: this tab, and new tabs from now on.
    fn set_indent_mode(&mut self, spaces: bool) {
        if self.docs.is_empty() || self.active_edit().is_null() {
            return;
        }
        let d = self.doc_mut();
        d.indent.spaces = spaces;
        d.indent_source = IndentSource::User;
        self.settings.indent_spaces = spaces;
        self.update_status();
    }

    /// Status bar › Convert indentation to spaces / tabs: the leading
    /// whitespace of every line, as one undo step. The tab then indents that way.
    fn convert_indentation(&mut self, to_tabs: bool) {
        if self.docs.is_empty() || self.active_edit().is_null() || self.overlay_active() || !self.indent_editable() {
            return;
        }
        let tab = self.settings.tab_width;
        let width = self.doc().indent.width(tab);
        if let Some(ed) = lines::convert_indent(&self.doc().shadow, to_tabs, width, self.sel()) {
            self.apply_edit_preserving_scroll(ed);
        }
        let d = self.doc_mut();
        d.indent = if to_tabs { lines::IndentStyle::TABS } else { lines::IndentStyle { spaces: true, step: (width != tab).then_some(width) } };
        d.indent_source = IndentSource::User;
        self.update_status();
    }

    /// The active text can take an indent conversion.
    fn indent_editable(&self) -> bool {
        let d = self.doc();
        !d.large_mode && !d.image_hex_readonly && !d.binary_readonly
    }

    fn show_indent_menu(&mut self) {
        if self.docs.is_empty() || self.overlay_active() || self.active_edit().is_null() {
            return;
        }
        let Some((x, y)) = self.status.part_screen_origin(status::INDENT) else { return };
        let tr = i18n::tr();
        let (st, tab, editable) = (self.doc().indent, self.settings.tab_width, self.indent_editable());
        unsafe {
            let m = CreatePopupMenu();
            let item = |id: u16, label: &str, checked: bool, enabled: bool| {
                let w = i18n::menu_text(label);
                let flags = MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED } | if enabled { MF_ENABLED } else { MF_GRAYED };
                AppendMenuW(m, flags, id as usize, w.as_ptr());
            };
            if self.doc().indent_source == IndentSource::EditorConfig {
                item(0, tr.indent_from_editorconfig, false, false);
                AppendMenuW(m, MF_SEPARATOR, 0, std::ptr::null());
            }
            item(IDM_INDENT_SPACES, tr.indent_use_spaces, st.spaces, true);
            item(IDM_INDENT_TABS, tr.indent_use_tabs, !st.spaces, true);
            AppendMenuW(m, MF_SEPARATOR, 0, std::ptr::null());
            for (id, n) in [(IDM_TAB_WIDTH_2, 2), (IDM_TAB_WIDTH_4, 4), (IDM_TAB_WIDTH_8, 8)] {
                item(id, &tr.indent_tab_width_item.replace("{n}", &n.to_string()), tab == n, true);
            }
            AppendMenuW(m, MF_SEPARATOR, 0, std::ptr::null());
            item(IDM_CONVERT_TO_SPACES, tr.indent_convert_spaces, false, editable);
            item(IDM_CONVERT_TO_TABS, tr.indent_convert_tabs, false, editable);
            let cmd = TrackPopupMenuEx(m, TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD | TPM_NONOTIFY, x, y, self.hwnd, std::ptr::null());
            DestroyMenu(m);
            if cmd != 0 {
                self.command(cmd as u16);
            }
        }
    }

    /// (selected, total) characters, a CRLF line break counting as one.
    fn char_counts(&self) -> (usize, usize) {
        unsafe {
            let e = self.pane_edit();
            let len = GetWindowTextLengthW(e).max(0) as usize;
            let crlf = SendMessageW(e, EM_GETENDOFLINE, 0, 0) as usize == EC_ENDOFLINE_CRLF;
            let line_of = |i: usize| SendMessageW(e, EM_FILELINEFROMCHAR, i, 0).max(0) as usize;
            let (s, end) = dialogs::edit_sel(e);
            if !crlf {
                return (end - s, len);
            }
            let lines = SendMessageW(e, EM_GETFILELINECOUNT, 0, 0).max(1) as usize;
            ((end - s).saturating_sub(line_of(end) - line_of(s)), len.saturating_sub(lines - 1))
        }
    }

    pub fn update_status(&mut self) {
        self.sync_marks();
        if !self.settings.status_bar || self.docs.is_empty() {
            return;
        }
        if let Some(mut seg) = self.viewer_segments() {
            // A viewer's message (the image layer and tool) never covers an
            // update link or a fresh app message; its own text is cleared when it has none.
            let ours = seg.message.take();
            let held = self.status.link || now_ms() < self.msg_hold_until;
            if !held {
                match ours {
                    Some(m) => {
                        self.view_msg = !m.is_empty();
                        seg.message = Some(m);
                    }
                    None if self.view_msg => {
                        self.view_msg = false;
                        seg.message = Some(String::new());
                    }
                    None => {}
                }
            }
            self.status.set_segments(&seg);
        } else {
            self.update_text_status();
        }
        if self.settings.line_numbers {
            self.gutter.invalidate();
        }
    }

    /// The status of a text tab: Ln/Col, characters, zoom, line endings, encoding.
    fn update_text_status(&mut self) {
        self.refresh_default_indent();
        let indent = self.indent_label();
        self.status.set(status::INDENT, &indent);
        let (ln, col) = self.caret();
        let (sel, total) = self.char_counts();
        let tr = i18n::tr();
        let noun = if total == 1 { tr.status_char_singular } else { tr.status_char_plural };
        let chars = if sel > 0 { format!("{} {} {} {noun}", group(sel), tr.status_of, group(total)) } else { format!("{} {noun}", group(total)) };
        let eol = match unsafe { SendMessageW(self.edit(), EM_GETENDOFLINE, 0, 0) } {
            2 => tr.status_eol_cr,
            3 => tr.status_eol_lf,
            _ => tr.status_eol_crlf,
        };
        if self.view_msg {
            self.view_msg = false;
            if !self.status.link {
                self.status.set(status::MESSAGE, "");
            }
        }
        if self.settings.modal_mode.is_enabled() && !self.doc().image_hex_readonly && !self.doc().binary_readonly {
            self.status.set(status::MODE, self.vim.mode_label());
        } else {
            self.status.set(status::MODE, "");
        }
        let pos = if self.doc().image_hex_readonly {
            format!("{} {ln}, {} {col} ({})", tr.status_ln, tr.status_col, tr.status_hex_ro)
        } else if self.doc().binary_readonly {
            format!("{} {ln}, {} {col} ({})", tr.status_ln, tr.status_col, tr.status_binary_ro)
        } else {
            format!("{} {ln}, {} {col}", tr.status_ln, tr.status_col)
        };
        self.status.set(status::POS, &pos);
        self.status.set(status::CHARS, &chars);
        self.status.set(status::ZOOM, &format!("{}%", self.doc().zoom));
        self.status.set(status::EOL, eol);
        self.status.set(status::ENCODING, self.doc().encoding.label());
        self.status.set_text_clicks();
    }

    /// The bytes of the active tab's file on disk.
    fn file_size(&self) -> Option<u64> {
        self.doc().path.as_deref().and_then(|p| std::fs::metadata(p).ok()).map(|m| m.len())
    }

    /// The status segments of a tab that is not a text editor: the large-file
    /// gate, a PDF, a table, an image or a preview. None for a text tab.
    fn viewer_segments(&self) -> Option<status::Segments> {
        let tr = i18n::tr();
        if !self.gate().is_null() {
            return Some(status::Segments {
                pos: tr.status_large_file.into(),
                chars: self.file_size().map(status::format_bytes).unwrap_or_default(),
                encoding: tr.status_gate_readonly.into(),
                ..Default::default()
            });
        }
        if !self.pdf_view().is_null() {
            return Some(pdf_view::segments(self.pdf_view()));
        }
        if !self.table_view().is_null() {
            return Some(table_view::segments(self.table_view(), self.file_size()));
        }
        if !self.image_view().is_null() {
            return Some(image_view::segments(self.image_view()));
        }
        if self.preview().is_null() {
            return None;
        }
        let d = self.doc();
        let (pos, chars, eol, encoding) = match d.kind {
            DocKind::Docx => {
                let summary = d.docx_doc.as_ref().map(docx_view::status_text).unwrap_or_default();
                let summary = summary.strip_prefix("DOCX · ").unwrap_or(&summary).to_string();
                (tr.status_docx_preview.to_string(), summary, self.file_size().map(status::format_bytes).unwrap_or_default(), "DOCX".to_string())
            }
            kind => {
                let label = if kind == DocKind::Rtf {
                    tr.status_rtf_preview
                } else if d.path.as_deref().is_some_and(org::is_org) {
                    tr.status_org_preview
                } else {
                    tr.status_md_preview
                };
                let (_, total) = self.char_counts();
                let noun = if total == 1 { tr.status_char_singular } else { tr.status_char_plural };
                let words = tr.status_words.replace("{n}", &group(status::count_words(&d.shadow)));
                let eol = match unsafe { SendMessageW(d.edit, EM_GETENDOFLINE, 0, 0) } {
                    2 => tr.status_eol_cr,
                    3 => tr.status_eol_lf,
                    _ => tr.status_eol_crlf,
                };
                let enc = if kind == DocKind::Rtf { format!("RTF · {}", d.encoding.label()) } else { d.encoding.label().to_string() };
                (label.to_string(), format!("{words} · {} {noun}", group(total)), eol.to_string(), enc)
            }
        };
        Some(status::Segments { pos, chars, message: None, zoom: format!("{}%", d.zoom), eol, encoding, pos_click: false, zoom_click: false })
    }

    fn set_message(&mut self, msg: &str) {
        self.status.set(status::MESSAGE, msg);
        self.status.link = false;
        self.word_hl_msg_active = false;
        self.view_msg = false;
        // A viewer tab keeps the message up for a while before its own text comes back.
        self.msg_hold_until = if msg.is_empty() { 0 } else { now_ms() + 4000 };
    }

    fn show_eol_menu(&mut self) {
        if self.docs.is_empty() || self.overlay_active() || self.doc().large_mode {
            return;
        }
        let Some((x, y)) = self.status.part_screen_origin(status::EOL) else { return };
        let cur = unsafe { SendMessageW(self.edit(), EM_GETENDOFLINE, 0, 0) } as usize;
        let tr = i18n::tr();
        unsafe {
            let m = CreatePopupMenu();
            let add_item = |id: u16, label: &str, checked: bool| {
                let w = i18n::menu_text(label);
                let flags = MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED };
                AppendMenuW(m, flags, id as usize, w.as_ptr());
            };
            add_item(IDM_EOL_CRLF, tr.status_eol_crlf, cur != EC_ENDOFLINE_CR && cur != EC_ENDOFLINE_LF);
            add_item(IDM_EOL_LF, tr.status_eol_lf, cur == EC_ENDOFLINE_LF);
            add_item(IDM_EOL_CR, tr.status_eol_cr, cur == EC_ENDOFLINE_CR);
            let cmd = TrackPopupMenuEx(m, TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD | TPM_NONOTIFY, x, y, self.hwnd, std::ptr::null());
            DestroyMenu(m);
            if cmd != 0 {
                self.command(cmd as u16);
            }
        }
    }

    fn show_encoding_menu(&mut self) {
        if self.docs.is_empty() || self.overlay_active() || self.doc().large_mode {
            return;
        }
        let Some((x, y)) = self.status.part_screen_origin(status::ENCODING) else { return };
        let cur = self.doc().encoding;
        unsafe {
            let m = CreatePopupMenu();
            let items = [
                (IDM_ENC_UTF8, Encoding::Utf8),
                (IDM_ENC_UTF8_BOM, Encoding::Utf8Bom),
                (IDM_ENC_UTF16_LE, Encoding::Utf16Le),
                (IDM_ENC_UTF16_BE, Encoding::Utf16Be),
                (IDM_ENC_ANSI, Encoding::Ansi),
            ];
            for (id, enc) in items {
                let w = i18n::menu_text(enc.label());
                let flags = MF_STRING | if cur == enc { MF_CHECKED } else { MF_UNCHECKED };
                AppendMenuW(m, flags, id as usize, w.as_ptr());
            }
            let cmd = TrackPopupMenuEx(m, TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD | TPM_NONOTIFY, x, y, self.hwnd, std::ptr::null());
            DestroyMenu(m);
            if cmd != 0 {
                self.command(cmd as u16);
            }
        }
    }

    fn convert_active_eol(&mut self, mode: usize, eol_seq: &[u16]) {
        if self.docs.is_empty() || self.overlay_active() || self.doc().large_mode {
            return;
        }
        let e = self.edit();
        let cur = unsafe { SendMessageW(e, EM_GETENDOFLINE, 0, 0) } as usize;
        if let Some(ed) = lines::convert_eol(&self.doc().shadow, eol_seq, self.sel()) {
            self.apply_edit_preserving_scroll(ed);
        }
        if cur != mode {
            unsafe {
                SendMessageW(e, EM_SETENDOFLINE, mode, 0);
                SendMessageW(e, EM_SETMODIFY, 1, 0);
            }
            self.doc_mut().rev = self.doc().rev.wrapping_add(1);
            self.session_dirty = true;
        }
        self.update_title();
        self.invalidate_chrome();
        self.update_status();
    }

    fn set_active_encoding(&mut self, enc: Encoding) {
        if self.docs.is_empty() || self.overlay_active() || self.doc().large_mode {
            return;
        }
        if self.doc().encoding != enc {
            self.doc_mut().encoding = enc;
            self.doc_mut().hist.forget_saved();
            unsafe { SendMessageW(self.edit(), EM_SETMODIFY, 1, 0) };
            self.session_dirty = true;
            self.update_title();
            self.update_status();
        }
    }

    /// A finished update check. The startup check only speaks up, in the status
    /// bar, when there is something new; a check from the menu always answers.
    fn jumplist_result(&mut self, what: usize, result: Option<jumplist::Tally>) {
        if what == jumplist::IMPORT_RECENT {
            return; // silent: File › Recent files reads the registry when it opens
        }
        if what == jumplist::PIN {
            let tr = crate::i18n::tr();
            let pin_target = self.pending_pin_path.take();
            self.pin_gen = self.pin_gen.wrapping_add(1);
            if result.as_ref().is_some_and(|t| t.pinned > 0 || t.already > 0) {
                if let Some(p) = pin_target.or_else(|| self.doc().path.clone()) {
                    self.pinned_paths.insert(jumplist::pin_key(&p));
                    self.invalidate_chrome();
                }
            }
            self.set_message(match result {
                None => tr.msg_pin_failed,
                Some(t) if t.missing > 0 => tr.msg_pin_save_first,
                Some(t) if t.already > 0 => tr.msg_pin_already,
                Some(_) => tr.msg_pin_done,
            });
            return;
        }
        self.set_message("");
        let tr = crate::i18n::tr();
        let count = |n: u32, one: &str, many: &str| if n == 1 { one } else { many }.replace("{n}", &n.to_string()).replace("{app}", APP_NAME);
        let text = match result {
            None => tr.pins_failed.to_string(),
            Some(t) => {
                let mut lines = Vec::new();
                if t.pinned > 0 {
                    lines.push(count(t.pinned, tr.pins_done_one, tr.pins_done_many));
                }
                if t.already > 0 {
                    lines.push(count(t.already, tr.pins_already_one, tr.pins_already_many));
                }
                if t.missing > 0 {
                    lines.push(count(t.missing, tr.pins_missing_one, tr.pins_missing_many));
                }
                if lines.is_empty() {
                    lines.push(tr.pins_none.into());
                }
                lines.join("\n\n")
            }
        };
        dialogs::message_box(self.hwnd, tr.dlg_import_pins_title, &text, &[(tr.dlg_ok, IDOK)]);
    }

    fn sync_update_menu_dot(&mut self) {
        if self.menus[SETTINGS_MENU].is_null() {
            return;
        }
        unsafe {
            let old = self.update_dot_bmp;
            let new_bmp = if self.update_available {
                let size = GetSystemMetricsForDpi(SM_CXMENUCHECK, self.dpi).max(self.s(15));
                let radius = 3.0 * self.dpi as f32 / 96.0;
                theme::dot_bitmap(size, radius, theme::palette().accent)
            } else {
                std::ptr::null_mut()
            };
            self.update_dot_bmp = new_bmp;
            let mut mii: MENUITEMINFOW = std::mem::zeroed();
            mii.cbSize = std::mem::size_of::<MENUITEMINFOW>() as u32;
            mii.fMask = MIIM_BITMAP;
            mii.hbmpItem = new_bmp;
            SetMenuItemInfoW(self.menus[SETTINGS_MENU], IDM_CHECK_UPDATES as u32, 0, &mii);
            if !old.is_null() {
                DeleteObject(old);
            }
        }
    }

    /// A finished update check. The startup check stays subtle: a dot on the
    /// settings gear (dismissed when clicked, until restart) and a dot on
    /// Settings › Check for updates. A manual check always answers.
    fn update_result(&mut self, outcome: update::Outcome, manual: bool) { let tr = crate::i18n::tr();
        use update::Outcome::*;
        let current = update::current();
        if manual {
            self.set_message("");
        }
        match (outcome, manual) {
            (Available { .. }, false) => {
                self.update_available = true;
                self.chrome.update_dot = true;
                self.sync_update_menu_dot();
                self.invalidate_chrome();
            }
            (Available { version, tag, url }, true) => {
                self.update_available = true;
                self.sync_update_menu_dot();
                let text = format!("{}\n\n{}", tr.msg_update_avail_1.replace("{app}", APP_NAME).replace("{new}", &version).replace("{current}", current), tr.msg_update_avail_2);
                if dialogs::message_box_with_link(
                    self.hwnd,
                    tr.dlg_update_avail_title,
                    &text,
                    (tr.dlg_open_release_page, &url),
                    &[(tr.dlg_update_now, IDOK), (tr.dlg_later, IDCANCEL)],
                ) == IDOK
                {
                    if !self.confirm_close(true) {
                        return;
                    }
                    if update::launch_updater(self.hwnd, &tag, &version, &url) {
                        if self.settings.autosave {
                            unsafe { KillTimer(self.hwnd, AUTOSAVE_TIMER) };
                            self.flush_session();
                        }
                        self.quit();
                    }
                }
            }
            (UpToDate, true) => {
                self.update_available = false;
                self.chrome.update_dot = false;
                self.sync_update_menu_dot();
                self.invalidate_chrome();
                let text = format!("{} {APP_NAME} {current}", tr.msg_update_up_to_date);
                dialogs::message_box(self.hwnd, tr.dlg_check_updates_title, &text, &[(tr.dlg_ok, IDOK)]);
            }
            (Failed(e), true) => {
                let text = format!("{}\n\n{e}", tr.msg_update_failed);
                dialogs::message_box(self.hwnd, tr.dlg_check_updates_title, &text, &[(tr.dlg_ok, IDOK)]);
            }
            _ => {}
        }
    }

    fn sel(&self) -> (usize, usize) {
        dialogs::edit_sel(self.edit())
    }

    fn replace_sel(&mut self, text: &[u16]) {
        self.put_text(None, text, Route::Record);
    }

    /// Replace `range` (None: the selection) with `with`, and give the change
    /// to the history by `route`. Undo and redo put back the exact text, so
    /// for them the control does not convert line breaks.
    fn put_text(&mut self, range: Option<(usize, usize)>, with: &[u16], route: Route) {
        // Each edit command ends here. EM_REPLACESEL ignores ES_READONLY, and
        // a menu, Command search or Tab can reach a tab that is not text.
        if self.view_only() {
            return;
        }
        let e = self.edit();
        let mut t = with.to_vec();
        t.push(0);
        let exact = route != Route::Record;
        SUPPRESS.with(|f| f.set(true));
        unsafe {
            if exact {
                SendMessageW(e, EM_SETEXTENDEDSTYLE, ES_EX_CONVERT_EOL_ON_PASTE, 0);
            }
            if let Some((s, end)) = range {
                SendMessageW(e, EM_SETSEL, s, end as isize);
            }
            SendMessageW(e, EM_REPLACESEL, 0, t.as_ptr() as isize);
            if exact {
                SendMessageW(e, EM_SETEXTENDEDSTYLE, ES_EX_CONVERT_EOL_ON_PASTE, ES_EX_CONVERT_EOL_ON_PASTE as isize);
            }
        }
        SUPPRESS.with(|f| f.set(false));
        self.capture(route);
    }

    /// Diff the editor text against the tab's copy and give the change to the history.
    fn capture(&mut self, route: Route) {
        let e = self.edit();
        let Some(d) = self.docs.get_mut(self.cur) else { return };
        let typed = TYPED.with(|t| t.take());
        let Some(c) = with_edit_text(e, |t| {
            if let Some((s, end, len, ch)) = typed {
                if len == d.shadow.len() && s <= end && end <= len && t.len() == len - (end - s) + 1 && t.get(s) == Some(&ch) {
                    return Some(undo::Change { pos: s, removed: d.shadow[s..end].to_vec(), inserted: vec![ch], bm_before: None, bm_after: None, sel: None });
                }
            }
            undo::diff(&d.shadow, t)
        }) else {
            self.marks.edited(d.session_id, d.rev, None);
            return;
        };
        self.marks.edited(d.session_id, d.rev, Some(&c));
        // Adjust against the old text, then apply. With no bookmarks the
        // adjustment returns at once and no newline scan runs.
        d.bookmarks.adjust_for_edit_at(&d.shadow, c.pos, &c.removed, &c.inserted);
        undo::apply(&mut d.shadow, &c);
        match route {
            Route::Record => d.hist.record(c),
            Route::Undone => d.hist.undone(c),
            Route::Redone => d.hist.redone(c),
        }
        // The control's own one-level undo would keep a copy of each deleted text.
        unsafe { SendMessageW(e, EM_EMPTYUNDOBUFFER, 0, 0) };
    }

    /// Ctrl+Z / Ctrl+Y: take the last step back.
    ///
    /// With word wrap on, the control wraps the text again from the change to
    /// the end for EM_REPLACESEL, WM_UNDO, Enter and Delete: 85 ms on 500 KB.
    /// Only a typed character and Backspace wrap a few lines (3 to 5 ms). So a
    /// short step of plain characters goes back as Backspaces and typed
    /// characters; a longer step uses EM_REPLACESEL.
    fn undo(&mut self, redo: bool) {
        let d = self.doc_mut();
        let Some(c) = (if redo { d.hist.pop_redo() } else { d.hist.pop_undo() }) else { return };
        let e = self.edit();
        let route = if redo { Route::Redone } else { Route::Undone };
        // No line break (one Backspace takes CR LF) and no surrogate (one may take a pair).
        let plain = |t: &[u16]| t.len() <= 32 && t.iter().all(|&ch| (ch >= 32 || ch == 9) && !(0xD800..0xE000).contains(&ch));
        if plain(&c.inserted) && plain(&c.removed) {
            let end = c.pos + c.inserted.len();
            SUPPRESS.with(|f| f.set(true));
            unsafe {
                SendMessageW(e, EM_SETSEL, end, end as isize);
                for _ in 0..c.inserted.len() {
                    SendMessageW(e, WM_CHAR, 8, 1);
                }
                for &ch in &c.removed {
                    SendMessageW(e, WM_CHAR, ch as usize, 1);
                }
            }
            SUPPRESS.with(|f| f.set(false));
            self.capture(route);
        } else {
            self.put_text(Some((c.pos, c.pos + c.inserted.len())), &c.removed, route);
        }
        // A log-filter step carries its before/after bookmarks: undoing it
        // restores the set from before the filter, redoing the set after.
        // Retag the step just pushed so the opposite direction keeps them.
        if let Some(lines) = undo::filter_bookmarks_for(&c, redo) {
            self.doc_mut().bookmarks = bookmarks::Bookmarks::from_line_numbers(&lines);
            self.gutter.invalidate();
        }
        if let (Some(before), Some(after)) = (&c.bm_before, &c.bm_after) {
            let hist = &mut self.doc_mut().hist;
            if redo {
                undo::tag_undo_top(hist, before.clone(), after.clone());
            } else {
                undo::tag_redo_top(hist, before.clone(), after.clone());
            }
        }
        // The text that came back is selected, like the control's own undo, or what
        // the step was tagged with.
        let (from, to) = c.sel.map_or((c.pos, c.pos + c.removed.len()), |s| s[0]);
        if let Some([back, again]) = c.sel {
            self.doc_mut().hist.set_sel(!redo, again, back);
        }
        unsafe {
            if c.sel.is_some() && !self.split_clone_edit.is_null() && GetFocus() == self.split_clone_edit {
                SendMessageW(self.split_clone_edit, EM_SETSEL, from, to as isize);
                SendMessageW(self.split_clone_edit, EM_SCROLLCARET, 0, 0);
            }
            SendMessageW(e, EM_SETSEL, from, to as isize);
            SendMessageW(e, EM_SCROLLCARET, 0, 0);
            SendMessageW(e, EM_SETMODIFY, self.doc().hist.modified() as usize, 0);
        }
        self.update_title();
        self.update_status();
        self.fit_scrollbars();
    }

    /// Delete with no selection, before a plain character: a step right and a
    /// Backspace. False: let the control do it (a line break or a surrogate is next).
    fn fast_delete(&mut self) -> bool {
        let (s, e) = self.sel();
        let next = self.doc().shadow.get(s).copied();
        if s != e || !next.is_some_and(|ch| (ch >= 32 || ch == 9) && !(0xD800..0xE000).contains(&ch)) {
            return false;
        }
        unsafe {
            SendMessageW(self.edit(), EM_SETSEL, s + 1, (s + 1) as isize);
            SendMessageW(self.edit(), WM_CHAR, 8, 1);
        }
        true
    }

    /// The new keys of an editor (Ctrl+Backspace, Ctrl+Delete, Alt+Up, Alt+Down)
    /// are for a text to edit, and not for a Vim or Helix command mode.
    fn typing_mode(&self) -> bool {
        !self.settings.modal_mode.is_enabled() || self.vim.mode() == vim::Mode::Insert
    }

    /// Ctrl+Backspace, or Ctrl+Delete (`forward`), in `h`: the tab's editor or the
    /// second pane of the same tab. Like `undo`, a short range goes as Backspaces:
    /// with word wrap on, the control wraps the whole text again when it deletes
    /// a selection (130 to 800 ms on 500 KB, against 2 ms for a Backspace).
    unsafe fn delete_word(&mut self, h: HWND, forward: bool) {
        const MAX_BACKSPACES: usize = 64;
        let before = dialogs::edit_sel(h);
        let Some((start, end)) = dialogs::word_key_range(h, forward) else { return };
        self.doc_mut().hist.seal();
        let steps = self.doc().hist.steps();
        // One change for the history and the other pane, at the end.
        SUPPRESS.with(|f| f.set(true));
        self.split_syncing = true;
        if before.0 != before.1 || end - start > MAX_BACKSPACES {
            SendMessageW(h, EM_SETSEL, start, end as isize);
            DefSubclassProc(h, WM_CHAR, VK_BACK as usize, 1);
        } else {
            // One Backspace takes a whole CR LF or surrogate pair.
            SendMessageW(h, EM_SETSEL, end, end as isize);
            let mut at = end;
            while at > start {
                DefSubclassProc(h, WM_CHAR, VK_BACK as usize, 1);
                let now = dialogs::edit_sel(h).0;
                if now >= at {
                    break; // the control refused
                }
                at = now;
            }
        }
        self.split_syncing = false;
        SUPPRESS.with(|f| f.set(false));
        if h == self.edit() {
            self.capture(Route::Record);
            self.sync_split_edit(false);
        } else {
            self.sync_split_edit(true); // takes the change too
        }
        let hist = &mut self.doc_mut().hist;
        hist.seal();
        if hist.steps() != steps {
            hist.set_sel(false, before, (start, start));
        }
        self.update_status();
        self.update_brackets();
        self.sync_gutter();
    }

    /// Alt+Up and Alt+Down in `h` (see `delete_word`). False: not in this tab or mode.
    fn move_lines(&mut self, h: HWND, down: bool) -> bool {
        if self.view_only() || !(self.is_org_doc() || (self.typing_mode() && !self.doc().large_mode)) {
            return false;
        }
        let before = dialogs::edit_sel(h);
        let Some(ed) = lines::move_lines(&self.doc().shadow, before.0, before.1, down) else { return true };
        let (sel, steps, main) = (ed.sel, self.doc().hist.steps(), self.edit());
        unsafe {
            // The lines keep their own line breaks.
            SendMessageW(main, EM_SETEXTENDEDSTYLE, ES_EX_CONVERT_EOL_ON_PASTE, 0);
            self.apply_edit_in(h, ed);
            SendMessageW(main, EM_SETEXTENDEDSTYLE, ES_EX_CONVERT_EOL_ON_PASTE, ES_EX_CONVERT_EOL_ON_PASTE as isize);
        }
        let hist = &mut self.doc_mut().hist;
        if hist.steps() != steps {
            hist.set_sel(false, before, sel);
        }
        self.update_status();
        true
    }

    /// Replace a range and select the result, as one undo step, keeping the
    /// viewport where it was: a whole-document replace resets the control's
    /// first visible line, and EM_SCROLLCARET would jump to the caret. Restore
    /// the saved top line instead (the control clamps it to the new text).
    fn apply_edit_preserving_scroll(&mut self, ed: lines::Edit) {
        let e = self.edit();
        let want_top = unsafe { SendMessageW(e, EM_GETFIRSTVISIBLELINE, 0, 0) as i32 };
        self.doc_mut().hist.seal();
        self.put_text(Some((ed.start, ed.end)), &ed.with, Route::Record);
        self.doc_mut().hist.seal();
        unsafe {
            SendMessageW(e, EM_SETSEL, ed.sel.0, ed.sel.1 as isize);
            let cur_top = SendMessageW(e, EM_GETFIRSTVISIBLELINE, 0, 0) as i32;
            let delta = want_top - cur_top;
            if delta != 0 {
                SendMessageW(e, EM_LINESCROLL, 0, delta as isize);
            }
        }
        let _ = want_top; // EM_LINESCROLL above already restored it; control clamps
    }

    /// Replace a range and select the result, as one undo step.
    fn apply_edit(&mut self, ed: lines::Edit) {
        self.apply_edit_in(self.edit(), ed);
    }

    /// `apply_edit` for a key pressed in `h`: the tab's editor or the second pane
    /// of the same tab. The other pane keeps its caret.
    fn apply_edit_in(&mut self, h: HWND, ed: lines::Edit) {
        let (main, own) = (self.edit(), self.sel());
        self.doc_mut().hist.seal();
        self.put_text(Some((ed.start, ed.end)), &ed.with, Route::Record);
        self.doc_mut().hist.seal();
        unsafe {
            if h != main {
                SendMessageW(main, EM_SETSEL, own.0, own.1 as isize);
            }
            SendMessageW(h, EM_SETSEL, ed.sel.0, ed.sel.1 as isize);
            SendMessageW(h, EM_SCROLLCARET, 0, 0);
        }
    }

    /// Edit › Format JSON: the whole text, as one undo step. Text that is not
    /// JSON stays as it is, and the caret goes to where it stops being JSON.
    fn format_json(&mut self) {
        let t = &self.doc().shadow;
        match json::format(t, json::eol_of(t)) {
            Ok(f) if f == *t => self.set_message(crate::i18n::tr().msg_json_already_formatted),
            Ok(f) => {
                let ed = lines::Edit { start: 0, end: t.len(), with: f, sel: (0, 0) };
                self.apply_edit(ed);
                // The formatted text indents with two spaces: read it again.
                let def = self.default_indent();
                self.doc_mut().detect_indent(def);
                self.set_message("");
            }
            Err(json::Error::TooBig) => self.set_message(crate::i18n::tr().msg_json_too_deep),
            Err(json::Error::At(at)) => {
                let (ln, _) = json::line_col(t, at);
                // Col as the status bar counts it: a tab to the next stop.
                let ls = t[..at.min(t.len())].iter().rposition(|&c| c == 10 || c == 13).map_or(0, |k| k + 1);
                let col = lines::display_col(&t[ls..at.min(t.len()).max(ls)], self.settings.tab_width) + 1;
                unsafe {
                    SendMessageW(self.edit(), EM_SETSEL, at, at as isize);
                    SendMessageW(self.edit(), EM_SCROLLCARET, 0, 0);
                }
                let tr = crate::i18n::tr(); self.set_message(&format!("{} {} {ln}, {} {col}.", tr.msg_json_invalid_prefix, tr.status_ln, tr.status_col));
                self.update_status();
            }
        }
    }

    /// Tab and Shift+Tab, from the editor's WM_CHAR. True: handled, no tab
    /// character. Like VS Code: a selection over lines indents or outdents each
    /// line, Shift+Tab outdents the caret line, and a text indented with spaces
    /// gets spaces to the next stop.
    fn tab_key(&mut self, h: HWND, shift: bool) -> bool {
        self.refresh_default_indent();
        let (s, e) = dialogs::edit_sel(h);
        let tab = self.settings.tab_width;
        // The tab's indent (detector, default or the user's choice; see
        // `IndentStyle::width` for the width rule).
        let unit = self.doc().indent.unit(tab);
        let t = &self.doc().shadow;
        let (s, e) = (s.min(t.len()), e.min(t.len()));
        if shift || t[s..e].iter().any(|&c| c == 10 || c == 13) {
            if let Some(ed) = lines::indent(t, s, e, &unit, shift, tab) {
                self.apply_edit_in(h, ed);
            }
            return true;
        }
        let col = s - t[..s].iter().rposition(|&c| c == 10 || c == 13).map_or(0, |k| k + 1);
        match lines::spaces_for_tab(&unit, col) {
            Some(n) if h == self.edit() => {
                self.replace_sel(&vec![32u16; n]);
                true
            }
            Some(n) => {
                self.apply_edit_in(h, lines::Edit { start: s, end: e, with: vec![32; n], sel: (s + n, s + n) });
                true
            }
            None => false,
        }
    }

    // ------------------------------------------------------------ tabs

    fn alloc_session_id(&mut self) -> u64 {
        let id = self.next_session_id;
        self.next_session_id = self.next_session_id.wrapping_add(1).max(1);
        id
    }

    pub(super) fn schedule_autosave(&mut self) {
        if !self.settings.autosave || self.hwnd.is_null() {
            return;
        }
        self.session_dirty = true;
        unsafe { SetTimer(self.hwnd, AUTOSAVE_TIMER, 2000, None) };
    }

    fn flush_session(&mut self) {
        self.flush_session_inner(None);
    }

    fn flush_session_inner(&mut self, dir_override: Option<&std::path::Path>) {
        if !self.settings.autosave {
            return;
        }
        let dir: &std::path::Path = match dir_override {
            Some(d) => d,
            None => &self.session_dir,
        };
        if dir.as_os_str().is_empty() {
            return;
        }
        let total_docs = self.docs.len();
        let live = self.view_split.is_markdown_live();
        let mut tabs = Vec::with_capacity(total_docs);
        let mut dirty_buffers = Vec::new();
        let mut pending: Vec<(usize, u64)> = Vec::new();
        for (idx, d) in self.docs.iter_mut().enumerate() {
            let modified = unsafe { SendMessageW(d.edit, EM_GETMODIFY, 0, 0) != 0 };
            let needs_buf = d.session_keeps() && (modified || (d.path.is_none() && !d.shadow.is_empty()));
            let mut sel_start: u32 = 0;
            let mut sel_end: u32 = 0;
            unsafe {
                SendMessageW(d.edit, EM_GETSEL, &mut sel_start as *mut u32 as usize, &mut sel_end as *mut u32 as isize);
            }
            let buffer_file = if needs_buf {
                let fname = session::buffer_filename(d.session_id);
                if d.saved_session_rev != d.rev || !dir.join(&fname).exists() {
                    dirty_buffers.push((fname.clone(), String::from_utf16_lossy(&d.shadow)));
                    pending.push((idx, d.rev));
                }
                Some(fname)
            } else {
                None
            };
            if d.path.is_some() || buffer_file.is_some() || total_docs > 1 {
                let first_visible_line = unsafe { SendMessageW(d.edit, EM_GETFIRSTVISIBLELINE, 0, 0).max(0) as usize };
                tabs.push(session::SessionTab {
                    id: d.session_id,
                    path: d.path.clone(),
                    modified,
                    encoding: d.encoding,
                    caret: sel_start as usize,
                    sel_end: sel_end as usize,
                    first_visible_line,
                    buffer_file,
                    stamp: d.disk_stamp,
                    view: d.view_state(live),
                });
            }
            let _ = idx;
        }
        let result = if tabs.is_empty() {
            // Only this window's own session directory is cleared; a sibling
            // window's session under the same root is untouched.
            session::clear_session(dir);
            if dir_override.is_none() {
                let _ = std::fs::remove_dir_all(dir);
            }
            Ok(())
        } else {
            let snap = session::SessionSnapshot {
                active_tab: self.cur.min(tabs.len().saturating_sub(1)),
                // With one tab at most the list skips none, so the numbers are the tabs.
                split: self.view_split.snapshot(),
                tabs,
            };
            session::save_snapshot_to(dir, &snap, &dirty_buffers)
        };
        if result.is_ok() {
            for (doc_idx, rev) in &pending {
                if let Some(d) = self.docs.get_mut(*doc_idx) {
                    if d.rev == *rev {
                        d.saved_session_rev = *rev;
                    }
                }
            }
            self.session_dirty = false;
        } else {
            self.session_dirty = true;
            if !self.hwnd.is_null() {
                unsafe { SetTimer(self.hwnd, AUTOSAVE_TIMER, 2000, None) };
            }
        }
    }

    fn adopt_orphaned_sessions(&mut self) {
        let Some(root) = session::default_session_dir() else { return };
        self.session_dir = session::own_session_dir(&root);
        let _ = session::adopt_orphaned_sessions(&root, std::process::id(), session::pid_is_alive);
    }

    fn clear_own_session(&self) {
        session::remove_session_dir(&self.session_dir);
    }

    fn restore_session(&mut self) {
        let dir = self.session_dir.clone();
        if dir.as_os_str().is_empty() {
            return;
        }
        let Some(snap) = session::load_snapshot_from(&dir) else { return };
        let mut restored = 0usize;
        let mut restored_scrolls: Vec<(usize, usize)> = Vec::new();
        // The tab to show. A tab that does not come back moves the numbers of the next ones.
        let mut active = 0usize;
        // The tab of each saved one, by its editor: the numbers move while tabs open.
        let mut came_back: Vec<Option<HWND>> = vec![None; snap.tabs.len()];
        for (k, t) in snap.tabs.iter().enumerate() {
            if let Some(ref bfile) = t.buffer_file {
                if let Some(content) = session::read_buffer(&dir, bfile) {
                    if restored > 0 || !self.is_pristine(self.cur) {
                        self.new_tab();
                    }
                    let utf16: Vec<u16> = content.encode_utf16().collect();
                    let mut w = utf16.clone();
                    w.push(0);
                    let e = self.edit();
                    let s = t.caret.min(utf16.len());
                    let end = t.sel_end.min(utf16.len()).max(s);
                    SUPPRESS.with(|f| f.set(true));
                    unsafe {
                        SetWindowTextW(e, w.as_ptr());
                        SendMessageW(e, EM_SETSEL, s, end as isize);
                        SendMessageW(e, EM_SETMODIFY, 1, 0);
                    }
                    SUPPRESS.with(|f| f.set(false));
                    let def = self.default_indent();
                    let d = self.doc_mut();
                    d.session_id = t.id;
                    d.path = t.path.clone();
                    // The stamp of the draft's own file: an edit that another program
                    // made while RENotepad was closed asks before a save replaces it.
                    // A session of an older version has none: the file as it is now.
                    d.disk_stamp = t.stamp.or_else(|| t.path.as_deref().and_then(file_stamp));
                    d.encoding = t.encoding;
                    d.kind = t.path.as_deref().map_or(DocKind::Text, route_doc_kind);
                    d.shadow = utf16;
                    d.hist.reset();
                    d.hist.forget_saved(); // the draft is not the text on disk: undo never makes it saved
                    d.rev = 1;
                    d.detect_indent(def);
                    d.saved_session_rev = 1;
                    if self.next_session_id <= t.id {
                        self.next_session_id = t.id.wrapping_add(1);
                    }
                    // A session of an older version can hold the text view of a binary file.
                    if t.path.as_deref().is_some_and(|p| matches!(gate::classify(p, std::fs::metadata(p).map_or(0, |m| m.len())), Some(gate::GateKind::Binary { .. }))) {
                        self.set_binary_readonly();
                    }
                    restored_scrolls.push((self.cur, t.first_visible_line));
                    came_back[k] = Some(self.edit());
                    restored += 1;
                    if k <= snap.active_tab {
                        active = self.cur;
                    }
                    continue;
                }
            }
            if let Some(ref p) = t.path {
                if std::path::Path::new(p).exists() {
                    self.open_path(p, None);
                    if !self.doc().path.as_deref().is_some_and(|q| q.eq_ignore_ascii_case(p)) {
                        continue; // it did not open: the active tab is another file
                    }
                    // The user opened the same bytes in another encoding than the detected one.
                    if self.doc().encoding != t.encoding && t.stamp.is_some() && t.stamp == self.doc().disk_stamp && !self.view_only() && !self.overlay_active() {
                        self.load(p, Some(t.encoding));
                    }
                    let len = self.doc().shadow.len();
                    let s = t.caret.min(len);
                    let end = t.sel_end.min(len).max(s);
                    let e = self.edit();
                    unsafe {
                        SendMessageW(e, EM_SETSEL, s, end as isize);
                    }
                    self.doc_mut().session_id = t.id;
                    if self.next_session_id <= t.id {
                        self.next_session_id = t.id.wrapping_add(1);
                    }
                    restored_scrolls.push((self.cur, t.first_visible_line));
                    came_back[k] = Some(self.edit());
                    restored += 1;
                    if k <= snap.active_tab {
                        active = self.cur;
                    }
                }
            }
        }
        if restored > 0 {
            // An empty tab is not kept, but a split pane that showed one needs it.
            for &p in snap.split.iter().flat_map(|s| &s.panes) {
                if snap.tabs.get(p).is_some_and(|t| t.path.is_none() && t.buffer_file.is_none()) && came_back[p].is_none() {
                    self.new_tab();
                    came_back[p] = Some(self.edit());
                    if p == snap.active_tab {
                        active = self.cur;
                    }
                }
            }
            let at = |a: &App, k: usize| came_back.get(k).copied().flatten().and_then(|e| a.docs.iter().position(|d| d.edit == e));
            for (k, t) in snap.tabs.iter().enumerate() {
                if let Some(i) = at(self, k) {
                    self.restore_tab_state(i, &t.view);
                }
            }
            self.switch_to(active);
            if let Some(s) = &snap.split {
                self.restore_split(s, s.panes.iter().map(|&p| at(self, p)).collect());
            }
            for (tab_idx, first_line) in restored_scrolls {
                if first_line > 0 && tab_idx < self.docs.len() {
                    let e = self.docs[tab_idx].edit;
                    unsafe {
                        let cur_top = SendMessageW(e, EM_GETFIRSTVISIBLELINE, 0, 0);
                        let delta = first_line as isize - cur_top;
                        if delta != 0 {
                            SendMessageW(e, EM_LINESCROLL, 0, delta);
                        }
                    }
                }
            }
            self.update_title();
            self.invalidate_chrome();
            self.update_status();
        }
    }

    /// The zoom, bookmarks, Follow tail and preview of tab `i` from the session.
    fn restore_tab_state(&mut self, i: usize, v: &session::TabState) {
        let e = self.docs[i].edit;
        if let Some(z) = v.zoom.filter(|&z| z != self.docs[i].zoom) {
            self.docs[i].zoom = z;
            unsafe { SendMessageW(e, EM_SETZOOM, z as usize, 100) };
            self.pad_edit(e);
            let p = self.docs[i].preview;
            if !p.is_null() {
                unsafe { SendMessageW(p, EM_SETZOOM, z as usize, 100) };
                self.pad_edit(p);
            }
        }
        // The file can be shorter now.
        let lines = unsafe { SendMessageW(e, EM_GETFILELINECOUNT, 0, 0) }.max(1) as usize;
        let kept: Vec<usize> = v.bookmarks.iter().copied().filter(|&l| l < lines).collect();
        self.docs[i].bookmarks = bookmarks::Bookmarks::from_line_numbers(&kept);
        if v.follow_tail && self.docs[i].path.is_some() {
            self.docs[i].follow_tail = true;
            unsafe { SetTimer(self.hwnd, TAIL_TIMER, 500, None) };
        }
        table_view::restore_view(self.docs[i].table_view, &v.table);
        if v.preview && self.docs[i].preview.is_null() && self.live_preview_fits(i) {
            self.switch_to(i);
            self.set_preview(true);
        }
    }

    /// The split view of the session; `panes` are its tabs as they came back.
    fn restore_split(&mut self, s: &session::SplitSnap, panes: Vec<Option<usize>>) {
        match s.mode.as_str() {
            "markdown" => self.toggle_markdown_live_split(),
            "same" => {
                self.view_split.mode = split::SplitMode::SameDoc;
                self.ensure_split_clone_edit();
                self.apply_split_visibility();
            }
            name => {
                let Some(layout) = split::SplitLayout::from_name(name) else { return };
                let all = panes.iter().all(Option::is_some);
                let active = panes.get(s.active_pane).copied().flatten().unwrap_or(self.cur);
                let panes: Vec<usize> = panes.into_iter().flatten().collect();
                let Some(at) = panes.iter().position(|&p| p == active) else { return };
                self.cur = active;
                self.view_split.set_multi_layout(layout, panes, at);
                if all {
                    self.view_split.restore_ratios(&s.ratios);
                }
                self.apply_split_visibility();
                unsafe { SetFocus(self.view()) };
                return;
            }
        }
        self.view_split.restore_ratios(&s.ratios);
        self.layout();
    }

    fn new_tab(&mut self) {
        let zoom = self.settings.zoom;
        let edit = self.make_edit(&[], (0, 0), false, zoom);
        let mut hist = undo::History::default();
        hist.reset();
        let session_id = self.alloc_session_id();
        let indent = self.default_indent();
        self.docs.push(Doc { edit, kind: DocKind::Text, preview: std::ptr::null_mut(), image_view: std::ptr::null_mut(), image_kind: None, table_view: std::ptr::null_mut(), pdf_view: std::ptr::null_mut(), docx_doc: None, image_hex_readonly: false, binary_readonly: false, gate: std::ptr::null_mut(), pending_gate: None, large_mode: false, encoding: Encoding::Utf8, path: None, zoom, details: Vec::new(), shadow: Vec::new(), hist, bookmarks: bookmarks::Bookmarks::default(), brackets: None, disk_stamp: None, follow_tail: false, rev: 0, session_id, saved_session_rev: 0, saved_top_line: None, indent, indent_source: IndentSource::Default, indent_rev: 0, ec: Default::default(), pmap: Default::default() });
        self.switch_to(self.docs.len() - 1);
        self.schedule_autosave();
    }

    fn handle_vim_key(&mut self, key: vim::VimKey) -> bool {
        let e = self.edit();
        if e.is_null() {
            return false;
        }
        let sel = self.sel();
        let action = with_edit_text(e, |t| self.vim.handle_key(key, t, sel));
        let consumed = !matches!(action, vim::VimAction::PassThrough);
        match action {
            vim::VimAction::PassThrough | vim::VimAction::Consumed => {}
            vim::VimAction::SetSel(s, end) => unsafe {
                SendMessageW(e, EM_SETSEL, s, end as isize);
                SendMessageW(e, EM_SCROLLCARET, 0, 0);
            },
            vim::VimAction::Replace { start, end, text, caret } => {
                self.put_text(Some((start, end)), &text, Route::Record);
                // A Helix paste leaves a selection (the pasted text), but
                // Replace carries only a caret: re-apply the tracked Helix
                // selection so the paste stays selected in the control.
                let sel_after = if self.settings.modal_mode == settings::ModalMode::Helix {
                    self.vim.helix_selection()
                } else {
                    None
                };
                let (sel_s, sel_e) = sel_after.unwrap_or((caret, caret));
                unsafe {
                    SendMessageW(e, EM_SETSEL, sel_s, sel_e as isize);
                    SendMessageW(e, EM_SCROLLCARET, 0, 0);
                }
            }
            vim::VimAction::Undo => self.undo(false),
            vim::VimAction::Redo => self.undo(true),
            vim::VimAction::OpenFind => unsafe {
                PostMessageW(self.hwnd, WM_COMMAND, IDM_FIND as usize, 0);
            },
        }
        if consumed {
            self.update_status();
        }
        consumed
    }

    fn cancel_smooth_scroll(&mut self) {
        self.frame_clock.stop();
        self.smooth_scroll.cancel();
    }

    fn start_smooth_wheel(&mut self, hwnd: HWND, wheel_delta: i16, is_pixel_mode: bool) -> bool {
        const EM_GETSCROLLPOS: u32 = WM_USER + 221;
        unsafe {
            let mut lines_per_notch: u32 = 3;
            SystemParametersInfoW(
                SPI_GETWHEELSCROLLLINES,
                0,
                &mut lines_per_notch as *mut u32 as *mut _,
                0,
            );
            // A page for each notch: the control does whole notches itself.
            let by_page = lines_per_notch == u32::MAX;
            if by_page && wheel_delta % 120 == 0 {
                return false;
            }
            if lines_per_notch == 0 {
                return true;
            }
            let pixels_per_line = (20.0 * (self.dpi as f64) / 96.0).max(16.0);
            let (min_pos, max_pos, current, page_lines) = if is_pixel_mode {
                let mut si: SCROLLINFO = std::mem::zeroed();
                si.cbSize = std::mem::size_of::<SCROLLINFO>() as u32;
                si.fMask = SIF_RANGE | SIF_PAGE;
                if GetScrollInfo(hwnd, SB_VERT, &mut si) == 0 {
                    return false;
                }
                let max_p = (si.nMax - (si.nPage as i32) + 1).max(si.nMin) as f64;
                let mut pt = POINT { x: 0, y: 0 };
                SendMessageW(hwnd, EM_GETSCROLLPOS, 0, &mut pt as *mut POINT as isize);
                (si.nMin as f64, max_p, pt.y as f64, (f64::from(si.nPage) / pixels_per_line) as u32)
            } else {
                let total_lines = SendMessageW(hwnd, EM_GETLINECOUNT, 0, 0).max(1) as i32;
                let mut si: SCROLLINFO = std::mem::zeroed();
                si.cbSize = std::mem::size_of::<SCROLLINFO>() as u32;
                si.fMask = SIF_PAGE;
                let page = if GetScrollInfo(hwnd, SB_VERT, &mut si) != 0 && si.nPage > 0 {
                    si.nPage as i32
                } else {
                    1
                };
                let max_p = (total_lines - page).max(0) as f64;
                let cur = SendMessageW(hwnd, EM_GETFIRSTVISIBLELINE, 0, 0).max(0) as f64;
                (0.0, max_p, cur, page as u32)
            };
            if max_pos <= min_pos {
                return true;
            }
            if by_page {
                lines_per_notch = page_lines.max(1);
            }
            let delta = smooth_scroll::wheel_delta_to_steps(wheel_delta, lines_per_notch, pixels_per_line, is_pixel_mode);
            if self.smooth_scroll.start_or_accumulate(hwnd, is_pixel_mode, current, delta, min_pos, max_pos) {
                if self.settings.smooth_scroll {
                    self.frame_clock.start(self.hwnd, WM_SMOOTH_FRAME);
                } else if let Some((hwnd, is_pixel_mode, pos)) = self.smooth_scroll.finish_now() {
                    self.scroll_view_to(hwnd, is_pixel_mode, pos);
                }
            }
            true
        }
    }

    /// Scroll an editor to line `pos`, or a preview (pixel mode) to pixel `pos`.
    fn scroll_view_to(&mut self, hwnd: HWND, is_pixel_mode: bool, pos: f64) {
        const EM_GETSCROLLPOS: u32 = WM_USER + 221;
        const EM_SETSCROLLPOS: u32 = WM_USER + 222;
        let want = smooth_scroll::shown_and_rest(pos).0.max(0);
        unsafe {
            if is_pixel_mode {
                let mut pt = POINT { x: 0, y: 0 };
                SendMessageW(hwnd, EM_GETSCROLLPOS, 0, &mut pt as *mut POINT as isize);
                pt.y = want;
                SendMessageW(hwnd, EM_SETSCROLLPOS, 0, &pt as *const POINT as isize);
            } else {
                let diff = want - SendMessageW(hwnd, EM_GETFIRSTVISIBLELINE, 0, 0) as i32;
                if diff != 0 {
                    SendMessageW(hwnd, EM_LINESCROLL, 0, diff as isize);
                    self.sync_gutter();
                }
            }
        }
    }

    fn tick_smooth_scroll(&mut self) {
        let Some((hwnd, is_pixel_mode, new_pos, still_active)) = self.smooth_scroll.step_now() else {
            self.frame_clock.stop();
            return;
        };
        if unsafe { IsWindow(hwnd) == 0 || IsWindowVisible(hwnd) == 0 } {
            self.cancel_smooth_scroll();
            return;
        }
        self.scroll_view_to(hwnd, is_pixel_mode, new_pos);
        if !still_active {
            self.frame_clock.stop();
        }
    }

    /// Restore the scroll a tab had when it was left, or scroll the caret
    /// into view when it was never left (new, opened, or restored tab).
    /// Clamped by the control itself: an out-of-range line scrolls as far as
    /// the text allows, never past the end.
    fn restore_top_line(&self, saved_top: Option<i32>) {
        unsafe {
            let e = self.edit();
            match saved_top {
                Some(want) => {
                    let cur = SendMessageW(e, EM_GETFIRSTVISIBLELINE, 0, 0) as i32;
                    let delta = want - cur;
                    if delta != 0 {
                        SendMessageW(e, EM_LINESCROLL, 0, delta as isize);
                    }
                }
                None => {
                    SendMessageW(e, EM_SCROLLCARET, 0, 0);
                }
            }
        }
    }

    fn switch_to(&mut self, i: usize) {
        self.cancel_smooth_scroll();
        self.span_cache.invalidate();
        if self.settings.modal_mode.is_enabled() {
            self.vim.reset_to_normal();
        }
        if i >= self.docs.len() {
            return;
        }
        let prev_cur = self.cur;
        self.cur = i;
        if self.view_split.is_markdown_live() && !self.live_preview_fits(i) {
            // A viewer takes the whole place: the split ends.
            unsafe { KillTimer(self.hwnd, LIVE_PREVIEW_TIMER) };
            self.view_split.close();
            self.drop_live_previews();
        }
        self.view_split.on_active_tab_changed(prev_cur, i, self.docs.len());
        if self.view_split.is_same_doc() { self.ensure_split_clone_edit(); }
        if self.view_split.is_markdown_live() && self.docs[i].preview.is_null() {
            unsafe {
                let p = preview::create(self.hwnd, PREVIEW_ID);
                SetWindowSubclass(p, Some(preview_subclass), 1, 0);
                theme::apply_control(p, "DarkMode_Explorer");
                let zoom = self.docs[i].zoom;
                if zoom != 100 {
                    SendMessageW(p, EM_SETZOOM, zoom as usize, 100);
                }
                self.docs[i].preview = p;
            }
        }
        let md_live = self.view_split.is_markdown_live();
        let multi_panes: Vec<usize> = self.view_split.panes().to_vec();
        self.bracket_rects = [None, None];
        // Preserve the viewport the user scrolled to: save the outgoing tab's
        // first visible line, and restore the incoming tab's instead of
        // unconditionally scrolling to its caret.
        if prev_cur != i {
            if let Some(prev) = self.docs.get(prev_cur) {
                let top = unsafe { SendMessageW(prev.edit, EM_GETFIRSTVISIBLELINE, 0, 0) as i32 };
                self.docs[prev_cur].saved_top_line = Some(top);
            }
        }
        // A same-tab switch is a refresh (reload, replace, ...): keep the
        // old scroll-to-caret behaviour there; restore only on a real change.
        let saved_top = if prev_cur == i { None } else { self.docs[i].saved_top_line };
        unsafe {
            self.layout();
            if !md_live {
                // The scrollbars settle while the view is still hidden.
                self.fit_scrollbars();
            }
            // Hidden too: a scroll of a shown editor moves the pixels of the tab before,
            // which are still on the screen.
            self.restore_top_line(saved_top);
            if md_live {
                ShowWindow(self.edit(), SW_SHOW);
                if !self.preview().is_null() {
                    ShowWindow(self.preview(), SW_SHOW);
                }
                self.render_preview(self.cur);
                SetFocus(self.edit());
            } else {
                ShowWindow(self.view(), SW_SHOW);
                for &tab_idx in self.view_split.panes() {
                    let v = self.doc_view(tab_idx);
                    if !v.is_null() {
                        ShowWindow(v, SW_SHOW);
                    }
                }
                SetFocus(self.view());
            }
            // The old view goes after the new one is in place: the window
            // never shows the bare area between two tabs.
            for (k, d) in self.docs.iter().enumerate() {
                let in_multi = !multi_panes.is_empty() && multi_panes.contains(&k);
                let has_overlay = (!d.preview.is_null() && !(k == i && md_live))
                    || !d.image_view.is_null()
                    || !d.table_view.is_null()
                    || !d.pdf_view.is_null()
                    || !d.gate.is_null();
                if (k != i && !in_multi) || has_overlay {
                    ShowWindow(d.edit, SW_HIDE);
                }
                if k != i && !in_multi && !d.preview.is_null() {
                    ShowWindow(d.preview, SW_HIDE);
                }
                if k != i && !in_multi && !d.image_view.is_null() {
                    ShowWindow(d.image_view, SW_HIDE);
                }
                if k != i && !in_multi && !d.table_view.is_null() {
                    ShowWindow(d.table_view, SW_HIDE);
                }
                if k != i && !in_multi && !d.pdf_view.is_null() {
                    ShowWindow(d.pdf_view, SW_HIDE);
                }
                if k != i && !in_multi && !d.gate.is_null() {
                    ShowWindow(d.gate, SW_HIDE);
                }
            }
        }
        self.fit_scrollbars();
        self.restore_top_line(saved_top);
        self.update_title();
        self.invalidate_chrome();
        self.set_message("");
        self.update_status();
    }

    /// Untouched Untitled tab: Open and drag-drop reuse it instead of adding a tab.
    fn is_pristine(&self, i: usize) -> bool {
        let d = &self.docs[i];
        d.path.is_none() && !self.doc_modified(i) && unsafe { GetWindowTextLengthW(d.edit) } == 0
    }

    /// false = the user cancelled the save prompt.
    fn close_tab(&mut self, i: usize) -> bool {
        self.close_tab_with(i, true)
    }

    /// `record`: the tab goes on the Reopen closed tab stack (when it is worth keeping).
    fn close_tab_with(&mut self, i: usize, record: bool) -> bool {
        if i >= self.docs.len() {
            return true;
        }
        if self.doc_modified(i) {
            self.switch_to(i);
            if !self.check_save() {
                return false;
            }
        }
        // The last tab closes the window: the session restore covers it.
        let snap = if record { self.closed_tab_snapshot(i, self.docs.len() == 1) } else { None };
        if self.docs.len() == 1 {
            // Closing the last tab closes the window, as in Windows 11.
            // Only this window's own session subdirectory is removed; a
            // sibling window's session stays intact.
            self.clear_own_session();
            self.quit();
            return true;
        }
        let d = self.docs.remove(i);
        session::cleanup_buffer(&self.session_dir, &session::buffer_filename(d.session_id));
        // Its windows go after the next tab shows (below).
        let destroy = |d: Doc| unsafe {
            DestroyWindow(d.edit);
            if !d.preview.is_null() {
                DestroyWindow(d.preview);
            }
            if !d.image_view.is_null() {
                DestroyWindow(d.image_view);
            }
            if !d.table_view.is_null() {
                DestroyWindow(d.table_view);
            }
            if !d.pdf_view.is_null() {
                DestroyWindow(d.pdf_view);
            }
            if !d.gate.is_null() {
                DestroyWindow(d.gate);
            }
        };
        let next = if self.cur > i { self.cur - 1 } else { self.cur.min(self.docs.len() - 1) };
        self.view_split.on_tab_closed(i, self.docs.len(), next);
        if let Some(t) = snap {
            self.closed_tabs.push(t);
        }
        self.switch_to(next);
        destroy(d);
        self.schedule_autosave();
        true
    }

    /// Close the tabs with these editors, one by one. Cancel on a save question
    /// stops the run. CLOSING, as in `confirm_close`: a close of the window that
    /// comes in through a question must not start a second round of questions.
    fn close_tabs(&mut self, edits: &[HWND]) {
        if CLOSING.with(|c| c.replace(true)) {
            return;
        }
        for &e in edits {
            let Some(i) = self.docs.iter().position(|d| d.edit == e) else { continue };
            if !self.close_tab(i) {
                break;
            }
        }
        CLOSING.with(|c| c.set(false));
    }

    /// Ask about every modified tab, or (`all` false) only about those that the
    /// session does not keep; false = cancelled, or already asking.
    fn confirm_close(&mut self, all: bool) -> bool {
        if CLOSING.with(|c| c.replace(true)) {
            return false;
        }
        let mut ok = true;
        for i in 0..self.docs.len() {
            if self.doc_modified(i) && (all || !self.docs[i].session_keeps()) {
                self.switch_to(i);
                if !self.check_save() {
                    ok = false;
                    break;
                }
            }
        }
        CLOSING.with(|c| c.set(false));
        ok
    }

    fn quit(&mut self) {
        self.flush_pending_shell_recent();
        self.save_placement();
        self.store_settings();
        unsafe { DestroyWindow(self.hwnd) };
    }

    fn ensure_menus(&mut self) {
        if self.menus[0].is_null() {
            let (menus, recent_menu) = build_menus();
            self.menus = menus;
            self.recent_menu = recent_menu;
            if self.update_available {
                self.sync_update_menu_dot();
            }
        }
    }

    pub(super) fn ensure_explorer(&mut self) {
        if self.explorer.hwnd.is_null() {
            self.explorer = Explorer::create(self.hwnd, TREE_ID, self.dpi, self.settings.show_hidden);
            self.explorer.set_text_mode(self.settings.files_text);
            dialogs::set_text(self.explorer.pattern_edit, &self.settings.files_pattern);
        }
    }

    pub(super) fn queue_shell_recent(&mut self, path: &str) {
        if self.starting_up {
            self.pending_shell_recent.push(path.to_string());
        } else {
            add_to_shell_recent(path);
        }
    }

    fn flush_pending_shell_recent(&mut self) {
        for p in self.pending_shell_recent.drain(..) {
            add_to_shell_recent(&p);
        }
    }

    fn run_deferred_startup(&mut self) {
        self.flush_pending_shell_recent();
        if let Some(root) = self.pending_startup_root.take() {
            self.ensure_explorer();
            self.explorer.set_root(Some(root));
            self.explorer.reopen_folders(&self.settings.open_folders);
            self.relayout();
        }
        if self.pending_startup_follow {
            self.pending_startup_follow = false;
            self.follow_tab();
        }
        if self.settings.check_updates {
            update::check_async(self.hwnd, false);
        }
        // Once: Notepad's recent files seed File > Recent files. The flag is set
        // before the run, so a child that fails or crashes is not run again.
        // Not in portable mode: the lists of this PC stay on this PC.
        if !crate::portable::on() && !settings::recent_imported() {
            settings::set_recent_imported();
            jumplist::run_async(self.hwnd, jumplist::IMPORT_RECENT, vec!["/ImportNotepadRecent".into()]);
        }
        // Seed existing recent files into the Windows taskbar Jump List Recent
        // category on the background worker so historical files appear immediately.
        let existing_recent = settings::recent();
        if !existing_recent.is_empty() {
            seed_shell_recent(existing_recent);
        }
        // Once in a run, not again for each File > New window.
        if crate::portable::memory_only() && !std::env::args().any(|a| a == "--new-window") {
            let dir = crate::portable::dir().map(|d| d.display().to_string()).unwrap_or_default();
            self.error(&i18n::tr().msg_portable_readonly.replace("{app}", APP_NAME).replace("{path}", &dir));
        }
    }

    fn cycle_tab(&mut self, forward: bool) {
        let n = self.docs.len();
        self.switch_to(if forward { (self.cur + 1) % n } else { (self.cur + n - 1) % n });
    }

    /// Show the active tab as formatted Markdown (on) or as its text (off).
    fn set_preview(&mut self, on: bool) {
        if on == !self.preview().is_null() {
            return;
        }
        self.schedule_autosave();
        unsafe {
            if on {
                // Find and Replace act on the hidden text: close them.
                if !self.find_dlg.is_null() {
                    DestroyWindow(self.find_dlg);
                }
                let p = preview::create(self.hwnd, PREVIEW_ID);
                SetWindowSubclass(p, Some(preview_subclass), 1, 0);
                theme::apply_control(p, "DarkMode_Explorer");
                let zoom = self.doc().zoom;
                if zoom != 100 {
                    SendMessageW(p, EM_SETZOOM, zoom as usize, 100);
                }
                SetWindowPos(self.status.hwnd, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                self.doc_mut().preview = p;
                // Laid out first: the render fits the boxes and tables to the width.
                self.layout();
                self.render_preview(self.cur);
            } else {
                // Cleared first: destroying the focused preview sends WM_SETFOCUS, which focuses view().
                let p = std::mem::replace(&mut self.doc_mut().preview, std::ptr::null_mut());
                DestroyWindow(p);
            }
        }
        self.switch_to(self.cur);
    }

    /// Show tab `i`'s text in its preview, at the preview's width. A Markdown
    /// re-render keeps the block at the top of the view at the same y: the
    /// block's source line, moved by the lines that the edit added or removed
    /// above it, finds it in the new render (`preview::remap_line`). When the
    /// edit was in view and the caret's line no longer is (typing at the end),
    /// the live preview follows it.
    fn render_preview(&mut self, i: usize) {
        let caret = (i == self.cur && self.view_split.is_markdown_live()).then(|| self.caret_file_line());
        let d = &mut self.docs[i];
        if !d.preview.is_null() {
            match d.kind {
                DocKind::Rtf => {
                    preview::render_rtf_stream(d.preview, &preview::rtf_bytes(&get_edit_text(d.edit), d.encoding));
                }
                DocKind::Docx => {
                    if let Some(ref doc) = d.docx_doc {
                        preview::render_docx(d.preview, doc);
                    }
                }
                _ => {
                    let dir = d.path.as_deref().and_then(|p| std::path::Path::new(p).parent());
                    let src = get_edit_text(d.edit);
                    let raw = String::from_utf16_lossy(&src);
                    if d.path.as_deref().is_some_and(org::is_org) {
                        // Org's Markdown has other lines than the file: no anchor.
                        preview::render(d.preview, &org::to_markdown(&raw), dir, &d.details);
                        d.pmap = PreviewMap::default();
                    } else {
                        let p = d.preview;
                        let m = &mut d.pmap;
                        // A new control has no text yet, and the map is of the last one.
                        if unsafe { GetWindowTextLengthW(p) } == 0 {
                            *m = PreviewMap { follow: m.follow, ..Default::default() };
                        }
                        let anchor = preview::top_anchor(p, &m.blocks).map(|a| preview::Anchor { line: preview::remap_line(&m.src, &src, a.line), y: a.y });
                        let edit_was_shown = preview::first_changed_line(&m.src, &src).is_some_and(|l| preview::line_shown(p, &m.blocks, l));
                        let before = preview::scroll_y(p);
                        m.blocks = preview::render_anchored(p, &raw, dir, &d.details, anchor);
                        m.src = src;
                        m.rev = d.rev;
                        self.smooth_scroll.view_moved(p, preview::scroll_y(p) - before);
                        let later = std::mem::take(&mut m.follow_later);
                        if let Some(line) = caret.filter(|_| later || edit_was_shown) {
                            // Typing goes on under the line: leave room there.
                            if preview::show_line(p, &m.blocks, line, if later { 0.25 } else { 0.67 }) {
                                self.cancel_smooth_scroll();
                            }
                        }
                    }
                }
            }
        }
        self.keep_editor_caret();
    }

    /// A new preview (RichEdit) makes a caret of its own when it gets its first
    /// text, and a thread has only one: the focused editor then has none, and no
    /// caret events. Give it back.
    fn keep_editor_caret(&self) {
        let e = self.edit();
        unsafe {
            let mut g: GUITHREADINFO = std::mem::zeroed();
            g.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
            if GetFocus() == e && GetGUIThreadInfo(GetCurrentThreadId(), &mut g) != 0 && !g.hwndCaret.is_null() && g.hwndCaret != e {
                SendMessageW(e, WM_KILLFOCUS, 0, 0);
                SendMessageW(e, WM_SETFOCUS, 0, 0);
            }
        }
    }

    /// The caret's line in the file (0-based), also with word wrap on.
    fn caret_file_line(&self) -> u32 {
        unsafe {
            let e = self.edit();
            let idx = SendMessageW(e, EM_GETCARETINDEX, 0, 0) as usize;
            SendMessageW(e, EM_FILELINEFROMCHAR, idx, 0).max(0) as u32
        }
    }

    /// Follow the editor in the live split: when the caret moved to another line
    /// without an edit (arrows, a click, Go to, Find) and that line is outside
    /// the preview's view, scroll the preview to it. A caret move by typing is
    /// for `render_preview`.
    fn preview_follow_caret(&mut self) {
        if !self.view_split.is_markdown_live() || self.docs.is_empty() {
            return;
        }
        let line = self.caret_file_line();
        let d = &mut self.docs[self.cur];
        let prev = d.pmap.follow.replace((d.rev, line));
        if d.preview.is_null() || d.pmap.blocks.is_empty() || !matches!(prev, Some((rev, l)) if rev == d.rev && l != line) {
            return;
        }
        if d.pmap.rev != d.rev {
            d.pmap.follow_later = true; // the block map is of the old text
        } else if preview::show_line(d.preview, &d.pmap.blocks, line, 0.25) {
            self.cancel_smooth_scroll();
        }
    }

    /// WM_PREVIEW_TEST: 0 the source line of the live preview's top block, 1 its
    /// y; 2 whether source line `arg` is in the preview's view; 3 the preview's
    /// scroll position; -1 when there is no block map.
    fn test_preview(&self, what: usize, arg: isize) -> LRESULT {
        let Some(d) = self.docs.get(self.cur).filter(|d| !d.preview.is_null()) else { return -1 };
        let Some(top) = preview::top_anchor(d.preview, &d.pmap.blocks) else { return -1 };
        match what {
            0 => top.line as LRESULT,
            1 => top.y as LRESULT,
            2 => preview::line_shown(d.preview, &d.pmap.blocks, arg.max(0) as u32) as LRESULT,
            3 => preview::scroll_y(d.preview) as LRESULT,
            _ => -1,
        }
    }

    fn is_org_doc(&self) -> bool {
        self.docs.get(self.cur).and_then(|d| d.path.as_deref()).is_some_and(org::is_org)
    }

    fn org_apply_edit(&mut self, h: HWND, edit: Option<(usize, usize, Vec<u16>, usize)>) -> bool {
        let Some((start, end, with, caret)) = edit else { return false };
        self.apply_edit_in(h, lines::Edit { start, end, with, sel: (caret, caret) });
        self.update_status();
        true
    }

    fn org_cycle_todo(&mut self, h: HWND) -> bool {
        if !self.is_org_doc() {
            return false;
        }
        let text = get_edit_text(self.edit());
        let (caret, _) = dialogs::edit_sel(h);
        self.org_apply_edit(h, org::cycle_todo(&text, caret))
    }

    fn org_promote_demote(&mut self, h: HWND, demote: bool) -> bool {
        if !self.is_org_doc() {
            return false;
        }
        let text = get_edit_text(self.edit());
        let (caret, _) = dialogs::edit_sel(h);
        self.org_apply_edit(h, org::promote_demote_heading(&text, caret, demote))
    }

    pub(super) fn clear_image_and_gate(&mut self) {
        let iv = std::mem::replace(&mut self.doc_mut().image_view, std::ptr::null_mut());
        if !iv.is_null() {
            unsafe { DestroyWindow(iv) };
        }
        let tv = std::mem::replace(&mut self.doc_mut().table_view, std::ptr::null_mut());
        if !tv.is_null() {
            unsafe { DestroyWindow(tv) };
        }
        let pdf = std::mem::replace(&mut self.doc_mut().pdf_view, std::ptr::null_mut());
        if !pdf.is_null() {
            unsafe { DestroyWindow(pdf) };
        }
        let g = std::mem::replace(&mut self.doc_mut().gate, std::ptr::null_mut());
        if !g.is_null() {
            unsafe { DestroyWindow(g) };
        }
        let d = self.doc_mut();
        d.kind = DocKind::Text;
        d.image_kind = None;
        d.docx_doc = None;
        d.image_hex_readonly = false;
        d.binary_readonly = false;
        d.pending_gate = None;
    }

    pub(super) fn show_gate(&mut self, path: &str, size: u64, kind: gate::GateKind, forced: Option<Encoding>) {
        let g = gate::create(self.hwnd, path, size, kind);
        let d = self.doc_mut();
        d.path = Some(path.to_string());
        d.gate = g;
        d.pending_gate = Some((path.to_string(), forced, kind));
        d.large_mode = true;
        self.switch_to(self.cur);
        self.follow_tab();
    }

    fn open_gated(&mut self, gate_hwnd: HWND) {
        let Some(idx) = self.docs.iter().position(|d| d.gate == gate_hwnd) else { return };
        self.switch_to(idx);
        let Some((path, forced, kind)) = self.doc_mut().pending_gate.take() else { return };
        // "Open anyway" on a gated native file re-enters its viewer
        // (Image, Spreadsheet, Docx, Csv, Rtf) instead of text.
        let viewer = if forced.is_none() { self.load_viewer(&path, route_doc_kind(&path)) } else { None };
        if !viewer.unwrap_or_else(|| self.load_text(&path, forced, true)) {
            self.doc_mut().pending_gate = Some((path, forced, kind)); // the gate stays, and its buttons work
        } else if viewer.is_none() && matches!(kind, gate::GateKind::Binary { .. }) {
            self.set_binary_readonly();
        }
    }

    fn open_gated_hex(&mut self, gate_hwnd: HWND) {
        let Some(idx) = self.docs.iter().position(|d| d.gate == gate_hwnd) else { return };
        self.switch_to(idx);
        let Some(pending) = self.doc_mut().pending_gate.take() else { return };
        if !self.load_hex(&pending.0) {
            self.doc_mut().pending_gate = Some(pending);
        }
    }

    /// The first 64 KB of `path` as a read-only hex dump.
    fn load_hex(&mut self, path: &str) -> bool {
        let total = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        let mut buf = Vec::with_capacity(65536.min(total as usize));
        if let Ok(f) = std::fs::File::open(path) {
            use std::io::Read;
            let _ = f.take(65536).read_to_end(&mut buf);
        } else {
            self.error(&i18n::tr().msg_cannot_read.replace("{path}", path));
            return false;
        }
        self.clear_image_and_gate();
        let hex = image_view::format_hex_with_total(&buf, total, 65536);
        let mut content: Vec<u16> = hex.encode_utf16().collect();
        content.push(0);
        unsafe {
            SendMessageW(self.edit(), EM_SETREADONLY, 0, 0);
            SetWindowTextW(self.edit(), content.as_ptr());
            SendMessageW(self.edit(), EM_SETMODIFY, 0, 0);
            SendMessageW(self.edit(), EM_SETREADONLY, 1, 0);
        }
        content.pop();
        let d = self.doc_mut();
        d.path = Some(path.to_string());
        d.encoding = Encoding::Utf8;
        d.large_mode = true;
        d.image_hex_readonly = true;
        d.binary_readonly = false;
        d.shadow = content;
        d.disk_stamp = file_stamp(path);
        d.hist.reset();
        settings::add_recent(path);
        add_to_shell_recent(path);
        self.switch_to(self.cur);
        self.follow_tab();
        true
    }

    fn close_gated(&mut self, gate_hwnd: HWND) {
        let Some(idx) = self.docs.iter().position(|d| d.gate == gate_hwnd) else { return };
        self.close_tab(idx);
    }

    fn toggle_table_view(&mut self) {
        if self.doc().kind != DocKind::Csv {
            return;
        }
        if !self.table_view().is_null() {
            let tv = std::mem::replace(&mut self.doc_mut().table_view, std::ptr::null_mut());
            unsafe { DestroyWindow(tv) };
            self.switch_to(self.cur);
        } else {
            let text = String::from_utf16_lossy(&get_edit_text(self.edit()));
            let path = self.doc().path.as_deref().unwrap_or("data.csv");
            let model = table_view::parse_csv_tsv(&text, path);
            let tv = table_view::create(self.hwnd, model);
            self.doc_mut().table_view = tv;
            self.switch_to(self.cur);
        }
    }

    fn toggle_image_view(&mut self) {
        // The other view reads the file, so unsaved edits of this one would be
        // lost: ask. Save can give the tab another path and kind.
        if self.doc().image_kind.is_none() || self.doc().path.is_none() || (self.modified() && !self.check_save()) {
            return;
        }
        let (Some(kind), Some(path)) = (self.doc().image_kind, self.doc().path.clone()) else { return };
        if !self.image_view().is_null() {
            // Read first: a tab with no view and an empty editor could save it.
            let bytes = match std::fs::read(&path) {
                Ok(b) => b,
                Err(e) => {
                    self.error(&format!("{path}\n{e}"));
                    return;
                }
            };
            let iv = std::mem::replace(&mut self.doc_mut().image_view, std::ptr::null_mut());
            unsafe { DestroyWindow(iv) };
            // An .svgz is compressed: its bytes are not code to read or to edit.
            let (content, readonly) = if kind.is_svg() && !bytes.starts_with(&[0x1F, 0x8B]) {
                let enc = encoding::detect(&bytes);
                let mut c = encoding::decode(&bytes, enc);
                nul_to_space(&mut c);
                self.doc_mut().encoding = enc;
                (c, false)
            } else {
                let hex = image_view::format_hex(&bytes, 256 * 1024);
                (hex.encode_utf16().collect::<Vec<u16>>(), true)
            };
            let e = self.edit();
            unsafe {
                SendMessageW(e, WM_SETREDRAW, 0, 0);
                SUPPRESS.with(|f| f.set(true));
                SendMessageW(e, EM_SETREADONLY, 0, 0);
                set_edit_text(e, &content);
                SendMessageW(e, EM_SETREADONLY, readonly as usize, 0);
                SUPPRESS.with(|f| f.set(false));
                SendMessageW(e, EM_EMPTYUNDOBUFFER, 0, 0);
                SendMessageW(e, EM_SETMODIFY, 0, 0);
                SendMessageW(e, EM_SETSEL, 0, 0);
                SendMessageW(e, EM_SCROLLCARET, 0, 0);
                SendMessageW(e, WM_SETREDRAW, 1, 0);
            }
            self.doc_mut().shadow = content;
            self.doc_mut().hist.reset();
            self.doc_mut().image_hex_readonly = readonly;
            self.switch_to(self.cur);
        } else {
            let bytes = match std::fs::read(&path) {
                Ok(b) => b,
                Err(e) => {
                    self.error(&format!("{path}\n{e}"));
                    return;
                }
            };
            unsafe {
                SendMessageW(self.edit(), EM_SETREADONLY, 0, 0);
                SendMessageW(self.edit(), EM_SETMODIFY, 0, 0);
            }
            self.doc_mut().image_hex_readonly = false;
            self.doc_mut().image_view = image_view::create(self.hwnd, kind, &bytes, &path);
            self.switch_to(self.cur);
        }
    }

    fn refresh_default_btn(&mut self) {
        let show = !assoc::is_default_txt();
        if self.chrome.show_default_btn != show {
            self.chrome.show_default_btn = show;
            self.invalidate_chrome();
        }
    }

    /// A link clicked in the preview: web links go to the browser, Markdown files open in a tab.
    fn open_link(&mut self, url: &str) {
        let dir = self.doc().path.as_deref().and_then(|p| std::path::Path::new(p).parent()).map(|d| d.to_path_buf());
        match markdown::resolve(url, dir.as_deref()) {
            markdown::Target::Web(u) => open_url(self.hwnd, &u),
            markdown::Target::File(p) => {
                // Normalized, so the already-open check in open_path matches.
                let p = std::path::absolute(&p).unwrap_or(p).to_string_lossy().into_owned();
                if std::path::Path::new(&p).is_file() {
                    self.open_path(&p, None);
                } else {
                    self.error(&i18n::tr().msg_file_not_found.replace("{path}", &p));
                }
            }
            markdown::Target::Details(n) => {
                let d = self.doc_mut();
                match d.details.iter().position(|&k| k == n) {
                    Some(k) => drop(d.details.remove(k)),
                    None => d.details.push(n),
                }
                self.render_preview(self.cur);
            }
            markdown::Target::Nothing => {}
        }
    }

    // ------------------------------------------------------------ view

    /// The user set the zoom of the active tab. New text tabs start with it;
    /// the settings are written when the window closes, not at each wheel step.
    fn set_zoom(&mut self, pct: i32) {
        // A table and a gate have no zoom, and the text behind them does not show.
        if !self.table_view().is_null() || !self.gate().is_null() {
            return;
        }
        let z = pct.clamp(settings::ZOOM_MIN, settings::ZOOM_MAX);
        self.settings.zoom = z;
        self.schedule_autosave();
        self.doc_mut().zoom = z;
        for e in [self.edit(), self.split_clone_edit] {
            if !e.is_null() {
                unsafe { SendMessageW(e, EM_SETZOOM, z as usize, 100) };
                self.pad_edit(e);
            }
        }
        let p = self.preview();
        if !p.is_null() {
            unsafe { SendMessageW(p, EM_SETZOOM, z as usize, 100) };
            self.pad_edit(p);
            if preview::width_changed(p) {
                self.render_preview(self.cur);
            }
        }
        self.fit_scrollbars();
        self.sync_gutter();
        self.update_status();
    }

    /// The control zooms itself on Ctrl+wheel; read back what it chose, and
    /// give the tab's other controls (editor, preview, second pane) the same zoom.
    /// `from` is the control under the pointer: it can be in another split pane.
    fn sync_zoom(&mut self, from: HWND) {
        let (mut num, mut den) = (0i32, 0i32);
        unsafe { SendMessageW(from, EM_GETZOOM, &mut num as *mut i32 as usize, &mut den as *mut i32 as isize) };
        let z = if num > 0 && den > 0 { (num * 100 + den / 2) / den } else { 100 };
        match self.docs.iter().position(|d| d.edit == from || d.preview == from) {
            Some(i) if i != self.cur => {
                let z = z.clamp(settings::ZOOM_MIN, settings::ZOOM_MAX);
                self.settings.zoom = z;
                self.docs[i].zoom = z;
                self.schedule_autosave();
                self.pad_edit(from);
            }
            _ => self.set_zoom(z),
        }
    }

    fn toggle_wrap(&mut self) {
        self.settings.wrap = !self.settings.wrap;
        self.remake_editors();
    }

    /// View › Right-to-left text: all open tabs at once. Unlike a wrap change the lines
    /// stay the same, so each editor also keeps its place, its caret end and its line ending.
    fn toggle_rtl(&mut self) {
        let shown = |a: &App, i: usize| i == a.cur || a.view_split.panes().contains(&i);
        let views: Vec<EditView> = (0..self.docs.len())
            .map(|i| {
                let d = &self.docs[i];
                // A tab that the user did not open yet has only the place to scroll to.
                EditView::of(d.edit, if shown(self, i) { None } else { d.saved_top_line })
            })
            .collect();
        let visited: Vec<bool> = self.docs.iter().map(|d| d.saved_top_line.is_some()).collect();
        let second = (!self.split_clone_edit.is_null()).then(|| (EditView::of(self.split_clone_edit, None), self.pane_edit() == self.split_clone_edit));
        self.settings.rtl = !self.settings.rtl;
        self.remake_editors();
        for (i, v) in views.iter().enumerate() {
            let e = self.docs[i].edit;
            v.select(e);
            if shown(self, i) {
                v.scroll(e);
            }
            if visited[i] {
                self.docs[i].saved_top_line = Some(v.top_line(e));
            }
        }
        if let Some((v, focus)) = second.filter(|_| !self.split_clone_edit.is_null()) {
            v.select(self.split_clone_edit);
            v.scroll(self.split_clone_edit);
            if focus {
                unsafe { SetFocus(self.split_clone_edit) };
            }
        }
        self.update_status();
        self.update_brackets();
        self.sync_gutter();
        self.invalidate_chrome();
    }

    /// The custom layers over the text (colors, marks, arrows, brackets, the gray hint)
    /// can paint. They measure each row from the left, so not over right-to-left text.
    pub(super) fn layers(&self) -> bool {
        !self.settings.rtl
    }

    /// New editors with the same text, for a style that a control takes only at its creation.
    fn remake_editors(&mut self) {
        let mut olds = Vec::with_capacity(self.docs.len());
        for i in 0..self.docs.len() {
            let old = self.docs[i].edit;
            let content = get_edit_text(old);
            let (mut s, mut e) = (0u32, 0u32);
            unsafe { SendMessageW(old, EM_GETSEL, &mut s as *mut u32 as usize, &mut e as *mut u32 as isize) };
            let edit = self.make_edit(&content, (s as usize, e as usize), self.doc_modified(i), self.docs[i].zoom);
            self.docs[i].edit = edit;
            self.docs[i].saved_top_line = None;
            unsafe {
                // A hex or binary view stays read-only.
                if GetWindowLongW(old, GWL_STYLE) as u32 & ES_READONLY as u32 != 0 {
                    SendMessageW(edit, EM_SETREADONLY, 1, 0);
                }
            }
            olds.push(old);
        }
        self.switch_to(self.cur);
        // The old editors stay on the screen until the new ones are in place.
        for old in olds {
            unsafe { DestroyWindow(old) };
        }
    }

    fn choose_font(&mut self) {
        unsafe {
            let mut lf: LOGFONTW = std::mem::zeroed();
            lf.lfHeight = -muldiv(self.settings.point_size, 96, 720);
            lf.lfWeight = self.settings.weight;
            lf.lfItalic = self.settings.italic as u8;
            lf.lfCharSet = self.settings.charset;
            for (d, s) in lf.lfFaceName.iter_mut().zip(self.settings.face.encode_utf16().take(31)) {
                *d = s;
            }
            let mut cf: CHOOSEFONTW = std::mem::zeroed();
            cf.lStructSize = std::mem::size_of::<CHOOSEFONTW>() as u32;
            cf.hwndOwner = self.hwnd;
            cf.lpLogFont = &mut lf;
            cf.Flags = CF_INITTOLOGFONTSTRUCT | CF_SCREENFONTS | CF_NOVERTFONTS | CF_ENABLEHOOK;
            cf.lpfnHook = Some(font_hook);
            // The font dialog reasons in 96-DPI points; keep it system-aware like Notepad does.
            let prev = windows_sys::Win32::UI::HiDpi::SetThreadDpiAwarenessContext(-2isize as _);
            let ok = ChooseFontW(&mut cf) != 0;
            windows_sys::Win32::UI::HiDpi::SetThreadDpiAwarenessContext(prev);
            if !ok {
                return;
            }
            let len = lf.lfFaceName.iter().position(|&c| c == 0).unwrap_or(32);
            self.settings.face = String::from_utf16_lossy(&lf.lfFaceName[..len]);
            self.settings.point_size = cf.iPointSize.max(10);
            self.settings.weight = lf.lfWeight;
            self.settings.italic = lf.lfItalic != 0;
            self.settings.charset = lf.lfCharSet;
            self.make_font();
        }
    }

    fn toggle_dark(&mut self) {
        self.settings.dark = !self.settings.dark;
        theme::set_app_dark(self.settings.dark);
        if self.update_available {
            self.sync_update_menu_dot();
        }
        theme::apply_window(self.hwnd);
        if self.settings.backdrop != settings::Backdrop::None {
            self.apply_backdrop();
        }
        self.explorer.apply_theme();
        self.style_chrome_tip();
        // The shown tabs first, then one repaint of everything, then the hidden
        // tabs (a Markdown render each): the window never shows half a theme.
        let shown = |a: &App, i: usize| i == a.cur || a.view_split.panes().contains(&i);
        for i in (0..self.docs.len()).filter(|&i| shown(self, i)).collect::<Vec<_>>() {
            self.retheme_tab(i);
        }
        if !self.split_clone_edit.is_null() {
            theme::apply_control(self.split_clone_edit, "DarkMode_Explorer");
            self.pad_edit(self.split_clone_edit);
        }
        unsafe {
            if !self.find_dlg.is_null() {
                theme::apply_dialog(self.find_dlg);
                RedrawWindow(self.find_dlg, std::ptr::null(), std::ptr::null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_FRAME | RDW_ERASE);
            }
            RedrawWindow(self.hwnd, std::ptr::null(), std::ptr::null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_FRAME | RDW_ERASE | RDW_UPDATENOW);
        }
        for i in (0..self.docs.len()).filter(|&i| !shown(self, i)).collect::<Vec<_>>() {
            self.retheme_tab(i);
        }
    }

    /// The controls of tab `i` in the theme of now.
    fn retheme_tab(&mut self, i: usize) {
        let (edit, preview) = (self.docs[i].edit, self.docs[i].preview);
        theme::apply_control(edit, "DarkMode_Explorer");
        if !preview.is_null() {
            theme::apply_control(preview, "DarkMode_Explorer");
            self.pad_edit(preview);
            self.render_preview(i);
        }
        let d = &self.docs[i];
        if !d.table_view.is_null() {
            table_view::retheme(d.table_view);
        }
        if !d.pdf_view.is_null() {
            pdf_view::retheme(d.pdf_view);
        }
        if !d.image_view.is_null() {
            image_view::retheme(d.image_view);
        }
        // A new theme resets the control's text rect: put the inset back.
        self.pad_edit(edit);
        self.pad_edit(preview);
    }

    fn save_placement(&mut self) {
        unsafe {
            let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
            wp.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
            if GetWindowPlacement(self.hwnd, &mut wp) != 0 {
                let r = wp.rcNormalPosition;
                self.settings.window = Some((r.left, r.top, r.right - r.left, r.bottom - r.top));
                self.settings.maximized = wp.showCmd == SW_SHOWMAXIMIZED as u32;
            }
        }
    }

    // ------------------------------------------------------------ menus

    /// Drop a menu-bar popup under its button. Left/Right and hovering another
    /// button move along the bar, like a real menu bar.
    fn track_menu(&mut self, first: usize, from_keyboard: bool) {
        self.ensure_menus();
        let mut i = first;
        let mut keyboard = from_keyboard;
        let mut picked;
        loop {
            if i == SETTINGS_MENU && self.chrome.update_dot {
                self.chrome.update_dot = false;
            }
            self.chrome.open_menu = Some(i);
            self.chrome.show_accel = keyboard;
            self.chrome.hover = Hit::Nothing;
            // A click or the Alt key opened a menu: its tooltip goes at once.
            self.suspend_chrome_tip(true);
            self.invalidate_chrome();
            unsafe { UpdateWindow(self.hwnd) };
            let l = self.chrome_layout();
            let mut r = l.menus[i];
            unsafe { MapWindowPoints(self.hwnd, std::ptr::null_mut(), (&mut r as *mut RECT).cast(), 2) };
            NAV.with(|n| n.set(MenuNav { current: i, ..Default::default() }));
            unsafe {
                let hook = SetWindowsHookExW(WH_MSGFILTER, Some(menu_filter), std::ptr::null_mut(), GetCurrentThreadId());
                if keyboard {
                    PostMessageW(self.hwnd, WM_KEYDOWN, VK_DOWN as usize, 0); // highlight the first item
                }
                let tpm = TPMPARAMS { cbSize: std::mem::size_of::<TPMPARAMS>() as u32, rcExclude: r };
                let (align, x) = if i == SETTINGS_MENU { (TPM_RIGHTALIGN, r.right) } else { (TPM_LEFTALIGN, r.left) };
                picked = TrackPopupMenuEx(self.menus[i], align | TPM_TOPALIGN | TPM_VERTICAL | TPM_RETURNCMD, x, r.bottom, self.hwnd, &tpm);
                UnhookWindowsHookEx(hook);
            }
            let state = nav();
            match state.next {
                Some(n) if picked == 0 => {
                    i = n;
                    keyboard = state.from_keyboard;
                }
                _ => break,
            }
        }
        self.chrome.open_menu = None;
        self.chrome.show_accel = false;
        self.suspend_chrome_tip(false);
        self.invalidate_chrome();
        if picked != 0 {
            self.command(picked as u16);
        }
    }

    /// The right-click menu of tab `i`, at the client point (x, y). It acts on
    /// that tab and does not switch to it. The menu and the save questions pump
    /// messages, so the tabs are known by their editor, not by their index.
    fn show_tab_menu(&mut self, i: usize, x: i32, y: i32) {
        const CLOSE: i32 = 1;
        const CLOSE_OTHERS: i32 = 2;
        const CLOSE_RIGHT: i32 = 3;
        const CLOSE_LEFT: i32 = 4;
        const CLOSE_ALL: i32 = 5;
        const REOPEN: i32 = 6;
        let Some(tab) = self.docs.get(i).map(|d| d.edit) else { return };
        let count = self.docs.len();
        self.chrome.hover = Hit::Nothing;
        self.suspend_chrome_tip(true);
        self.invalidate_chrome();
        let tr = i18n::tr();
        let picked = unsafe {
            let m = CreatePopupMenu();
            let item = |id: i32, label: &str, enabled: bool| {
                let w = i18n::menu_text(label);
                AppendMenuW(m, MF_STRING | if enabled { MF_ENABLED } else { MF_GRAYED }, id as usize, w.as_ptr());
            };
            item(CLOSE, tr.file_close_tab, true);
            item(CLOSE_OTHERS, tr.tab_close_others, count > 1);
            item(CLOSE_RIGHT, tr.tab_close_right, i + 1 < count);
            item(CLOSE_LEFT, tr.tab_close_left, i > 0);
            item(CLOSE_ALL, tr.tab_close_all, true);
            AppendMenuW(m, MF_SEPARATOR, 0, std::ptr::null());
            item(REOPEN, tr.file_reopen_tab, !self.closed_tabs.is_empty());
            let mut pt = POINT { x, y };
            ClientToScreen(self.hwnd, &mut pt);
            let cmd = TrackPopupMenuEx(m, TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY, pt.x, pt.y, self.hwnd, std::ptr::null());
            DestroyMenu(m);
            cmd
        };
        self.suspend_chrome_tip(false);
        if picked == REOPEN {
            return self.reopen_closed_tab();
        }
        let edits: Vec<HWND> = self.docs.iter().map(|d| d.edit).collect();
        let Some(at) = edits.iter().position(|&e| e == tab) else { return };
        match picked {
            CLOSE => self.close_tabs(&[tab]),
            CLOSE_OTHERS => self.close_tabs(&[&edits[..at], &edits[at + 1..]].concat()),
            CLOSE_RIGHT => self.close_tabs(&edits[at + 1..]),
            CLOSE_LEFT => self.close_tabs(&edits[..at]),
            CLOSE_ALL => self.close_tabs(&edits),
            _ => {}
        }
    }

    /// Opens a native popup menu under the tab list chevron button listing all open tabs.
    fn track_tab_list_menu(&mut self) {
        if self.docs.is_empty() {
            return;
        }
        self.chrome.pressed = Hit::TabList;
        self.chrome.hover = Hit::Nothing;
        self.invalidate_chrome();
        unsafe { UpdateWindow(self.hwnd) };
        let l = self.chrome_layout();
        let mut r = l.tab_list;
        let picked = unsafe {
            MapWindowPoints(self.hwnd, std::ptr::null_mut(), (&mut r as *mut RECT).cast(), 2);
            let menu = CreatePopupMenu();
            if menu.is_null() {
                0
            } else {
                for i in 0..self.docs.len() {
                    let label = chrome::format_tab_menu_label(&self.tab_title(i), self.doc_modified(i));
                    let w = wide(&label);
                    let flags = MF_STRING | if i == self.cur { MF_CHECKED } else { 0 };
                    AppendMenuW(menu, flags, i + 1, w.as_ptr());
                }
                let tpm = TPMPARAMS { cbSize: std::mem::size_of::<TPMPARAMS>() as u32, rcExclude: r };
                let cmd = TrackPopupMenuEx(menu, TPM_LEFTALIGN | TPM_TOPALIGN | TPM_VERTICAL | TPM_RETURNCMD, r.left, r.bottom, self.hwnd, &tpm);
                DestroyMenu(menu);
                cmd
            }
        };
        self.chrome.pressed = Hit::Nothing;
        self.invalidate_chrome();
        if picked > 0 {
            let idx = (picked - 1) as usize;
            if idx < self.docs.len() {
                self.switch_to(idx);
            }
        }
    }

    /// Fill File › Recent files from the registry; another window may have changed it.
    fn fill_recent_menu(&self) {
        unsafe {
            let tr = crate::i18n::tr();
            let m = self.recent_menu;
            while DeleteMenu(m, 0, MF_BYPOSITION) != 0 {}
            let list = settings::recent();
            if list.is_empty() {
                let w = i18n::menu_text(tr.file_no_recent);
                AppendMenuW(m, MF_STRING | MF_GRAYED, 0, w.as_ptr());
                return;
            }
            let pin_sub = CreatePopupMenu();
            for (i, path) in list.iter().enumerate() {
                // "&1" .. "&9", then "1&0"; a long path keeps its drive and file name.
                let mut short = [0u16; 64];
                let wpath = wide(path);
                let shown = if PathCompactPathExW(short.as_mut_ptr(), wpath.as_ptr(), short.len() as u32, 0) != 0 {
                    String::from_utf16_lossy(&short[..short.iter().position(|&c| c == 0).unwrap_or(0)])
                } else {
                    path.clone()
                };
                let n = i + 1;
                let key = if n < 10 { format!("&{n}") } else { format!("{}&{}", n / 10, n % 10) };
                let w = wide(&format!("{key}  {}", shown.replace('&', "&&")));
                AppendMenuW(m, MF_STRING, (IDM_RECENT as usize) + i, w.as_ptr());
                AppendMenuW(pin_sub, MF_STRING, (IDM_RECENT_PIN as usize) + i, w.as_ptr());
            }
            AppendMenuW(m, MF_SEPARATOR, 0, std::ptr::null());
            let pw = i18n::menu_text(tr.file_pin_recent_submenu);
            AppendMenuW(m, MF_POPUP, pin_sub as usize, pw.as_ptr());
            let w = i18n::menu_text(tr.file_clear_recent);
            AppendMenuW(m, MF_STRING, IDM_CLEAR_RECENT as usize, w.as_ptr());
        }
    }

    /// True when the active tab's file is in the pinned set.
    fn active_pinned(&self) -> bool {
        self.docs
            .get(self.cur)
            .and_then(|d| d.path.as_deref())
            .is_some_and(|p| self.pinned_paths.contains(&jumplist::pin_key(p)))
    }

    /// File > Pin to jump list and the pin button: pins the active file, or
    /// unpins it when it is pinned. One change at a time.
    fn toggle_pin(&mut self) {
        if self.pending_pin_path.is_some() {
            return;
        }
        let Some(path) = self.doc().path.clone() else { return };
        self.pin_gen = self.pin_gen.wrapping_add(1);
        self.pending_pin_path = Some(path.clone());
        jumplist::run_async(self.hwnd, jumplist::TOGGLE, vec!["/ToggleJumpListPin".into(), path]);
    }

    /// The end of toggle_pin.
    fn pin_toggled(&mut self, outcome: Option<jumplist::PinToggle>) {
        let Some(path) = self.pending_pin_path.take() else { return };
        let was_pinned = self.pinned_paths.contains(&jumplist::pin_key(&path));
        jumplist::apply_toggle(&mut self.pinned_paths, &path, outcome);
        self.pin_gen = self.pin_gen.wrapping_add(1);
        self.invalidate_chrome();
        self.set_message(jumplist::toggle_message(crate::i18n::tr(), was_pinned, outcome));
    }

    /// Reads the jump list's pins again in a child process, so that a pin added
    /// or removed on the taskbar shows here. Never two queries at a time, at
    /// most one each PIN_SYNC_GAP, none while a pin change runs.
    fn refresh_pins(&mut self) {
        if self.pin_sync_running || self.pending_pin_path.is_some() || !self.docs.iter().any(|d| d.path.is_some()) {
            return;
        }
        // Like add_recent: a test instance reads only a made-up list.
        if settings::is_test_mode() && std::env::var_os("RENOTEPAD_PINS_TO").is_none() {
            return;
        }
        if self.pin_sync_at.is_some_and(|t| t.elapsed() < PIN_SYNC_GAP) {
            return;
        }
        self.pin_sync_running = true;
        self.pin_sync_at = Some(std::time::Instant::now());
        jumplist::query_pins_async(self.hwnd, self.pin_gen);
    }

    /// The end of refresh_pins. None: the query failed, keep what we have.
    fn pins_listed(&mut self, generation: usize, keys: Option<std::collections::HashSet<String>>) {
        self.pin_sync_running = false;
        if generation != self.pin_gen {
            return; // a pin or unpin ran meanwhile: this answer is stale
        }
        if let Some(keys) = keys {
            if keys != self.pinned_paths {
                self.pinned_paths = keys;
                self.invalidate_chrome();
            }
        }
    }

    fn pin_recent(&mut self, i: usize) {
        if self.pending_pin_path.is_some() {
            return;
        }
        let Some(path) = settings::recent().get(i).cloned() else { return };
        self.pin_gen = self.pin_gen.wrapping_add(1);
        self.pending_pin_path = Some(path.clone());
        jumplist::run_async(self.hwnd, jumplist::PIN, vec!["/PinToJumpList".into(), path]);
    }

    fn open_recent(&mut self, i: usize) {
        let Some(path) = settings::recent().get(i).cloned() else { return };
        let p = std::path::Path::new(&path);
        if !p.is_file() {
            // An unplugged drive or an offline share keeps its entry. Only a file
            // missing from a folder that is there is removed.
            if p.parent().is_some_and(|d| d.is_dir()) {
                settings::remove_recent(&path);
                self.error(&format!("{}\n\n{}", i18n::tr().msg_file_not_found.replace("{path}", &path), i18n::tr().msg_recent_removed));
            } else {
                self.error(&i18n::tr().msg_file_not_found.replace("{path}", &path));
            }
            return;
        }
        self.open_path(&path, None);
    }

    fn init_menu(&self, menu: HMENU) {
        if menu == self.recent_menu {
            self.fill_recent_menu();
            return;
        }
        unsafe {
            let e = self.edit();
            // Non-text viewers are read-only: only Copy (and Find on tables) act on them.
            let has_table = !self.table_view().is_null();
            let editing = !self.overlay_active();
            let (mut s, mut end) = (0u32, 0u32);
            if !has_table {
                SendMessageW(self.view(), EM_GETSEL, &mut s as *mut u32 as usize, &mut end as *mut u32 as isize);
            }
            let has_sel = if has_table {
                table_view::has_selection(self.table_view())
            } else {
                end > s
            };
            let has_text = editing && GetWindowTextLengthW(e) > 0;
            let en = |id: u16, on: bool| {
                EnableMenuItem(menu, id as u32, MF_BYCOMMAND | if on { MF_ENABLED } else { MF_GRAYED });
            };
            let ck = |id: u16, on: bool| {
                CheckMenuItem(menu, id as u32, MF_BYCOMMAND | if on { MF_CHECKED } else { MF_UNCHECKED });
            };
            let pdf_modified = !self.pdf_view().is_null() && pdf_view::is_modified(self.pdf_view());
            let pdf = self.pdf_view();
            let pdf_undo = !pdf.is_null() && (pdf_modified || pdf_view::can_undo(pdf));
            en(IDM_UNDO, (editing && self.doc().hist.can_undo()) || pdf_undo);
            en(IDM_REDO, (editing && self.doc().hist.can_redo()) || (!pdf.is_null() && pdf_view::can_redo(pdf)));
            en(IDM_DUPLICATE, editing);
            en(IDM_FORMAT_JSON, has_text);
            en(IDM_BOOKMARK_TOGGLE, editing);
            let has_bm = editing && !self.doc().bookmarks.is_empty();
            en(IDM_BOOKMARK_NEXT, has_bm);
            en(IDM_BOOKMARK_PREV, has_bm);
            en(IDM_BOOKMARK_CLEAR, has_bm);
            en(IDM_BOOKMARK_DELETE_LINES, has_bm);
            en(IDM_BOOKMARK_REMOVE_UNBOOKMARKED, has_bm);
            en(IDM_LINE_REMOVE_EMPTY, editing);
            en(IDM_LINE_REMOVE_BLANK, editing);
            en(IDM_LINE_REMOVE_DUPES, editing);
            en(IDM_LINE_SORT_ASC, editing);
            en(IDM_LINE_SORT_DESC, editing);
            en(IDM_LINE_TRIM_TRAILING, editing);
            en(IDM_CUT, editing && has_sel);
            en(IDM_COPY, has_sel);
            en(IDM_DELETE, editing && has_sel);
            en(IDM_PASTE, editing && IsClipboardFormatAvailable(13 /* CF_UNICODETEXT */) != 0);
            let iv = self.image_view();
            if image_view::is_editable(iv) {
                use image_view::EditCmd;
                for (id, cmd) in [(IDM_UNDO, EditCmd::Undo), (IDM_REDO, EditCmd::Redo), (IDM_CUT, EditCmd::Cut), (IDM_COPY, EditCmd::Copy), (IDM_PASTE, EditCmd::Paste), (IDM_DELETE, EditCmd::Delete), (IDM_SELECT_ALL, EditCmd::SelectAll)] {
                    en(id, image_view::can(iv, cmd));
                }
            }
            let img_ed = image_view::is_editable(iv);
            en(IDM_PASTE_LAYER, img_ed && image_view::can_paste_as_layer(iv));
            en(IDM_CLEAR_CANVAS, img_ed);
            en(IDM_FIT_WINDOW, img_ed || !pdf.is_null());
            ck(IDM_FIT_WINDOW, img_ed && image_view::is_fit(iv));
            en(IDM_LAYERS_PANEL, img_ed);
            ck(IDM_LAYERS_PANEL, img_ed && image_view::layers_open(iv));
            en(IDM_NEW_IMAGE_CLIPBOARD, crate::image_edit::clipboard_has_image());
            en(IDM_REVEAL_EXPLORER, self.doc().path.is_some());
            en(IDM_REOPEN_TAB, !self.closed_tabs.is_empty());
            en(IDM_GOTO, editing || (!pdf.is_null() && pdf_view::page_info(pdf).1 > 0));
            en(IDM_TIME_DATE, editing);
            ck(IDM_PREVIEW, !editing && !self.view_split.is_markdown_live());
            ck(IDM_SPLIT_MARKDOWN, self.view_split.is_markdown_live());
            en(IDM_SPLIT_TABS, !self.docs.is_empty());
            ck(IDM_SPLIT_TABS, self.view_split.is_split_editor());
            let lk = self.view_split.layout_kind();
            ck(IDM_SPLIT_OFF, !self.view_split.is_open());
            ck(IDM_SPLIT_COLUMNS, lk == Some(split::SplitLayout::Columns));
            ck(IDM_SPLIT_ROWS, lk == Some(split::SplitLayout::Rows));
            ck(IDM_SPLIT_GRID, lk == Some(split::SplitLayout::Grid));
            ck(IDM_SPLIT_BSP, lk == Some(split::SplitLayout::Bsp));
            ck(IDM_SPLIT_MAIN_STACK, lk == Some(split::SplitLayout::MainStack));
            en(IDM_SPLIT_ADD_PANE, self.view_split.pane_count() < split::MAX_PANES);
            en(IDM_SPLIT_CLOSE_PANE, self.view_split.is_open());
            en(IDM_FIND, has_text || has_table);
            en(IDM_FIND_NEXT, has_text);
            en(IDM_FIND_PREV, has_text);
            en(IDM_REPLACE, has_text);
            en(IDM_PIN, self.doc().path.is_some());
            // One item: Pin, or Unpin when the active file is pinned.
            let tr = crate::i18n::tr();
            let pin_label = i18n::menu_text(if self.active_pinned() { tr.file_unpin } else { tr.file_pin });
            let mut mii: MENUITEMINFOW = std::mem::zeroed();
            mii.cbSize = std::mem::size_of::<MENUITEMINFOW>() as u32;
            mii.fMask = MIIM_STRING;
            mii.dwTypeData = pin_label.as_ptr() as *mut u16;
            SetMenuItemInfoW(menu, IDM_PIN as u32, 0, &mii);
            ck(IDM_WRAP, self.settings.wrap);
            ck(IDM_RTL, self.settings.rtl);
            // None of these shows over right-to-left text (`App::layers`).
            for id in [IDM_SYNTAX, IDM_SHOW_WHITESPACE, IDM_SHOW_ARROWS, IDM_AUTO_COMPLETE] {
                en(id, self.layers());
            }
            ck(IDM_SYNTAX, self.settings.syntax);
            ck(IDM_SHOW_WHITESPACE, self.settings.show_whitespace);
            ck(IDM_SHOW_ARROWS, self.settings.show_arrows);
            ck(IDM_AUTO_COMPLETE, self.settings.auto_complete);
            ck(IDM_TRIM_ON_SAVE, self.settings.trim_on_save);
            en(IDM_FOLLOW_TAIL, self.doc().path.is_some());
            ck(IDM_FOLLOW_TAIL, self.doc().follow_tail);
            ck(IDM_LINE_NUMBERS, self.settings.line_numbers);
            en(IDM_OUTLINE, editing);
            ck(IDM_STATUS_BAR, self.settings.status_bar);
            ck(IDM_DARK, self.settings.dark);
            ck(IDM_BACKDROP_NONE, self.settings.backdrop == settings::Backdrop::None);
            ck(IDM_BACKDROP_MICA, self.settings.backdrop == settings::Backdrop::Mica);
            ck(IDM_BACKDROP_ACRYLIC, self.settings.backdrop == settings::Backdrop::Acrylic);
            ck(IDM_OPACITY_100, self.settings.opacity == 100);
            ck(IDM_OPACITY_95, self.settings.opacity == 95);
            ck(IDM_OPACITY_90, self.settings.opacity == 90);
            ck(IDM_OPACITY_85, self.settings.opacity == 85);
            ck(IDM_OPACITY_80, self.settings.opacity == 80);
            ck(IDM_OPACITY_70, self.settings.opacity == 70);
            ck(IDM_LANG_AUTO, self.settings.language == i18n::LangPref::Auto);
            for (id, (pref, _)) in IDM_LANG.into_iter().zip(i18n::CHOICES) {
                ck(id, self.settings.language == pref);
            }
            ck(IDM_AUTO_UPDATES, self.settings.check_updates);
            ck(IDM_AUTO_FORMAT_JSON, self.settings.format_json);
            ck(IDM_OPEN_IN_EXISTING, self.settings.open_in_existing_window);
            ck(IDM_AUTOSAVE, self.settings.autosave);
            ck(IDM_SMOOTH_SCROLL, self.settings.smooth_scroll);
            ck(IDM_TAB_WIDTH_2, self.settings.tab_width == 2);
            ck(IDM_TAB_WIDTH_4, self.settings.tab_width == 4);
            ck(IDM_TAB_WIDTH_8, self.settings.tab_width == 8);
            ck(IDM_TOOLBAR_PIN, self.settings.show_pin_btn);
            ck(IDM_TOOLBAR_AUTO_COMPLETE, self.settings.show_auto_complete_btn);
            ck(IDM_TOOLBAR_COMMAND_SEARCH, self.settings.show_command_search_btn);
            ck(IDM_TOOLBAR_WORD_WRAP, self.settings.show_word_wrap_btn);
            ck(IDM_TOOLBAR_LINE_NUMBERS, self.settings.show_line_numbers_btn);
            ck(IDM_TOOLBAR_SPLIT, self.settings.show_split_btn);
            ck(IDM_TOOLBAR_FOLDER_PANE, self.settings.show_pane_btn);
            ck(IDM_TOOLBAR_PREVIEW, self.settings.show_preview_btn);
            ck(IDM_MODAL_OFF, self.settings.modal_mode == settings::ModalMode::Off);
            ck(IDM_MODAL_VIM, self.settings.modal_mode == settings::ModalMode::Vim);
            ck(IDM_MODAL_HELIX, self.settings.modal_mode == settings::ModalMode::Helix);
            ck(IDM_FOLDER_PANE, self.pane_on());
            en(IDM_REVEAL_FILE, self.doc().path.is_some());
        }
    }

    fn command(&mut self, id: u16) {
        if self.focus_in_tree() {
            // Accelerators typed in the folder pane: F5 refreshes it, Ctrl+A selects
            // the name being renamed. Neither reaches the hidden editor.
            match id {
                IDM_TIME_DATE => return self.refresh_pane(),
                // In the rename box, Ctrl+Z is its own undo; the hidden editor gets nothing.
                IDM_UNDO => {
                    let f = unsafe { GetFocus() };
                    if !self.explorer.is_tree(f) {
                        unsafe { SendMessageW(f, WM_UNDO, 0, 0) };
                    }
                    return;
                }
                IDM_REDO | IDM_DUPLICATE | IDM_FORMAT_JSON => return,
                IDM_SELECT_ALL => {
                    let f = unsafe { GetFocus() };
                    if !self.explorer.is_tree(f) {
                        unsafe { SendMessageW(f, EM_SETSEL, 0, -1) };
                    }
                    return;
                }
                _ => {}
            }
        }
        if (explorer::CMD_FIRST..=explorer::CMD_LAST).contains(&id) {
            return self.tree_command(id);
        }
        if image_view::is_editable(self.image_view()) {
            use image_view::EditCmd;
            let cmd = match id {
                IDM_UNDO => Some(EditCmd::Undo),
                IDM_REDO => Some(EditCmd::Redo),
                IDM_SELECT_ALL => Some(EditCmd::SelectAll),
                IDM_CUT => Some(EditCmd::Cut),
                IDM_COPY => Some(EditCmd::Copy),
                IDM_PASTE => Some(EditCmd::Paste),
                IDM_DELETE => Some(EditCmd::Delete),
                _ => None,
            };
            if let Some(cmd) = cmd {
                image_view::command(self.image_view(), cmd);
                self.update_title();
                self.invalidate_chrome();
                self.update_status();
                return;
            }
        }
        const EDITING_ONLY: [u16; 26] = [
            IDM_UNDO, IDM_REDO, IDM_DUPLICATE, IDM_FORMAT_JSON,
            IDM_LINE_REMOVE_EMPTY, IDM_LINE_REMOVE_BLANK, IDM_LINE_REMOVE_DUPES,
            IDM_LINE_SORT_ASC, IDM_LINE_SORT_DESC, IDM_LINE_TRIM_TRAILING,
            IDM_BOOKMARK_TOGGLE, IDM_BOOKMARK_NEXT, IDM_BOOKMARK_PREV, IDM_BOOKMARK_CLEAR,
            IDM_BOOKMARK_DELETE_LINES, IDM_BOOKMARK_REMOVE_UNBOOKMARKED,
            IDM_CUT, IDM_PASTE, IDM_DELETE, IDM_FIND, IDM_FIND_NEXT, IDM_FIND_PREV,
            IDM_REPLACE, IDM_GOTO, IDM_TIME_DATE, IDM_OUTLINE,
        ];
        if self.preview_covers() && EDITING_ONLY.contains(&id) {
            return; // an accelerator: the menu items are greyed out
        }
        // The same behind a table or a gate: a change to the hidden text would be saved unseen.
        if (!self.table_view().is_null() || !self.gate().is_null()) && EDITING_ONLY.contains(&id) && id != IDM_FIND {
            return;
        }
        let pane = self.pane_edit();
        if pane != self.edit() && (EDITING_ONLY.contains(&id) || matches!(id, IDM_COPY | IDM_SELECT_ALL | IDM_CONVERT_TO_SPACES | IDM_CONVERT_TO_TABS | IDM_EOL_CRLF | IDM_EOL_LF | IDM_EOL_CR)) {
            return self.on_pane(pane, |a| a.command(id));
        }
        let e = self.view();
        unsafe {
            match id {
                IDM_NEW => self.new_tab(),
                IDM_NEW_WINDOW => {
                    self.store_settings(); // the new window starts with them
                    if let Ok(exe) = std::env::current_exe() {
                        let _ = std::process::Command::new(exe).arg("--new-window").spawn();
                    }
                }
                IDM_OPEN => self.open(),
                IDM_SAVE => {
                    self.save();
                }
                IDM_SAVE_AS => {
                    self.save_as();
                }
                IDM_SAVE_ALL => self.save_all(),
                IDM_PAGE_SETUP => {
                    print::set_page(&self.settings.page);
                    if let Some(m) = print::page_setup(self.hwnd, self.settings.margins) {
                        self.settings.margins = m;
                        self.settings.page = print::page().unwrap_or_default();
                    }
                }
                IDM_PRINT => self.print(true),
                IDM_CLOSE_TAB => {
                    self.close_tab(self.cur);
                }
                IDM_REOPEN_TAB => self.reopen_closed_tab(),
                IDM_CLOSE_WINDOW | IDM_EXIT => {
                    PostMessageW(self.hwnd, WM_CLOSE, 0, 0);
                }
                IDM_NEXT_TAB => self.cycle_tab(true),
                IDM_PREV_TAB => self.cycle_tab(false),
                IDM_UNDO => {
                    if !self.pdf_view().is_null() {
                        pdf_view::undo(self.pdf_view());
                        self.invalidate_chrome();
                        self.update_status();
                    } else {
                        self.undo(false);
                    }
                }
                IDM_REDO => {
                    if !self.pdf_view().is_null() {
                        pdf_view::redo(self.pdf_view());
                        self.invalidate_chrome();
                        self.update_status();
                    } else {
                        self.undo(true);
                    }
                }
                IDM_DUPLICATE => {
                    let (s, end) = self.sel();
                    let t = &self.doc().shadow;
                    let ed = lines::duplicate(t, s.min(t.len()), end.min(t.len()));
                    self.apply_edit(ed);
                }
                IDM_FORMAT_JSON => self.format_json(),
                IDM_LINE_REMOVE_EMPTY => {
                    if let Some(ed) = lines::remove_empty_lines(&self.doc().shadow, self.sel()) {
                        self.apply_edit_preserving_scroll(ed);
                    }
                }
                IDM_LINE_REMOVE_BLANK => {
                    if let Some(ed) = lines::remove_blank_lines(&self.doc().shadow, self.sel()) {
                        self.apply_edit_preserving_scroll(ed);
                    }
                }
                IDM_LINE_REMOVE_DUPES => {
                    if let Some(ed) = lines::remove_duplicate_lines(&self.doc().shadow, self.sel()) {
                        self.apply_edit_preserving_scroll(ed);
                    }
                }
                IDM_LINE_SORT_ASC => {
                    if let Some(ed) = lines::sort_lines(&self.doc().shadow, false, self.sel()) {
                        self.apply_edit_preserving_scroll(ed);
                    }
                }
                IDM_LINE_SORT_DESC => {
                    if let Some(ed) = lines::sort_lines(&self.doc().shadow, true, self.sel()) {
                        self.apply_edit_preserving_scroll(ed);
                    }
                }
                IDM_LINE_TRIM_TRAILING => {
                    if let Some(ed) = lines::trim_trailing_whitespace(&self.doc().shadow, self.sel()) {
                        self.apply_edit_preserving_scroll(ed);
                    }
                }
                status::EOL_CLICKED => self.show_eol_menu(),
                status::INDENT_CLICKED => self.show_indent_menu(),
                IDM_TAB_WIDTH_2 => self.set_tab_width(2),
                IDM_TAB_WIDTH_4 => self.set_tab_width(4),
                IDM_TAB_WIDTH_8 => self.set_tab_width(8),
                IDM_INDENT_SPACES | IDM_INDENT_TABS => self.set_indent_mode(id == IDM_INDENT_SPACES),
                IDM_CONVERT_TO_SPACES | IDM_CONVERT_TO_TABS => self.convert_indentation(id == IDM_CONVERT_TO_TABS),
                status::ENCODING_CLICKED => self.show_encoding_menu(),
                status::POS_CLICKED => {
                    if !self.pdf_view().is_null() {
                        self.pdf_goto();
                    }
                }
                status::ZOOM_CLICKED => {
                    if !self.pdf_view().is_null() {
                        pdf_view::zoom_toggle_fit(self.pdf_view());
                    } else if !self.image_view().is_null() {
                        image_view::zoom_fit_toggle(self.image_view());
                    }
                }
                IDM_NEW_IMAGE => self.new_image(),
                IDM_NEW_IMAGE_CLIPBOARD => self.new_image_from_clipboard(),
                IDM_REVEAL_EXPLORER => match self.doc().path.clone() {
                    Some(p) => explorer::reveal_in_explorer(std::path::Path::new(&p)),
                    None => self.set_message(crate::i18n::tr().msg_save_first_to_reveal),
                },
                IDM_PROPERTIES => self.show_properties(),
                IDM_PASTE_LAYER | IDM_CLEAR_CANVAS => {
                    let iv = self.image_view();
                    if image_view::is_editable(iv) {
                        if id == IDM_PASTE_LAYER {
                            image_view::paste_as_layer(iv);
                        } else {
                            image_view::clear_canvas(iv);
                        }
                        self.update_title();
                        self.invalidate_chrome();
                        self.update_status();
                    }
                }
                IDM_FIT_WINDOW => {
                    if !self.pdf_view().is_null() {
                        pdf_view::zoom_fit_width(self.pdf_view());
                    } else if !self.image_view().is_null() {
                        image_view::zoom_fit(self.image_view());
                    }
                }
                IDM_LAYERS_PANEL => image_view::toggle_layers(self.image_view()),
                IDM_EOL_CRLF => self.convert_active_eol(EC_ENDOFLINE_CRLF, &[13, 10]),
                IDM_EOL_LF => self.convert_active_eol(EC_ENDOFLINE_LF, &[10]),
                IDM_EOL_CR => self.convert_active_eol(EC_ENDOFLINE_CR, &[13]),
                IDM_ENC_UTF8 => self.set_active_encoding(Encoding::Utf8),
                IDM_ENC_UTF8_BOM => self.set_active_encoding(Encoding::Utf8Bom),
                IDM_ENC_UTF16_LE => self.set_active_encoding(Encoding::Utf16Le),
                IDM_ENC_UTF16_BE => self.set_active_encoding(Encoding::Utf16Be),
                IDM_ENC_ANSI => self.set_active_encoding(Encoding::Ansi),
                IDM_CUT => {
                    SendMessageW(e, WM_CUT, 0, 0);
                }
                IDM_COPY => {
                    if !self.table_view().is_null() {
                        table_view::copy_selected_row(self.table_view());
                    } else {
                        SendMessageW(e, WM_COPY, 0, 0);
                    }
                }
                IDM_PASTE => {
                    SendMessageW(e, WM_PASTE, 0, 0);
                }
                IDM_DELETE => {
                    SendMessageW(e, WM_CLEAR, 0, 0);
                }
                IDM_FIND => {
                    if !self.table_view().is_null() {
                        table_view::open_filter(self.table_view());
                    } else {
                        self.open_find(false);
                    }
                }
                IDM_FIND_IN_FILES => self.find_in_files(),
                IDM_REPLACE => self.open_find(true),
                IDM_FIND_NEXT => {
                    self.find_next(true);
                }
                IDM_FIND_PREV => {
                    self.find_next(false);
                }
                IDM_GOTO => {
                    if !self.pdf_view().is_null() {
                        self.pdf_goto();
                    } else {
                        self.goto();
                    }
                }
                IDM_SELECT_ALL => {
                    SendMessageW(e, EM_SETSEL, 0, -1);
                }
                IDM_TIME_DATE => self.replace_sel(&text::timestamp(false)),
                IDM_WRAP => self.toggle_wrap(),
                IDM_RTL => self.toggle_rtl(),
                IDM_SYNTAX => {
                    self.settings.syntax = !self.settings.syntax;
                    InvalidateRect(self.edit(), std::ptr::null(), 0);
                }
                IDM_SHOW_WHITESPACE => {
                    self.settings.show_whitespace = !self.settings.show_whitespace;
                    self.invalidate_editors();
                }
                IDM_AUTO_COMPLETE => self.toggle_auto_complete(),
                IDM_SHOW_ARROWS => {
                    self.settings.show_arrows = !self.settings.show_arrows;
                    self.invalidate_editors();
                }
                IDM_TRIM_ON_SAVE => self.settings.trim_on_save = !self.settings.trim_on_save,
                IDM_FOLLOW_TAIL => self.toggle_follow_tail(),
                IDM_FONT => self.choose_font(),
                IDM_ZOOM_IN => {
                    if !self.pdf_view().is_null() {
                        pdf_view::zoom_in(self.pdf_view());
                    } else if !self.image_view().is_null() {
                        image_view::zoom_in(self.image_view());
                    } else {
                        self.set_zoom(self.doc().zoom + 10);
                    }
                }
                IDM_ZOOM_OUT => {
                    if !self.pdf_view().is_null() {
                        pdf_view::zoom_out(self.pdf_view());
                    } else if !self.image_view().is_null() {
                        image_view::zoom_out(self.image_view());
                    } else {
                        self.set_zoom(self.doc().zoom - 10);
                    }
                }
                IDM_ZOOM_RESET => {
                    if !self.pdf_view().is_null() {
                        pdf_view::zoom_actual(self.pdf_view());
                    } else if !self.image_view().is_null() {
                        image_view::zoom_actual(self.image_view());
                    } else {
                        self.set_zoom(100);
                    }
                }
                IDM_LINE_NUMBERS => {
                    self.settings.line_numbers = !self.settings.line_numbers;
                    self.layout();
                    self.invalidate_chrome();
                }
                IDM_STATUS_BAR => {
                    self.settings.status_bar = !self.settings.status_bar;
                    self.layout();
                    if self.settings.backdrop != settings::Backdrop::None {
                        self.apply_backdrop();
                    }
                    self.update_status();
                }
                IDM_DARK => self.toggle_dark(),
                IDM_BACKDROP_NONE => {
                    self.settings.backdrop = settings::Backdrop::None;
                    self.apply_backdrop();
                    self.invalidate_chrome();
                }
                IDM_BACKDROP_MICA => {
                    self.settings.backdrop = settings::Backdrop::Mica;
                    self.apply_backdrop();
                    self.invalidate_chrome();
                }
                IDM_BACKDROP_ACRYLIC => {
                    self.settings.backdrop = settings::Backdrop::Acrylic;
                    self.apply_backdrop();
                    self.invalidate_chrome();
                }
                IDM_OPACITY_100 | IDM_OPACITY_95 | IDM_OPACITY_90 | IDM_OPACITY_85 | IDM_OPACITY_80 | IDM_OPACITY_70 => {
                    let pct = match id {
                        IDM_OPACITY_95 => 95,
                        IDM_OPACITY_90 => 90,
                        IDM_OPACITY_85 => 85,
                        IDM_OPACITY_80 => 80,
                        IDM_OPACITY_70 => 70,
                        _ => 100,
                    };
                    self.settings.opacity = settings::clamp_opacity(pct);
                    theme::apply_opacity(self.hwnd, self.settings.opacity);
                }
                IDM_OPACITY_DIALOG => {
                    let prev = self.settings.opacity;
                    let hwnd = self.hwnd;
                    if let Some(pct) = dialogs::opacity_slider(hwnd, prev, &|v| theme::apply_opacity(hwnd, v)) {
                        self.settings.opacity = settings::clamp_opacity(pct);
                        theme::apply_opacity(hwnd, self.settings.opacity);
                    } else {
                        theme::apply_opacity(hwnd, prev);
                    }
                }
                id if id == IDM_LANG_AUTO || IDM_LANG.contains(&id) => {
                    let pref = IDM_LANG.iter().position(|&l| l == id).map_or(i18n::LangPref::Auto, |i| i18n::CHOICES[i].0);
                    self.settings.language = pref;
                    i18n::set_language(pref);
                    for m in self.menus {
                        if !m.is_null() {
                            DestroyMenu(m);
                        }
                    }
                    let (menus, recent_menu) = build_menus();
                    self.menus = menus;
                    self.recent_menu = recent_menu;
                    self.sync_update_menu_dot();
                    // The font follows the language, so the text is measured again.
                    self.set_ui_fonts();
                    self.explorer.apply_strings();
                    self.layout();
                    self.update_title();
                    self.update_status();
                    self.invalidate_chrome();
                }
                IDM_ABOUT => dialogs::about(self.hwnd),
                IDM_CHECK_UPDATES | status::MESSAGE_CLICKED => {
                    self.set_message(crate::i18n::tr().msg_checking_updates);
                    update::check_async(self.hwnd, true);
                }
                IDM_AUTO_UPDATES => self.settings.check_updates = !self.settings.check_updates,
                IDM_AUTO_FORMAT_JSON => self.settings.format_json = !self.settings.format_json,
                IDM_OPEN_IN_EXISTING => self.settings.open_in_existing_window = !self.settings.open_in_existing_window,
                IDM_AUTOSAVE => {
                    self.settings.autosave = !self.settings.autosave;
                    if self.settings.autosave {
                        self.session_dirty = true;
                        self.flush_session();
                    } else {
                        KillTimer(self.hwnd, AUTOSAVE_TIMER);
                        self.clear_own_session();
                    }
                }
                IDM_TOOLBAR_PIN | IDM_TOOLBAR_AUTO_COMPLETE | IDM_TOOLBAR_COMMAND_SEARCH | IDM_TOOLBAR_WORD_WRAP | IDM_TOOLBAR_LINE_NUMBERS | IDM_TOOLBAR_SPLIT | IDM_TOOLBAR_FOLDER_PANE | IDM_TOOLBAR_PREVIEW => {
                    let s = &mut self.settings;
                    let flag = match id {
                        IDM_TOOLBAR_PIN => &mut s.show_pin_btn,
                        IDM_TOOLBAR_AUTO_COMPLETE => &mut s.show_auto_complete_btn,
                        IDM_TOOLBAR_COMMAND_SEARCH => &mut s.show_command_search_btn,
                        IDM_TOOLBAR_WORD_WRAP => &mut s.show_word_wrap_btn,
                        IDM_TOOLBAR_FOLDER_PANE => &mut s.show_pane_btn,
                        IDM_TOOLBAR_PREVIEW => &mut s.show_preview_btn,
                        IDM_TOOLBAR_LINE_NUMBERS => &mut s.show_line_numbers_btn,
                        _ => &mut s.show_split_btn,
                    };
                    *flag = !*flag;
                    if self.chrome.hover != Hit::Nothing {
                        self.set_hover(Hit::Nothing);
                    }
                    self.invalidate_chrome();
                }
                IDM_SMOOTH_SCROLL => {
                    self.settings.smooth_scroll = !self.settings.smooth_scroll;
                    if !self.settings.smooth_scroll {
                        self.cancel_smooth_scroll();
                    }
                }
                IDM_MODAL_OFF => {
                    self.settings.modal_mode = settings::ModalMode::Off;
                    self.vim.reset_to_normal();
                    self.update_status();
                }
                IDM_MODAL_VIM => {
                    self.settings.modal_mode = settings::ModalMode::Vim;
                    self.vim.set_preset(vim::Preset::Vim);
                    self.update_status();
                }
                IDM_MODAL_HELIX => {
                    self.settings.modal_mode = settings::ModalMode::Helix;
                    self.vim.set_preset(vim::Preset::Helix);
                    self.update_status();
                }
                IDM_IMPORT_PINS => {
                    self.set_message(crate::i18n::tr().msg_importing_pins);
                    jumplist::run_async(self.hwnd, jumplist::IMPORT, vec!["/ImportNotepadPins".into()]);
                }
                IDM_PIN => self.toggle_pin(),
                IDM_CLEAR_RECENT => settings::set_recent(&[]),
                // By design: it works on any tab, not only .md, and
                // Save As to a .txt name keeps the preview on. Print prints the text, as Notepad does.
                IDM_PREVIEW => {
                    if self.doc().image_kind.is_some() {
                        self.toggle_image_view();
                    } else if self.doc().kind == DocKind::Csv {
                        self.toggle_table_view();
                    } else if matches!(self.doc().kind, DocKind::Pdf | DocKind::Spreadsheet | DocKind::Zip | DocKind::Docx) {
                        // Read-only native document viewers stay in their formatted view.
                    } else if self.view_split.is_markdown_live() {
                        self.view_split.close();
                        self.set_preview(false);
                        self.drop_live_previews();
                    } else {
                        self.set_preview(self.preview().is_null());
                    }
                }
                IDM_SPLIT_MARKDOWN => self.toggle_markdown_live_split(),
                IDM_SPLIT_TABS => self.toggle_tab_split(),
                IDM_SPLIT_OFF => self.turn_off_split(),
                IDM_SPLIT_COLUMNS => self.set_split_layout(split::SplitLayout::Columns),
                IDM_SPLIT_ROWS => self.set_split_layout(split::SplitLayout::Rows),
                IDM_SPLIT_GRID => self.set_split_layout(split::SplitLayout::Grid),
                IDM_SPLIT_BSP => self.set_split_layout(split::SplitLayout::Bsp),
                IDM_SPLIT_MAIN_STACK => self.set_split_layout(split::SplitLayout::MainStack),
                IDM_SPLIT_ADD_PANE => self.add_split_pane(),
                IDM_SPLIT_CLOSE_PANE => self.close_split_pane(),
                IDM_FILE_ASSOC => {
                    if assoc::show_dialog(self.hwnd) {
                        self.refresh_default_btn();
                    }
                }
                IDM_SET_DEFAULT => assoc::open_default_apps(),
                IDM_OPEN_FOLDER => self.open_folder(),
                IDM_QUICK_OPEN => self.quick_open(""),
                IDM_COMMAND_SEARCH => self.quick_open(">"),
                IDM_BOOKMARK_TOGGLE => self.toggle_bookmark(),
                IDM_BOOKMARK_NEXT => self.jump_bookmark(true),
                IDM_BOOKMARK_PREV => self.jump_bookmark(false),
                IDM_BOOKMARK_CLEAR => self.clear_bookmarks(),
                IDM_BOOKMARK_DELETE_LINES => self.filter_bookmarked_lines(false),
                IDM_BOOKMARK_REMOVE_UNBOOKMARKED => self.filter_bookmarked_lines(true),
                IDM_OUTLINE => self.show_outline(),
                IDM_FOLDER_PANE => {
                    self.show_pane(!self.pane_on());
                }
                IDM_FOLDER_PANE_KEY => self.folder_pane_key(),
                IDM_REVEAL_FILE => self.reveal_active_file(),
                _ if (IDM_RECENT..IDM_RECENT + settings::RECENT_MAX as u16).contains(&id) => self.open_recent((id - IDM_RECENT) as usize),
                _ if (IDM_RECENT_PIN..IDM_RECENT_PIN + settings::RECENT_MAX as u16).contains(&id) => {
                    self.pin_recent((id - IDM_RECENT_PIN) as usize)
                }
                _ => {}
            }
        }
    }

    fn toggle_bookmark(&mut self) {
        let e = self.active_edit();
        if e.is_null() {
            return;
        }
        let (sel_start, _) = self.sel();
        let file_line = unsafe { SendMessageW(e, EM_FILELINEFROMCHAR, sel_start, 0) }.max(0) as usize;
        self.doc_mut().bookmarks.toggle(file_line);
        self.schedule_autosave();
        self.gutter.invalidate();
    }

    fn jump_bookmark(&mut self, forward: bool) {
        let e = self.active_edit();
        if e.is_null() {
            return;
        }
        let (sel_start, _) = self.sel();
        let cur = unsafe { SendMessageW(e, EM_FILELINEFROMCHAR, sel_start, 0) }.max(0) as usize;
        let target = if forward {
            self.doc().bookmarks.next(cur)
        } else {
            self.doc().bookmarks.prev(cur)
        };
        let Some(line) = target else {
            self.set_message(crate::i18n::tr().msg_no_bookmarks);
            return;
        };
        unsafe {
            let idx = SendMessageW(e, EM_FILELINEINDEX, line, 0).max(0) as usize;
            SetFocus(e);
            SendMessageW(e, EM_SETSEL, idx, idx as isize);
            SendMessageW(e, EM_SCROLLCARET, 0, 0);
        }
        self.update_status();
        self.update_brackets();
        self.gutter.invalidate();
    }

    fn clear_bookmarks(&mut self) {
        self.doc_mut().bookmarks.clear();
        self.schedule_autosave();
        self.gutter.invalidate();
    }

    fn filter_bookmarked_lines(&mut self, keep_bookmarked: bool) {
        if self.doc().bookmarks.is_empty() {
            self.set_message(crate::i18n::tr().msg_no_bookmarks);
            return;
        }
        let res = bookmarks::filter_lines(&self.doc().shadow, &self.doc().bookmarks, keep_bookmarked);
        if let Some((ed, kept_count)) = res {
            // Snapshot the bookmarks now: apply_edit's capture adjusts them
            // for the text change, and the filter then sets the after set.
            // The undo step carries both, so Undo restores this set and
            // Redo the after set (see undo()).
            let bm_before = self.doc().bookmarks.line_numbers();
            self.apply_edit(ed);
            let after_bm = bookmarks::Bookmarks::after_filter(keep_bookmarked, kept_count);
            let bm_after = after_bm.line_numbers();
            self.doc_mut().bookmarks = after_bm;
            undo::tag_undo_top(&mut self.doc_mut().hist, bm_before, bm_after);
            self.update_status();
            self.update_brackets();
            self.gutter.invalidate();
        }
    }

    fn show_outline(&mut self) {
        let e = self.active_edit();
        if e.is_null() {
            return;
        }
        let text = dialogs::get_text(e);
        let mode = outline::OutlineMode::from_path(self.doc().path.as_deref());
        let headings = outline::extract_headings(&text, mode);
        if headings.is_empty() {
            self.set_message(crate::i18n::tr().msg_no_headings);
            return;
        }
        if let Some(line) = outline::show(self.hwnd, &headings) {
            unsafe {
                let idx = SendMessageW(e, EM_FILELINEINDEX, line.saturating_sub(1), 0).max(0) as usize;
                SetFocus(e);
                SendMessageW(e, EM_SETSEL, idx, idx as isize);
                SendMessageW(e, EM_SCROLLCARET, 0, 0);
            }
            self.update_status();
            self.update_brackets();
            self.gutter.invalidate();
        }
    }

    // ------------------------------------------------------------ mouse on the chrome

    fn track_leave(&mut self, nonclient: bool) {
        let mut t = TRACKMOUSEEVENT {
            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE | if nonclient { TME_NONCLIENT } else { 0 },
            hwndTrack: self.hwnd,
            dwHoverTime: 0,
        };
        unsafe { TrackMouseEvent(&mut t) };
    }

    fn caption_action(&self, h: Hit) {
        let cmd = match h {
            Hit::Min => SC_MINIMIZE,
            Hit::Max if unsafe { IsZoomed(self.hwnd) } != 0 => SC_RESTORE,
            Hit::Max => SC_MAXIMIZE,
            Hit::Close => SC_CLOSE,
            _ => return,
        };
        unsafe { PostMessageW(self.hwnd, WM_SYSCOMMAND, cmd as usize, 0) };
    }
}

/// 1234567 -> "1,234,567".
pub fn group(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Calls that add_to_shell_recent sent and the worker did not finish.
static SHELL_RECENT_PENDING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Tell the shell about an opened file (Recent items, the jump list's Recent
/// category). The call takes about 26 ms at the first open of a run, so one
/// worker thread makes the calls, in the order of the opens. main waits for
/// them before the process ends (wait_shell_recent).
fn add_to_shell_recent(path: &str) {
    // The shell keeps its lists in the registry and in the user's profile.
    if crate::portable::on() {
        return;
    }
    use std::sync::atomic::Ordering;
    use std::sync::mpsc::{channel, Sender};
    static WORKER: std::sync::OnceLock<Sender<String>> = std::sync::OnceLock::new();
    let tx = WORKER.get_or_init(|| {
        let (tx, rx) = channel::<String>();
        std::thread::spawn(move || unsafe {
            let com_ok = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) >= 0;
            for p in rx {
                jumplist::add_recent(&p);
                SHELL_RECENT_PENDING.fetch_sub(1, Ordering::Release);
            }
            if com_ok {
                CoUninitialize();
            }
        });
        tx
    });
    SHELL_RECENT_PENDING.fetch_add(1, Ordering::Acquire);
    if tx.send(path.to_string()).is_err() {
        SHELL_RECENT_PENDING.fetch_sub(1, Ordering::Release);
    }
}

fn seed_shell_recent(paths: Vec<String>) {
    if paths.is_empty() || crate::portable::on() {
        return;
    }
    std::thread::spawn(move || {
        jumplist::seed_recent(&paths);
    });
}

/// Before the process ends: let the worker finish its shell calls, so a file
/// opened just before the close (or by /P, which prints and exits) still reaches
/// the shell. Ceiling: gives up after 1 s, so a hung shell cannot hold the exit.
pub fn wait_shell_recent() {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(1);
    while SHELL_RECENT_PENDING.load(std::sync::atomic::Ordering::Acquire) > 0 && std::time::Instant::now() < end {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Save without ever leaving a half-written file: write the new bytes beside the
/// old file, flush them to disk, then swap them in. ReplaceFileW keeps the old
/// file's attributes, ACL and creation time. Falls back to writing in place, like
/// Notepad, only when the folder won't take the temp file at all; a failed swap
/// returns the error and leaves the old file untouched. Ceiling: the swap turns
/// a hard-linked file into a separate copy.
/// The EDIT control ends its text at the first U+0000, so a file with a NUL
/// would show only its start, and a save would cut the file there. A space
/// keeps the rest of the text and its offsets.
fn nul_to_space(text: &mut [u16]) {
    for c in text.iter_mut().filter(|c| **c == 0) {
        *c = b' ' as u16;
    }
}

/// Last-modified time and byte length on disk, used to detect external edits.
fn file_stamp(path: &str) -> Option<(std::time::SystemTime, u64)> {
    let m = std::fs::metadata(path).ok()?;
    Some((m.modified().ok()?, m.len()))
}

/// What a save to the tab's own path must do about what is on disk now,
/// decided from the stamp remembered at load/last save (`prev`) and the
/// stamp read just before writing (`now`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SaveGuard {
    /// Disk matches what the tab last loaded or saved: write.
    Unchanged,
    /// Disk changed since then: ask before overwriting.
    Changed(
        /// The file is gone (deleted or moved): there is nothing to reload.
        bool,
    ),
}

fn save_guard(prev: Option<(std::time::SystemTime, u64)>, now: Option<(std::time::SystemTime, u64)>) -> SaveGuard {
    match prev {
        // Never recognised this file on disk (Save As target, or no stamp):
        // the caller picks the path, so there is nothing to protect.
        None => SaveGuard::Unchanged,
        Some(prev) => match now {
            Some(now) if now == prev => SaveGuard::Unchanged,
            Some(_) => SaveGuard::Changed(false),
            None => SaveGuard::Changed(true),
        },
    }
}

/// The two paths name one file, also through another spelling (`..`, a short name, a link).
fn same_file(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b) || matches!((std::fs::canonicalize(a), std::fs::canonicalize(b)), (Ok(a), Ok(b)) if a == b)
}

fn write_file(path: &str, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    write_file_with(
        path,
        bytes,
        |t| std::fs::File::create(t),
        |mut f, bytes| {
            f.write_all(bytes)?;
            f.sync_all()
        },
        |target, staged| {
            let (target, staged) = (wide(target), wide(staged));
            let null = std::ptr::null();
            if unsafe { ReplaceFileW(target.as_ptr(), staged.as_ptr(), std::ptr::null(), REPLACEFILE_IGNORE_MERGE_ERRORS, null, null) } != 0 {
                Ok(())
            } else {
                Err(std::io::Error::last_os_error())
            }
        },
    )
}

/// Save through a staged copy, so a failed save leaves the old file.
/// The fallback is by cause, not by error kind:
/// - the staged copy cannot be made (any error: a name too long, a share that
///   refuses it): write the file in place, as before;
/// - the copy was made but its write or sync failed (a full disk), or the swap
///   into place failed: keep the old file and return the error. Writing in
///   place would truncate the file first and then fail the same way.
///
/// A new file has no old copy to swap over, so its staged copy is renamed into
/// place instead: even a power loss mid-save never leaves a half-written target.
fn write_file_with<F>(
    path: &str,
    bytes: &[u8],
    create: impl FnOnce(&str) -> std::io::Result<F>,
    fill: impl FnOnce(F, &[u8]) -> std::io::Result<()>,
    replace: impl FnOnce(&str, &str) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let tmp = format!("{path}.{}.tmp", std::process::id());
    if !std::path::Path::new(path).exists() {
        let f = create(&tmp)?;
        // `fill` owns the file and closes it before the rename.
        if let Err(e) = fill(f, bytes) {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
        return std::fs::rename(&tmp, path).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        });
    }
    if let Ok(f) = create(&tmp) {
        // `fill` owns the file and closes it before the replace.
        if let Err(e) = fill(f, bytes) {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
        return match replace(path, &tmp) {
            Ok(()) => Ok(()),
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                Err(e)
            }
        };
    }
    let _ = std::fs::remove_file(&tmp);
    std::fs::write(path, bytes)
}

fn get_edit_text(edit: HWND) -> Vec<u16> {
    unsafe {
        let n = GetWindowTextLengthW(edit);
        let mut buf = vec![0u16; n as usize + 1];
        let got = GetWindowTextW(edit, buf.as_mut_ptr(), n + 1);
        buf.truncate(got.max(0) as usize);
        buf
    }
}

/// Tab stops of an editor every `width` columns. EM_SETTABSTOPS takes dialog
/// units, and the edit control turns 4 of them into one average character of
/// its own font (measured on predator: 16 units gave 4 Consolas columns at
/// 15 px and at 20 px), so `width * 4` is `width` columns at any font size.
fn set_tab_stops(edit: HWND, width: usize) {
    if edit.is_null() {
        return;
    }
    let dlu = (width.clamp(1, 64) * 4) as u32;
    unsafe { SendMessageW(edit, EM_SETTABSTOPS, 1, &dlu as *const u32 as isize) };
}

/// The edit control's line break mode for an .editorconfig end_of_line.
fn eol_mode(eol: editorconfig::Eol) -> usize {
    match eol {
        editorconfig::Eol::Lf => EC_ENDOFLINE_LF,
        editorconfig::Eol::Crlf => EC_ENDOFLINE_CRLF,
        editorconfig::Eol::Cr => EC_ENDOFLINE_CR,
    }
}

/// Run `f` on the editor's own text buffer, without a copy (EM_GETHANDLE).
pub(crate) fn with_edit_text<R>(edit: HWND, f: impl FnOnce(&[u16]) -> R) -> R {
    use windows_sys::Win32::System::Memory::{LocalLock, LocalUnlock};
    const EM_GETHANDLE: u32 = 0x00BD;
    unsafe {
        let h = SendMessageW(edit, EM_GETHANDLE, 0, 0) as *mut core::ffi::c_void;
        let n = GetWindowTextLengthW(edit).max(0) as usize;
        let p = if h.is_null() { std::ptr::null() } else { LocalLock(h) as *const u16 };
        if p.is_null() {
            return f(&get_edit_text(edit));
        }
        let r = f(std::slice::from_raw_parts(p, n));
        LocalUnlock(h);
        r
    }
}

fn set_edit_text(edit: HWND, text: &[u16]) {
    let mut t = text.to_vec();
    t.push(0);
    unsafe { SetWindowTextW(edit, t.as_ptr()) };
}

fn point(lparam: LPARAM) -> (i32, i32) {
    ((lparam & 0xFFFF) as i16 as i32, ((lparam >> 16) & 0xFFFF) as i16 as i32)
}

fn pane_rect_to_win(r: split::PaneRect) -> RECT {
    RECT { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
}

fn hit_from_ht(ht: u32) -> Hit {
    match ht {
        HTMINBUTTON => Hit::Min,
        HTMAXBUTTON => Hit::Max,
        HTCLOSE => Hit::Close,
        _ => Hit::Nothing,
    }
}

/// Undocumented: the taskbar asks a window for its system menu (lParam: the place).
const WM_POPUPSYSTEMMENU: u32 = 0x0313;

/// With a backdrop the window has no WS_SYSMENU (theme::set_windows_buttons), and
/// Windows opens no system menu for it.
unsafe fn lacks_system_menu(hwnd: HWND) -> bool {
    GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_SYSMENU == 0
}

/// Open the window's own system menu at a screen point, with the items that
/// Windows would enable.
unsafe fn system_menu(hwnd: HWND, x: i32, y: i32) {
    let menu = GetSystemMenu(hwnd, 0);
    if menu.is_null() {
        return;
    }
    let (max, min) = (IsZoomed(hwnd) != 0, IsIconic(hwnd) != 0);
    for (cmd, on) in [(SC_RESTORE, max || min), (SC_MOVE, !max && !min), (SC_SIZE, !max && !min), (SC_MINIMIZE, !min), (SC_MAXIMIZE, !max)] {
        EnableMenuItem(menu, cmd, MF_BYCOMMAND | if on { MF_ENABLED } else { MF_GRAYED });
    }
    SetMenuDefaultItem(menu, SC_CLOSE, 0);
    let cmd = TrackPopupMenuEx(menu, TPM_RIGHTBUTTON | TPM_RETURNCMD, x, y, hwnd, std::ptr::null());
    if cmd != 0 {
        PostMessageW(hwnd, WM_SYSCOMMAND, cmd as usize, 0);
    }
}

/// Resize border plus padding: how far a maximized window hangs off the screen.
unsafe fn frame_thickness(hwnd: HWND) -> i32 {
    let dpi = GetDpiForWindow(hwnd);
    GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
}

/// Drop the caption: the client area starts at the window's top edge, where
/// chrome.rs paints the tab strip. Side and bottom borders stay standard.
unsafe fn frame_calcsize(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let p = &mut *(lparam as *mut NCCALCSIZE_PARAMS);
    let top = p.rgrc[0].top;
    let r = DefWindowProcW(hwnd, WM_NCCALCSIZE, wparam, lparam);
    p.rgrc[0].top = top + if IsZoomed(hwnd) != 0 { frame_thickness(hwnd) } else { 0 };
    r
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_NCCALCSIZE && wparam != 0 {
        return frame_calcsize(hwnd, wparam, lparam);
    }
    let Some(a) = try_app().filter(|a| a.hwnd == hwnd) else {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    };
    if matches!(msg, WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP | WM_MBUTTONDOWN | WM_MBUTTONUP) {
        a.relay_chrome_tip(msg, wparam, lparam);
    }
    match msg {
        WM_NCHITTEST => {
            let r = DefWindowProcW(hwnd, msg, wparam, lparam);
            if r != HTCLIENT as isize {
                return r;
            }
            let (x, y) = point(lparam);
            let mut pt = POINT { x, y };
            ScreenToClient(hwnd, &mut pt);
            if IsZoomed(hwnd) == 0 && pt.y < GetSystemMetricsForDpi(SM_CYSIZEFRAME, a.dpi) {
                return HTTOP as isize;
            }
            (match a.hit(pt.x, pt.y) {
                Hit::Min => HTMINBUTTON,
                Hit::Max => HTMAXBUTTON, // also what makes Windows 11 offer Snap Layouts
                Hit::Close => HTCLOSE,
                Hit::Caption => HTCAPTION,
                _ => HTCLIENT,
            }) as isize
        }
        // Caption buttons are ours: keep DefWindowProc from drawing classic ones.
        WM_NCMOUSEMOVE => {
            a.set_hover(hit_from_ht(wparam as u32));
            a.track_leave(true);
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_NCMOUSELEAVE => {
            if a.chrome.hover.is_caption_button() || a.chrome.pressed.is_caption_button() {
                a.chrome.pressed = Hit::Nothing;
                a.set_hover(Hit::Nothing);
                a.invalidate_chrome();
            }
            0
        }
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if hit_from_ht(wparam as u32).is_caption_button() => {
            a.chrome.pressed = hit_from_ht(wparam as u32);
            a.invalidate_chrome();
            0
        }
        WM_NCLBUTTONUP if hit_from_ht(wparam as u32).is_caption_button() => {
            let h = hit_from_ht(wparam as u32);
            if a.chrome.pressed == h {
                a.caption_action(h);
            }
            a.chrome.pressed = Hit::Nothing;
            a.invalidate_chrome();
            0
        }
        // The system menu of a window without WS_SYSMENU (theme::set_windows_buttons):
        // a right click on the title bar, and Shift + right click on the taskbar button.
        WM_NCRBUTTONDOWN if wparam == HTCAPTION as usize && lacks_system_menu(hwnd) => 0,
        WM_NCRBUTTONUP | WM_POPUPSYSTEMMENU if (msg == WM_POPUPSYSTEMMENU || wparam == HTCAPTION as usize) && lacks_system_menu(hwnd) => {
            let (x, y) = point(lparam);
            system_menu(hwnd, x, y);
            0
        }
        WM_MOUSEMOVE => {
            let (x, y) = point(lparam);
            if let Some((off, prev_w, start_w)) = a.split_drag {
                let min_px = a.s(PANE_MIN);
                let max = (a.client_width() * 2 / 5).max(min_px);
                let raw = x - off;
                let w = if raw < min_px / 2 { 0 } else { raw.clamp(min_px, max) };
                if w == prev_w {
                    return 0;
                }
                let old_split = a.splitter_rect();
                a.split_drag = Some((off, w, start_w));
                if w > 0 {
                    a.settings.folder_width = muldiv(w, 96, a.dpi as i32);
                }
                a.layout();
                a.fit_scrollbars();
                let new_split = a.splitter_rect();
                let dirty = if old_split.right > old_split.left && new_split.right > new_split.left {
                    RECT {
                        left: old_split.left.min(new_split.left),
                        top: old_split.top.min(new_split.top),
                        right: old_split.right.max(new_split.right),
                        bottom: old_split.bottom.max(new_split.bottom),
                    }
                } else if old_split.right > old_split.left {
                    old_split
                } else {
                    new_split
                };
                if dirty.right > dirty.left {
                    InvalidateRect(hwnd, &dirty, 0);
                }
                let hdr = a.pane_header_rect();
                if hdr.right > hdr.left {
                    InvalidateRect(hwnd, &hdr, 0);
                    InvalidateRect(hwnd, &a.pane_filter_rect(), 0);
                }
                UpdateWindow(hwnd);
                return 0;
            }
            if a.drag_file.is_some() {
                let t = a.drop_target_at(x, y, false);
                a.set_drop_highlight(t);
                SetCursor(LoadCursorW(std::ptr::null_mut(), if t.is_some() { IDC_HAND } else { IDC_NO }));
                return 0;
            }
            if let Some(h_idx) = a.view_split_drag {
                if let Some(mg) = a.multi_split_geo() {
                    if let Some(handle) = mg.handles.get(h_idx).copied() {
                        let old_r = pane_rect_to_win(handle.rect);
                        let ratio = split::SplitState::ratio_from_handle(
                            &handle,
                            a.s(SPLIT_W),
                            a.s(split::MIN_PANE_PX),
                            x,
                            y,
                        );
                        let prev_ratio = a.view_split.ratios.get(handle.ratio_index).copied().unwrap_or(a.view_split.ratio);
                        if (ratio - prev_ratio).abs() < f32::EPSILON {
                            return 0;
                        }
                        a.view_split.set_handle_ratio(handle.ratio_index, ratio);
                        a.layout();
                        a.fit_scrollbars();
                        let new_r = a
                            .multi_split_geo()
                            .and_then(|g| g.handles.get(h_idx).map(|nh| pane_rect_to_win(nh.rect)))
                            .unwrap_or(old_r);
                        let dirty = RECT {
                            left: old_r.left.min(new_r.left),
                            top: old_r.top.min(new_r.top),
                            right: old_r.right.max(new_r.right),
                            bottom: old_r.bottom.max(new_r.bottom),
                        };
                        if dirty.right > dirty.left && dirty.bottom > dirty.top {
                            RedrawWindow(
                                hwnd,
                                &dirty,
                                std::ptr::null_mut(),
                                RDW_INVALIDATE | RDW_UPDATENOW | RDW_ALLCHILDREN,
                            );
                        }
                    }
                }
                return 0;
            }
            let sh = a.on_splitter(x, y);
            if sh != a.split_hover {
                a.split_hover = sh;
                InvalidateRect(hwnd, &a.splitter_rect(), 0);
            }
            let vsh = a.hit_split_handle(x, y);
            if vsh != a.view_split_hover {
                a.view_split_hover = vsh;
                InvalidateRect(hwnd, &a.view_splitter_rect(), 0);
            }
            let hdr = a.pane_header_rect();
            let ph = a.chrome.pane_header_hit(&hdr, x, y);
            if ph != a.pane_hdr_hover {
                a.pane_hdr_hover = ph;
                InvalidateRect(hwnd, &hdr, 0);
            }
            let switch = a.pane_filter_rows()[0];
            let sw = a.chrome.pane_switch_hit(&switch, a.explorer.text_mode(), x, y);
            if sw != a.pane_switch_hover {
                a.pane_switch_hover = sw;
                InvalidateRect(hwnd, &switch, 0);
            }
            a.split_header_move(x, y);
            let h = a.hit(x, y);
            a.set_hover(if matches!(h, Hit::Tab(_) | Hit::TabClose(_) | Hit::NewTab | Hit::TabList | Hit::Menu(_) | Hit::Preview | Hit::AutoComplete | Hit::CommandSearch | Hit::WordWrap | Hit::LineNumbers | Hit::SplitView | Hit::Pin | Hit::DefaultApp | Hit::Pane) { h } else { Hit::Nothing });
            if !a.tracking_mouse {
                a.tracking_mouse = true;
                a.track_leave(false);
            }
            0
        }
        WM_MOUSELEAVE => {
            a.tracking_mouse = false;
            a.set_hover(Hit::Nothing);
            if a.split_hover {
                a.split_hover = false;
                InvalidateRect(hwnd, &a.splitter_rect(), 0);
            }
            if a.view_split_hover.take().is_some() {
                InvalidateRect(hwnd, &a.view_splitter_rect(), 0);
            }
            if a.pane_switch_hover.take().is_some() {
                InvalidateRect(hwnd, &a.pane_filter_rows()[0], 0);
            }
            if a.pane_hdr_hover.is_some() {
                a.pane_hdr_hover = None;
                InvalidateRect(hwnd, &a.pane_header_rect(), 0);
            }
            a.split_header_leave();
            0
        }
        WM_LBUTTONDBLCLK => {
            let (x, y) = point(lparam);
            if a.on_splitter(x, y) {
                a.settings.folder_width = Settings::default().folder_width;
                a.relayout();
                return 0;
            }
            if let Some(h_idx) = a.hit_split_handle(x, y) {
                if let Some(mg) = a.multi_split_geo() {
                    if let Some(handle) = mg.handles.get(h_idx) {
                        a.view_split.reset_handle_ratio(handle.ratio_index);
                        a.layout();
                        a.fit_scrollbars();
                    }
                }
                return 0;
            }
            0
        }
        WM_LBUTTONDOWN => {
            let (x, y) = point(lparam);
            if let Some(h_idx) = a.hit_split_handle(x, y) {
                a.view_split_drag = Some(h_idx);
                InvalidateRect(hwnd, &a.view_splitter_rect(), 0);
                SetCapture(hwnd);
                return 0;
            }
            if a.on_splitter(x, y) {
                let pw = a.pane_width();
                a.split_drag = Some((x - pw, pw, a.settings.folder_width));
                InvalidateRect(hwnd, &a.splitter_rect(), 0);
                SetCapture(hwnd);
                return 0;
            }
            if a.pane_filter_down(x, y) {
                return 0;
            }
            let hdr = a.pane_header_rect();
            if let Some(btn) = a.chrome.pane_header_hit(&hdr, x, y) {
                a.pane_hdr_pressed = Some(btn);
                InvalidateRect(hwnd, &hdr, 0);
                SetCapture(hwnd);
                return 0;
            }
            if a.split_header_down(x, y) {
                return 0;
            }
            match a.hit(x, y) {
                Hit::Tab(i) => {
                    a.switch_to(i);
                    a.maybe_drag_tab(i, x, y);
                }
                h @ (Hit::TabClose(_) | Hit::NewTab | Hit::Preview | Hit::AutoComplete | Hit::CommandSearch | Hit::WordWrap | Hit::LineNumbers | Hit::SplitView | Hit::Pin | Hit::DefaultApp | Hit::Pane) => {
                    a.chrome.pressed = h;
                    a.invalidate_chrome();
                    SetCapture(hwnd);
                }
                Hit::TabList => a.track_tab_list_menu(),
                Hit::Menu(i) => a.track_menu(i, false),
                _ => {}
            }
            0
        }
        WM_LBUTTONUP => {
            let (x, y) = point(lparam);
            if let Some((_, cur_w, start_w)) = a.split_drag.take() {
                ReleaseCapture();
                if cur_w == 0 {
                    a.settings.folder_width = start_w;
                    a.show_pane(false);
                } else {
                    a.settings.folder_width = muldiv(cur_w, 96, a.dpi as i32);
                    InvalidateRect(hwnd, &a.splitter_rect(), 0);
                }
                return 0;
            }
            if a.split_header_up(x, y) {
                return 0;
            }
            if a.drag_file.is_some() {
                a.end_file_drag(x, y);
                return 0;
            }
            if let Some(pressed) = a.pane_hdr_pressed.take() {
                if GetCapture() == hwnd {
                    ReleaseCapture();
                }
                let hdr = a.pane_header_rect();
                InvalidateRect(hwnd, &hdr, 0);
                if a.chrome.pane_header_hit(&hdr, x, y) == Some(pressed) {
                    match pressed {
                        chrome::PaneHeaderBtn::NewFile => {
                            if let Some(dir) = a.pane_create_dir() {
                                a.create_new_in(&dir, false);
                            }
                        }
                        chrome::PaneHeaderBtn::NewFolder => {
                            if let Some(dir) = a.pane_create_dir() {
                                a.create_new_in(&dir, true);
                            }
                        }
                        chrome::PaneHeaderBtn::CollapseAll => a.explorer.collapse_all(),
                        chrome::PaneHeaderBtn::More => {
                            let r = a.chrome.pane_header_buttons(&hdr)[3].1;
                            let mut pt = POINT { x: r.left, y: r.bottom };
                            ClientToScreen(hwnd, &mut pt);
                            let c = a.explorer.root_menu(pt.x, pt.y, a.settings.show_hidden);
                            if c != 0 {
                                a.tree_command(c);
                            }
                        }
                    }
                }
                return 0;
            }
            if a.view_split_drag.take().is_some() {
                if GetCapture() == hwnd {
                    ReleaseCapture();
                }
                InvalidateRect(hwnd, &a.view_splitter_rect(), 0);
                if a.view_split.is_markdown_live() && !a.preview().is_null() {
                    a.render_preview(a.cur);
                }
                return 0;
            }
            if GetCapture() == hwnd {
                ReleaseCapture();
            }
            let pressed = std::mem::replace(&mut a.chrome.pressed, Hit::Nothing);
            if a.hit(x, y) == pressed {
                match pressed {
                    Hit::TabClose(i) => {
                        a.close_tab(i);
                    }
                    Hit::NewTab => a.new_tab(),
                    Hit::Preview => a.command(IDM_PREVIEW),
                    Hit::AutoComplete => a.command(IDM_AUTO_COMPLETE),
                    Hit::CommandSearch => a.command(IDM_COMMAND_SEARCH),
                    Hit::WordWrap => a.command(IDM_WRAP),
                    Hit::LineNumbers => a.command(IDM_LINE_NUMBERS),
                    Hit::SplitView => a.show_split_menu(),
                    Hit::Pin => a.command(IDM_PIN),
                        Hit::DefaultApp => a.command(IDM_SET_DEFAULT),
                    Hit::Pane => a.command(IDM_FOLDER_PANE),
                    _ => {}
                }
            }
            a.invalidate_chrome();
            0
        }
        // The tabs are client area; the empty strip is HTCAPTION and keeps the
        // system menu. Not while a left press holds the capture.
        WM_RBUTTONUP if GetCapture() != hwnd => {
            let (x, y) = point(lparam);
            if let Hit::Tab(i) | Hit::TabClose(i) = a.hit(x, y) {
                a.show_tab_menu(i, x, y);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MBUTTONUP => {
            let (x, y) = point(lparam);
            if a.split_header_middle(x, y) {
                return 0;
            }
            if let Hit::Tab(i) | Hit::TabClose(i) = a.hit(x, y) {
                a.close_tab(i);
            }
            0
        }
        WM_SYSCOMMAND if (wparam & 0xFFF0) as u32 == SC_KEYMENU => {
            // Alt+letter / F10 with no real menu bar: open ours. Alt+Space stays the system menu.
            let key = char::from_u32(lparam as u32).map(|c| c.to_ascii_uppercase());
            if key == Some(' ') {
                if !lacks_system_menu(hwnd) {
                    return DefWindowProcW(hwnd, msg, wparam, lparam);
                }
                let mut pt = POINT { x: 0, y: a.chrome_layout().new_tab.bottom };
                ClientToScreen(hwnd, &mut pt);
                system_menu(hwnd, pt.x, pt.y);
                return 0;
            }
            let menu = if key == Some('\0') { Some(0) } else { (0..chrome::SETTINGS_MENU).find(|&i| chrome::menu_key(i18n::tr(), i) == key) };
            if let Some(i) = menu {
                a.track_menu(i, true);
            }
            0
        }
        WM_MENUSELECT => {
            let flags = (wparam >> 16) as u32 & 0xFFFF;
            let top = a.menus[nav().current];
            update_nav(|n| {
                n.on_popup_item = flags & MF_POPUP != 0;
                n.in_submenu = lparam as HMENU != top;
            });
            // View > Split > Close active split pane, selected by key or pointer: preview it.
            let id = (wparam & 0xFFFF) as u16;
            let held = (flags != 0xFFFF && flags & MF_POPUP == 0 && id == IDM_SPLIT_CLOSE_PANE && a.view_split.is_open()).then(|| a.shown_active_pane());
            a.set_held_close_preview(held);
            0
        }
        WM_EXITMENULOOP => {
            a.set_held_close_preview(None);
            0
        }
        WM_CAPTURECHANGED if lparam as HWND != hwnd => {
            if let Some((_, cur_w, start_w)) = a.split_drag.take() {
                if cur_w == 0 {
                    a.settings.folder_width = start_w;
                }
                a.relayout();
            }
            if a.pane_hdr_pressed.take().is_some() {
                InvalidateRect(hwnd, &a.pane_header_rect(), 0);
            }
            if a.view_split_drag.take().is_some() {
                InvalidateRect(hwnd, &a.view_splitter_rect(), 0);
            }
            a.set_drop_highlight(None);
            a.split_header_cancel();
            a.drag_file = None;
            0
        }
        WM_SETCURSOR if wparam as HWND == hwnd && (lparam & 0xFFFF) as u32 == HTCLIENT => {
            let mut pt: POINT = std::mem::zeroed();
            GetCursorPos(&mut pt);
            ScreenToClient(hwnd, &mut pt);
            if a.on_splitter(pt.x, pt.y) {
                SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_SIZEWE));
                return 1;
            }
            if let Some(h_idx) = a.view_split_drag.or_else(|| a.hit_split_handle(pt.x, pt.y)) {
                if let Some(mg) = a.multi_split_geo() {
                    if let Some(handle) = mg.handles.get(h_idx) {
                        let cur = match handle.axis {
                            split::SplitAxis::Vertical => IDC_SIZEWE,
                            split::SplitAxis::Horizontal => IDC_SIZENS,
                        };
                        SetCursor(LoadCursorW(std::ptr::null_mut(), cur));
                        return 1;
                    }
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CONTEXTMENU if a.explorer.is_tree(wparam as HWND) => {
            let c = a.explorer.context_menu(lparam, a.settings.show_hidden);
            if c != 0 {
                a.tree_command(c);
            }
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            a.paint_splitter(hdc);
            a.paint_view_splitter(hdc);
            a.paint_split_panes(hdc);
            a.paint_pane_header(hdc);
            a.paint_pane_filter(hdc);
            if ps.rcPaint.top < a.chrome.top_height() {
                a.paint_chrome(hdc);
            }
            EndPaint(hwnd, &ps);
            0
        }
        WM_TIMER if wparam == AUTOSAVE_TIMER => {
            KillTimer(hwnd, AUTOSAVE_TIMER);
            if a.settings.autosave && a.session_dirty {
                a.flush_session();
            }
            0
        }
        WM_TIMER if wparam == STARTUP_DEFER_TIMER => {
            KillTimer(hwnd, STARTUP_DEFER_TIMER);
            a.run_deferred_startup();
            0
        }
        WM_TIMER if wparam == TAIL_TIMER => {
            a.poll_tail();
            0
        }
        WM_CHECK_EXTERNAL => {
            a.check_external_change();
            0
        }
        WM_TIMER if wparam == LIVE_PREVIEW_TIMER => {
            KillTimer(hwnd, LIVE_PREVIEW_TIMER);
            if a.view_split.is_markdown_live() && !a.preview().is_null() {
                a.render_preview(a.cur);
            }
            0
        }
        WM_SMOOTH_FRAME => {
            a.frame_clock.frame_taken();
            a.tick_smooth_scroll();
            0
        }
        WM_PREVIEW_TEST => a.test_preview(wparam, lparam),
        WM_TIMER if wparam == keep::SETTINGS_TIMER => {
            a.store_settings();
            0
        }
        WM_TIMER if wparam == FILTER_TIMER => {
            a.flush_filter();
            0
        }
        WM_TIMER if wparam == explorer::FILL_TIMER => {
            KillTimer(hwnd, explorer::FILL_TIMER);
            a.explorer.fill_rows();
            0
        }
        WM_TIMER if wparam == PREVIEW_TIMER => {
            KillTimer(hwnd, PREVIEW_TIMER);
            let p = a.preview();
            if !p.is_null() && preview::width_changed(p) {
                a.render_preview(a.cur);
            }
            0
        }
        WM_TIMER if wparam == HINT_TIMER => {
            a.hint_read();
            0
        }
        WM_TIMER if wparam == HINT_RETRY_TIMER => {
            a.hint_retry();
            0
        }
        WM_WORDS_READ => {
            a.hint_words(Box::from_raw(lparam as *mut hint::Read));
            0
        }
        WM_HINT_TEST => a.test_hint(wparam),
        WM_ERASEBKGND => 1,
        // -1: DefWindowProc keeps the state and draws no frame of its own.
        WM_NCACTIVATE => DefWindowProcW(hwnd, msg, wparam, -1),
        WM_CTLCOLOREDIT if lparam != 0 && [a.explorer.filter_edit, a.explorer.pattern_edit].contains(&(lparam as HWND)) => a.explorer.filter_color(wparam as HDC),
        WM_CTLCOLOREDIT => theme::edit_color(wparam as HDC).unwrap_or_else(|| DefWindowProcW(hwnd, msg, wparam, lparam)),
        WM_SIZE => {
            a.chrome.hover = Hit::Nothing;
            a.layout();
            a.fit_scrollbars();
            a.invalidate_chrome();
            0
        }
        WM_ACTIVATE => {
            a.window_active = (wparam & 0xFFFF) != WA_INACTIVE as usize;
            a.invalidate_chrome();
            if a.window_active {
                a.refresh_pins();
                SetFocus(if a.tree_had_focus && a.pane_shown() { a.explorer.focus_target() } else { a.focus_view() });
            } else {
                a.tree_had_focus = a.focus_in_tree();
            }
            0
        }
        WM_ACTIVATEAPP => {
            if wparam != 0 && IsWindowVisible(hwnd) != 0 {
                a.refresh_default_btn();
                if !a.prompting_reload {
                    PostMessageW(hwnd, WM_CHECK_EXTERNAL, 0, 0);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_SETFOCUS => {
            SetFocus(a.focus_view());
            0
        }
        WM_COMMAND => {
            let id = (wparam & 0xFFFF) as u16;
            let code = (wparam >> 16) as u32;
            let from = lparam as HWND;
            // Null = a menu or accelerator command (a tab with no preview has a null one too).
            if !from.is_null() && !a.split_clone_edit.is_null() && from == a.split_clone_edit { if code == EN_CHANGE && !a.split_syncing { a.sync_split_edit(true); } else if code == EN_SETFOCUS || code == EN_KILLFOCUS { if code == EN_SETFOCUS { SECOND_PANE.with(|s| s.set(true)); a.update_status(); } a.invalidate_split_panes(); } return 0; }
            if !from.is_null() && a.docs.iter().any(|d| d.edit == from || d.preview == from) {
                if code == EN_SETFOCUS && a.view_split.is_multi() {
                    if let Some(tab_idx) = a.docs.iter().position(|d| d.edit == from) {
                        if tab_idx != a.cur {
                            if let Some(pane_idx) = a.view_split.panes().iter().position(|&t| t == tab_idx) {
                                a.focus_split_pane(tab_idx, pane_idx);
                            }
                        }
                    }
                }
                if code == EN_SETFOCUS && a.view_split.is_same_doc() {
                    SECOND_PANE.with(|s| s.set(false));
                    a.update_status();
                    a.invalidate_split_panes();
                }
                if lparam as HWND == a.edit() {
                    if code == EN_CHANGE {
                        EDITED.with(|f| f.set(true));
                        a.doc_mut().rev = a.doc().rev.wrapping_add(1);
                        if !SUPPRESS.with(|f| f.get()) {
                            a.capture(Route::Record);
                        }
                        a.schedule_autosave();
                        if a.view_split.is_markdown_live() {
                            SetTimer(hwnd, LIVE_PREVIEW_TIMER, 200, None);
                        }
                        if a.view_split.is_same_doc() && !a.split_syncing {
                            a.sync_split_edit(false);
                        }
                        a.update_title();
                        a.update_status();
                        a.update_brackets();
                    }
                    if matches!(code, EN_CHANGE | EN_HSCROLL | EN_VSCROLL) {
                        a.fit_scrollbars();
                        a.sync_gutter();
                    }
                }
                return 0;
            }
            if !from.is_null() && (from == a.explorer.filter_edit || from == a.explorer.pattern_edit) {
                match code {
                    EN_CHANGE => {
                        if from == a.explorer.pattern_edit {
                            a.settings.files_pattern = a.explorer.pattern_text();
                        }
                        if a.explorer.filter_edited() {
                            SetTimer(hwnd, FILTER_TIMER, if a.explorer.text_mode() { FILES_DEBOUNCE_MS } else { FILTER_DEBOUNCE_MS }, None);
                        } else {
                            KillTimer(hwnd, FILTER_TIMER);
                        }
                        InvalidateRect(hwnd, &a.pane_filter_rect(), 0);
                    }
                    EN_SETFOCUS | EN_KILLFOCUS => {
                        InvalidateRect(hwnd, &a.pane_filter_rect(), 0);
                    }
                    _ => {}
                }
                return 0;
            }
            // A control's notification (the folder pane's rename box sends EN_CHANGE
            // with id 1), not a command: id 1 would be New tab.
            if !from.is_null() {
                return 0;
            }
            a.command(id);
            0
        }
        WM_NOTIFY => {
            let hdr = &*(lparam as *const NMHDR);
            if hdr.code == TTN_GETDISPINFOW && !a.chrome_tip.is_null() && hdr.hwndFrom == a.chrome_tip {
                let info = &mut *(lparam as *mut NMTTDISPINFOW);
                info.lpszText = a.chrome_tip_text();
                return 0;
            }
            if a.explorer.is_tree(hdr.hwndFrom) {
                let (r, act) = a.explorer.notify(lparam);
                if let Some(act) = act {
                    let p = Box::into_raw(Box::new(act));
                    if PostMessageW(hwnd, WM_FOLDER_ACTION, 0, p as isize) == 0 {
                        drop(Box::from_raw(p));
                    }
                }
                return r;
            }
            if let Some(url) = preview::clicked_link(lparam) {
                let p = Box::into_raw(Box::new(url));
                if PostMessageW(hwnd, WM_OPEN_LINK, 0, p as isize) == 0 {
                    drop(Box::from_raw(p));
                }
            }
            0
        }
        WM_FOLDER_ACTION => {
            let act = *Box::from_raw(lparam as *mut explorer::Action);
            a.folder_action(act);
            0
        }
        explorer::WM_FOLDER_LISTED => {
            a.explorer.listed(*Box::from_raw(lparam as *mut explorer::Listing));
            0
        }
        explorer::WM_FOLDER_CHANGED => {
            a.explorer.changed(*Box::from_raw(lparam as *mut explorer::Changes));
            0
        }
        explorer::WM_FOLDER_FILTERED => {
            a.explorer.filtered(*Box::from_raw(lparam as *mut explorer::FilterResult));
            0
        }
        explorer::WM_FOLDER_FILTER_KEY => {
            a.filter_key(wparam as u16, lparam as HWND) as LRESULT
        }
        explorer::WM_FILES_FOUND => {
            a.explorer.text_found(*Box::from_raw(lparam as *mut explorer::Found));
            0
        }
        WM_CHROME_TIP => a.test_chrome_tip(wparam, lparam == 1),
        WM_DROP_PROBE => a.test_drop_probe(wparam, lparam),
        WM_PANE_HEADER => a.test_pane_header(wparam, lparam),
        WM_TAB_TEST => a.test_tab(wparam, lparam),
        WM_DROP_APPLY => {
            let (t, p) = *Box::from_raw(lparam as *mut (split::DropTarget, dragdrop::Payload));
            a.apply_drop(t, p);
            0
        }
        WM_OPEN_LINK => {
            let url = *Box::from_raw(lparam as *mut String);
            a.open_link(&url);
            0
        }
        WM_INITMENUPOPUP => {
            a.init_menu(wparam as HMENU);
            0
        }
        update::WM_UPDATE_RESULT => {
            let outcome = *Box::from_raw(lparam as *mut update::Outcome);
            a.update_result(outcome, wparam != 0);
            0
        }
        jumplist::WM_JUMPLIST_RESULT => {
            if wparam == jumplist::TOGGLE {
                a.pin_toggled(jumplist::PinToggle::from_code(lparam as u32));
            } else {
                a.jumplist_result(wparam, jumplist::Tally::from_code(lparam as u32));
            }
            0
        }
        jumplist::WM_JUMPLIST_PINS => {
            let keys = *Box::from_raw(lparam as *mut Option<std::collections::HashSet<String>>);
            a.pins_listed(wparam, keys);
            0
        }
        gate::WM_GATE_OPEN => {
            a.open_gated(wparam as HWND);
            0
        }
        gate::WM_GATE_CLOSE => {
            a.close_gated(wparam as HWND);
            0
        }
        gate::WM_GATE_HEX => {
            a.open_gated_hex(wparam as HWND);
            0
        }
        image_view::WM_IMAGE_STATUS => {
            a.update_status();
            a.update_title();
            a.invalidate_chrome();
            0
        }
        image_view::WM_IMAGE_POS => {
            if wparam as HWND == a.image_view() {
                a.update_status();
            }
            0
        }
        table_view::WM_TABLE_STATUS => {
            a.schedule_autosave(); // the sort, the sheet and the column widths
            a.update_status();
            a.invalidate_chrome();
            0
        }
        pdf_view::WM_PDF_STATUS => {
            // An annotation change sets or clears the title's unsaved mark, as for images.
            a.update_status();
            a.update_title();
            a.invalidate_chrome();
            0
        }
        pdf_view::WM_PDF_SAVE => {
            a.save();
            0
        }
        pdf_view::WM_PDF_PRINT => {
            a.print(true);
            0
        }
        WM_COPYDATA => {
            if lparam != 0 {
                let cds = &*(lparam as *const COPYDATASTRUCT);
                // During a dialog the answer belongs to the tab that asked, so no other tab may
                // come to the front: the sender opens a window of its own.
                if IsWindowEnabled(hwnd) != 0 && cds.dwData == ipc::copydata_id() && !cds.lpData.is_null() && cds.cbData > 0 {
                    let bytes = std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize);
                    if let Some(payload) = ipc::decode_payload(bytes) {
                        let forced = if payload.force_ansi {
                            Some(Encoding::Ansi)
                        } else if payload.force_unicode {
                            Some(Encoding::Utf16Le)
                        } else {
                            None
                        };
                        // The sender waits 3 s for the answer: a question or a slow file takes longer,
                        // and it would open the same files again.
                        ReplyMessage(1);
                        for p in &payload.paths {
                            let path = std::path::Path::new(p);
                            if path.is_dir() {
                                a.set_folder(Some(path.to_path_buf()));
                            } else if path.exists() {
                                a.open_path(p, forced);
                            } else {
                                a.open_from_command_line(p, forced); // Cancel: this window stays
                            }
                        }
                        if IsIconic(hwnd) != 0 {
                            ShowWindow(hwnd, SW_RESTORE);
                        }
                        SetForegroundWindow(hwnd);
                        return 1;
                    }
                }
            }
            0
        }
        WM_DROPFILES => {
            let drop = wparam as HDROP;
            let mut drop_pt: POINT = std::mem::zeroed();
            let has_pt = DragQueryPoint(drop, &mut drop_pt) != 0;
            let count = DragQueryFileW(drop, u32::MAX, std::ptr::null_mut(), 0);
            let mut paths = Vec::new();
            for i in 0..count {
                let mut buf = vec![0u16; DragQueryFileW(drop, i, std::ptr::null_mut(), 0) as usize + 1];
                let n = DragQueryFileW(drop, i, buf.as_mut_ptr(), buf.len() as u32) as usize;
                if n > 0 {
                    paths.push(String::from_utf16_lossy(&buf[..n]));
                }
            }
            DragFinish(drop);
            // The fallback when OLE refused RegisterDragDrop: the same targets as an OLE drop.
            let target = if has_pt { a.drop_target_at(drop_pt.x, drop_pt.y, false) } else { Some(split::DropTarget::Editor) };
            if let (Some(t), false) = (target, paths.is_empty()) {
                a.apply_drop(t, dragdrop::Payload::Files(paths));
            }
            0
        }
        WM_DPICHANGED => {
            a.dpi = ((wparam >> 16) & 0xFFFF) as u32;
            let r = &*(lparam as *const RECT);
            SetWindowPos(hwnd, std::ptr::null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            a.set_ui_fonts();
            a.make_font();
            if a.update_available {
                a.sync_update_menu_dot();
            }
            a.layout();
            if a.settings.backdrop != settings::Backdrop::None {
                a.apply_backdrop();
            }
            a.invalidate_chrome();
            0
        }
        WM_CLOSE => {
            if a.settings.autosave {
                // The session keeps text, not pixels: unsaved edits of an image,
                // a PDF or an SVG's code still ask.
                if !a.confirm_close(false) {
                    return 0;
                }
                KillTimer(hwnd, AUTOSAVE_TIMER);
                a.flush_session();
                // The session could not be written (disk full, no access): ask about the texts too.
                if a.session_dirty && !a.confirm_close(true) {
                    return 0;
                }
                a.quit();
            } else if a.confirm_close(true) {
                a.quit();
            }
            0
        }
        WM_QUERYENDSESSION => a.confirm_close(true) as isize,
        WM_ENDSESSION => {
            if wparam != 0 {
                if a.settings.autosave {
                    KillTimer(hwnd, AUTOSAVE_TIMER);
                    a.flush_session();
                }
                a.save_placement();
                a.store_settings();
            }
            0
        }
        WM_DESTROY => {
            dragdrop::revoke(hwnd);
            a.explorer.shutdown();
            a.cancel_smooth_scroll();
            for id in [AUTOSAVE_TIMER, PREVIEW_TIMER, LIVE_PREVIEW_TIMER, STARTUP_DEFER_TIMER] {
                KillTimer(hwnd, id);
            }
            a.paint_buf.release();
            a.gutter_buf.release();
            a.word_hl_surf.release();
            if !a.syn_font.is_null() {
                DeleteObject(a.syn_font);
                a.syn_font = std::ptr::null_mut();
            }
            if !a.arrow_font.is_null() {
                DeleteObject(a.arrow_font);
                a.arrow_font = std::ptr::null_mut();
            }
            if !a.font.is_null() {
                DeleteObject(a.font);
                a.font = std::ptr::null_mut();
            }
            for m in &mut a.menus {
                if !m.is_null() {
                    DestroyMenu(*m);
                    *m = std::ptr::null_mut();
                }
            }
            if !a.update_dot_bmp.is_null() {
                DeleteObject(a.update_dot_bmp);
                a.update_dot_bmp = std::ptr::null_mut();
            }
            if !a.hook.is_null() {
                UnhookWinEvent(a.hook);
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// While a menu-bar popup is open: Left/Right and hovering another menu-bar
/// button switch popups (the modal menu loop would otherwise swallow both).
unsafe extern "system" fn menu_filter(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == MSGF_MENU as i32 {
        if let Some(a) = try_app() {
            let msg = &*(lparam as *const MSG);
            let state = nav();
            let target = match msg.message {
                WM_KEYDOWN => nav_key_target(&state, msg.wParam as u16).map(|j| (j, true)),
                WM_MOUSEMOVE => {
                    let mut pt = msg.pt;
                    ScreenToClient(a.hwnd, &mut pt);
                    match a.hit(pt.x, pt.y) {
                        Hit::Menu(j) if j != state.next.unwrap_or(state.current) => Some((j, false)),
                        _ => None,
                    }
                }
                _ => None,
            };
            if let Some((next, keyboard)) = target {
                update_nav(|v| {
                    v.next = Some(next);
                    v.from_keyboard = keyboard;
                });
                EndMenu();
                return 1;
            }
        }
    }
    CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
}

/// The menu-bar popup that Left/Right moves to, or None to leave the key to the menu.
/// After EndMenu the closing menu loop can still see the next queued key (two
/// quick presses): step from the popup that opens next, not the one that closes,
/// or the second press is lost. The submenu flags belong to the closing popup.
fn nav_key_target(state: &MenuNav, vk: u16) -> Option<usize> {
    let n = MENU_COUNT;
    let at = state.next.unwrap_or(state.current);
    let switching = state.next.is_some();
    match vk {
        VK_LEFT if switching || !state.in_submenu => Some((at + n - 1) % n),
        VK_RIGHT if switching || !state.on_popup_item => Some((at + 1) % n),
        _ => None,
    }
}

/// What a new editor of the same text takes over from the old one (`toggle_rtl`).
struct EditView {
    /// The first character of the first visible line: with word wrap on, the number of
    /// that line can change with the width.
    top: usize,
    anchor: usize,
    caret: usize,
    eol: usize,
}

impl EditView {
    fn of(e: HWND, top_line: Option<i32>) -> EditView {
        unsafe {
            let line = top_line.map_or_else(|| SendMessageW(e, EM_GETFIRSTVISIBLELINE, 0, 0), |l| l as isize).max(0);
            let (s, end) = dialogs::edit_sel(e);
            let up = s != end && SendMessageW(e, EM_GETCARETINDEX, 0, 0) as usize == s;
            let (anchor, caret) = if up { (end, s) } else { (s, end) };
            EditView { top: SendMessageW(e, EM_LINEINDEX, line as usize, 0).max(0) as usize, anchor, caret, eol: SendMessageW(e, EM_GETENDOFLINE, 0, 0) as usize }
        }
    }

    fn select(&self, e: HWND) {
        unsafe {
            SendMessageW(e, EM_SETENDOFLINE, self.eol, 0);
            SendMessageW(e, EM_SETSEL, self.anchor, self.caret as isize);
        }
    }

    fn top_line(&self, e: HWND) -> i32 {
        unsafe { SendMessageW(e, EM_LINEFROMCHAR, self.top, 0) as i32 }
    }

    fn scroll(&self, e: HWND) {
        unsafe {
            let by = self.top_line(e) as isize - SendMessageW(e, EM_GETFIRSTVISIBLELINE, 0, 0);
            if by != 0 {
                SendMessageW(e, EM_LINESCROLL, 0, by);
            }
        }
    }
}

/// The edit control has no caret-moved notification; Notepad watches the
/// caret's accessibility location events instead.
unsafe extern "system" fn caret_event(_: HWINEVENTHOOK, _: u32, hwnd: HWND, id_object: i32, _: i32, _: u32, _: u32) {
    if id_object == OBJID_CARET {
        if let Some(a) = try_app() {
            if hwnd == a.edit() {
                a.update_status();
                a.preview_follow_caret();
                let caret = SendMessageW(hwnd, EM_GETCARETINDEX, 0, 0) as usize;
                a.doc_mut().hist.caret_moved(caret);
                a.update_brackets();
                a.fit_scrollbars(); // typing past the edge scrolls sideways
            } else if !hwnd.is_null() && hwnd == a.split_clone_edit {
                a.update_status();
            }
        }
    }
}

const PRF_CLIENT_: u32 = 0x4;
const PRF_ERASEBKGND_: u32 = 0x8;
const MK_LBUTTON_: usize = 0x1;
const WM_IME_STARTCOMPOSITION_: u32 = 0x010D;
const WM_IME_ENDCOMPOSITION_: u32 = 0x010E;
const WM_IME_CHAR_: u32 = 0x0286;

/// The font height at zoom num/den, rounded as the Edit control rounds it.
fn scaled_height(h: i32, num: i32, den: i32) -> i32 {
    (h as f64 * num as f64 / den as f64).round() as i32
}

/// The character at (x, y) in the visual line that starts at `ls`. EM_CHARFROMPOS
/// gives only the low 16 bits of the index; near `ls` that is exact for a line
/// of fewer than 65,536 characters.
unsafe fn char_at(e: HWND, x: i32, y: i32, ls: usize) -> usize {
    let r = SendMessageW(e, EM_CHARFROMPOS, 0, (((y as u32) & 0xFFFF) << 16 | ((x as u32) & 0xFFFF)) as isize) as usize;
    ls + ((r & 0xFFFF).wrapping_sub(ls & 0xFFFF) & 0xFFFF)
}

/// Messages after which the Edit control draws by itself at once, outside
/// WM_PAINT: a change of the text or of the selection.
fn draws_at_once(hwnd: HWND, msg: u32, wparam: WPARAM) -> bool {
    match msg {
        WM_CHAR | WM_KEYDOWN | WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_LBUTTONUP | WM_TIMER | WM_PASTE | WM_CUT | WM_CLEAR | EM_REPLACESEL | EM_SETSEL | WM_SETTEXT | WM_IME_CHAR_ => true,
        // While the control holds the capture (a drag), a move extends the
        // selection also without MK_LBUTTON: the system's own moves carry none.
        WM_MOUSEMOVE => wparam & MK_LBUTTON_ != 0 || unsafe { GetCapture() } == hwnd,
        _ => false,
    }
}

/// What tells that the view moved: first visible line, x of its start, line
/// count; then the text length and the selection.
type ViewState = ((isize, i32, isize), usize, (u32, u32));

unsafe fn view_state(e: HWND) -> ViewState {
    let first = SendMessageW(e, EM_GETFIRSTVISIBLELINE, 0, 0);
    let li = SendMessageW(e, EM_LINEINDEX, first as usize, 0) as i32;
    let x = if li >= 0 { SendMessageW(e, EM_POSFROMCHAR, li as usize, 0) as i32 & 0xFFFF } else { 0 };
    let (mut s, mut end) = (0u32, 0u32);
    SendMessageW(e, EM_GETSEL, &mut s as *mut u32 as usize, &mut end as *mut u32 as isize);
    ((first, x, SendMessageW(e, EM_GETLINECOUNT, 0, 0)), GetWindowTextLengthW(e).max(0) as usize, (s, end))
}

/// A message to a colored editor that would make the control draw the text
/// plain at once. It runs with redraw off, so the control draws nothing; then
/// only what it changed is invalidated and painted colored (`paint_colored`).
/// With redraw off the control does not scroll to the caret, so a key, a
/// typed character or a drag that moved the caret scrolls to it after.
unsafe fn quiet(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // Each time: the pane that was active before can have another zoom.
    if let Some(a) = try_app() {
        a.note_lines(hwnd);
    }
    let before = view_state(hwnd);
    QUIET.with(|q| q.set(q.get() + 1));
    // With redraw off the window counts as hidden: a caret that moves leaves
    // its old image on the screen. The caret stays hidden for the message.
    HideCaret(hwnd);
    let mut caret_was = POINT { x: 0, y: 0 };
    GetCaretPos(&mut caret_was);
    // Redraw on invalidates the whole editor: each keystroke would repaint the
    // full view. Keep only the region that was pending before the message.
    // (With redraw off the window counts as hidden and reports no region.)
    let pending = CreateRectRgn(0, 0, 0, 0);
    let kind = GetUpdateRgn(hwnd, pending, 0);
    SendMessageW(hwnd, WM_SETREDRAW, 0, 0);
    EDITED.with(|f| f.set(false));
    let r = edit_messages(hwnd, msg, wparam, lparam);
    let edited = EDITED.with(|f| f.get());
    SendMessageW(hwnd, WM_SETREDRAW, 1, 0);
    RedrawWindow(hwnd, std::ptr::null(), std::ptr::null_mut(), RDW_VALIDATE | RDW_NOINTERNALPAINT | RDW_NOFRAME | RDW_NOERASE);
    let was_pending = kind != NULLREGION && kind != RGN_ERROR;
    if was_pending {
        InvalidateRgn(hwnd, pending, 0);
    }
    DeleteObject(pending as _);
    QUIET.with(|q| q.set(q.get() - 1));
    // Undo, load and the commands that hold SUPPRESS end with their own scroll.
    let programmatic = SUPPRESS.with(|f| f.get()) || matches!(msg, EM_REPLACESEL | EM_SETSEL | WM_SETTEXT);
    let mid = view_state(hwnd);
    let mut full = !scroll_bits(hwnd, &before, &mid);
    let changed = mid.1 != before.1 || mid.2 != before.2;
    let mut after = mid;
    if changed && !programmatic && matches!(msg, WM_CHAR | WM_KEYDOWN | WM_PASTE | WM_CUT | WM_CLEAR | WM_IME_CHAR_ | WM_MOUSEMOVE | WM_TIMER) {
        // Redraw is on: the control moves the screen bits itself.
        SendMessageW(hwnd, EM_SCROLLCARET, 0, 0);
        after = view_state(hwnd);
        // A region that was pending moved with the bits.
        full |= was_pending && after.0 != mid.0;
    }
    if full {
        InvalidateRect(hwnd, std::ptr::null(), 0);
    } else {
        invalidate_changes(hwnd, &before, &after, edited || after.1 != before.1);
    }
    // With redraw off the control does not move its caret: it moves it at its
    // next paint. A caret move that paints nothing puts the caret here.
    if after.2 != before.2 && !place_caret(hwnd, caret_was) {
        // The caret's line and the next: at a wrap point the caret can end
        // either line, and the control's paint knows which.
        let line = SendMessageW(hwnd, EM_LINEFROMCHAR, SendMessageW(hwnd, EM_GETCARETINDEX, 0, 0) as usize, 0);
        let (lh, top) = try_app().map_or((16, 0), |a| a.paint_line);
        let y = top + (line - after.0 .0) as i32 * lh;
        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut rc);
        InvalidateRect(hwnd, &RECT { left: 0, top: (y - lh).max(0), right: rc.right, bottom: (y + 2 * lh).min(rc.bottom) }, 0);
        // The old caret place too: a new place off the screen paints nothing,
        // and only a paint makes the control move (or hide) its caret.
        InvalidateRect(hwnd, &RECT { left: caret_was.x - 2, top: caret_was.y, right: caret_was.x + 4, bottom: caret_was.y + lh }, 0);
    }
    // The outline invalidations of EN_CHANGE ran with redraw off and were lost:
    // the old and new outlines can lie outside the band (a far partner).
    if changed {
        if let Some(a) = try_app() {
            a.update_brackets();
            a.sync_gutter();
        }
    }
    ShowCaret(hwnd);
    if !programmatic {
        UpdateWindow(hwnd);
    }
    r
}

/// Put the caret at the caret index, where the control puts it when it
/// paints. A caret that the control moved itself (EM_SCROLLCARET does) stays.
/// False when the place is not known: the end of the text (no position), or
/// a wrap point, where the same index ends one visual line and starts the next.
unsafe fn place_caret(hwnd: HWND, was: POINT) -> bool {
    let mut now = POINT { x: 0, y: 0 };
    if GetCaretPos(&mut now) == 0 || (now.x, now.y) != (was.x, was.y) {
        return true;
    }
    let i = SendMessageW(hwnd, EM_GETCARETINDEX, 0, 0) as usize;
    let r = SendMessageW(hwnd, EM_POSFROMCHAR, i, 0);
    if r as i32 == -1 {
        return false;
    }
    let line_start = SendMessageW(hwnd, EM_LINEINDEX, SendMessageW(hwnd, EM_LINEFROMCHAR, i, 0) as usize, 0) as usize;
    if i > 0 && i == line_start && with_edit_text(hwnd, |t| t.get(i - 1).is_some_and(|&c| c != 10 && c != 13)) {
        return false;
    }
    let (mut x, mut y) = ((r & 0xFFFF) as u16 as i16 as i32, ((r >> 16) & 0xFFFF) as u16 as i16 as i32);
    // A caret line outside the view: the control's paint parks the caret off
    // the screen, and a caret below the view would show under the last line.
    let mut view: RECT = std::mem::zeroed();
    SendMessageW(hwnd, EM_GETRECT, 0, &mut view as *mut RECT as isize);
    let lh = try_app().map_or(16, |a| a.paint_line.0);
    if y >= view.bottom || y + lh <= view.top {
        (x, y) = (-20000, -20000);
    }
    if (now.x, now.y) != (x, y) {
        SetCaretPos(x, y);
    }
    true
}

/// The control scrolled with redraw off, so the screen still shows the old
/// view: move the screen bits as the control would have. False when the view
/// must repaint (a horizontal scroll, or a jump of a screen or more).
unsafe fn scroll_bits(hwnd: HWND, before: &ViewState, now: &ViewState) -> bool {
    if now.0 .1 != before.0 .1 {
        return false;
    }
    if now.0 .0 == before.0 .0 {
        return true;
    }
    let mut view: RECT = std::mem::zeroed();
    SendMessageW(hwnd, EM_GETRECT, 0, &mut view as *mut RECT as isize);
    let lh = try_app().map_or(16, |a| a.paint_line.0);
    let dy = (before.0 .0 - now.0 .0) as i32 * lh;
    if dy.abs() >= view.bottom - view.top {
        return false;
    }
    ScrollWindowEx(hwnd, 0, dy, &view, &view, std::ptr::null_mut(), std::ptr::null_mut(), SW_INVALIDATE);
    true
}

/// After a message ran with redraw off (`quiet`), and after any scroll:
/// invalidate the lines that it changed. An edit repaints its lines: with
/// word wrap on, to the end of its paragraph (a word can move down in it),
/// and to the bottom when the line count changed. A selection change
/// repaints the lines where it grew or shrank. A caret move with no selection
/// changes no text pixels: only the bracket outline (`update_brackets`) and
/// an arrow that the caret left or reached (`arrow_at`).
unsafe fn invalidate_changes(hwnd: HWND, before: &ViewState, after: &ViewState, edited: bool) {
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut rc);
    let (lh, top) = try_app().map_or((16, 0), |a| a.paint_line);
    let first = after.0 .0;
    let line = |c: u32| SendMessageW(hwnd, EM_LINEFROMCHAR, c as usize, 0);
    let y_of = |l: isize| top + (l - first) as i32 * lh;
    let band = |y0: i32, y1: i32| {
        let r = RECT { left: 0, top: y0.max(0), right: rc.right, bottom: y1.min(rc.bottom) };
        if r.bottom > r.top {
            InvalidateRect(hwnd, &r, 0);
        }
    };
    let (b, a) = (before.2, after.2);
    if edited {
        let ls = [line(b.0), line(b.1), line(a.0), line(a.1)];
        let (lo, hi) = (*ls.iter().min().unwrap_or(&0), *ls.iter().max().unwrap_or(&0));
        let wrap = try_app().is_some_and(|a| a.settings.wrap);
        let y1 = if after.0 .2 != before.0 .2 {
            rc.bottom
        } else if wrap {
            // The paragraph ends at the next line break after the edit.
            let end = with_edit_text(hwnd, |t| {
                let from = (a.1.max(b.1) as usize).min(t.len());
                t[from..].iter().position(|&c| c == 13 || c == 10).map_or(t.len(), |k| from + k)
            });
            y_of(line(end as u32).max(hi)) + 2 * lh
        } else {
            y_of(hi) + 2 * lh
        };
        // One line above: a shorter word can move up to the line before.
        band(y_of(lo) - lh, y1);
    } else if a != b && !(a.0 == a.1 && b.0 == b.1) {
        // The ranges where the old and the new selection differ.
        for (x, y) in [(a.0.min(b.0), a.0.max(b.0)), (a.1.min(b.1), a.1.max(b.1))] {
            if x != y {
                band(y_of(line(x)), y_of(line(y)) + lh);
            }
        }
    }
    if !edited && a != b {
        // The row of the arrow, not of the caret: at a wrap point they differ.
        for c in [b.0, b.1, a.0, a.1] {
            if let Some(s) = try_app().and_then(|app| app.arrow_at(hwnd, c as usize)) {
                let y = y_of(line(s as u32));
                band(y, y + lh);
            }
        }
    }
}

/// F2 with Ctrl toggles a bookmark, plain F2 jumps to the next and Shift+F2
/// to the previous. Alt+anything is left alone. Handled in the editor only:
/// the folder tree needs its own F2 for rename, and dialogs keep theirs.
fn bookmark_key_command(vk: u16, ctrl: bool, shift: bool, alt: bool) -> Option<u16> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_F2;
    if vk != VK_F2 || alt {
        return None;
    }
    Some(if ctrl { IDM_BOOKMARK_TOGGLE } else if shift { IDM_BOOKMARK_PREV } else { IDM_BOOKMARK_NEXT })
}

unsafe extern "system" fn edit_subclass(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _: usize, _: usize) -> LRESULT {
    hint::before(hwnd, msg, wparam);
    let r = edit_layers(hwnd, msg, wparam, lparam);
    if draws_at_once(hwnd, msg, wparam) && QUIET.with(|q| q.get()) == 0 {
        hint::after(hwnd);
    }
    r
}

/// The layers over the control's text (colors, marks, arrows, the gray hint):
/// which paint a message takes.
unsafe fn edit_layers(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let mut watch_arrows = false;
    if let Some(a) = try_app() {
        if msg == WM_IME_ENDCOMPOSITION_ && a.composing == hwnd {
            a.composing = std::ptr::null_mut();
            InvalidateRect(hwnd, std::ptr::null(), 0);
        }
        if hwnd == a.edit() {
            if msg == WM_IME_STARTCOMPOSITION_ {
                a.composing = hwnd;
            }
            // The colored paint fills its own background in the memory bitmap.
            // An erase on the screen would show the bare background until the
            // BitBlt, 1 to 7 ms later: a flash at a high refresh rate.
            if msg == WM_ERASEBKGND && WindowFromDC(wparam as HDC) == hwnd && a.buffered(hwnd) {
                return 1;
            }
            if msg == WM_PAINT && a.buffered(hwnd) && !a.scrolled_in(hwnd) {
                return a.paint_colored(hwnd);
            }
            // A key while the gray hint is the only layer: without a paint of the view.
            if msg == WM_CHAR && wparam >= 32 && QUIET.with(|q| q.get()) == 0 && hint::shown(hwnd) && IsWindowVisible(hwnd) != 0 && a.hint_alone(hwnd) {
                return a.hint_key(hwnd, wparam, lparam);
            }
            // Only these messages ask whether the tab gets colors: the print and
            // the typing path send many queries to the control.
            if (msg == WM_PRINTCLIENT || (draws_at_once(hwnd, msg, wparam) && QUIET.with(|q| q.get()) == 0)) && a.overpaint_on() {
                // A paint into another DC (PrintWindow, WM_PRINT) gets the colors too.
                if msg == WM_PRINTCLIENT && wparam != 0 {
                    let r = DefSubclassProc(hwnd, msg, wparam, lparam);
                    let mut rc: RECT = std::mem::zeroed();
                    GetClientRect(hwnd, &mut rc);
                    if a.colors_on() {
                        a.paint_colors(hwnd, wparam as HDC, &rc);
                    }
                    if a.whitespace_for(hwnd) {
                        a.paint_whitespace(hwnd, wparam as HDC, &rc);
                    }
                    if a.arrows_for(hwnd) {
                        a.paint_arrows(hwnd, wparam as HDC, &rc);
                    }
                    a.paint_marks(hwnd, wparam as HDC, &rc);
                    a.paint_hint(hwnd, wparam as HDC);
                    a.paint_brackets(hwnd, wparam as HDC);
                    return r;
                }
                if QUIET.with(|q| q.get()) == 0 && draws_at_once(hwnd, msg, wparam) && IsWindowVisible(hwnd) != 0 {
                    if msg == WM_CHAR && wparam >= 32 && !hint::shown(hwnd) && a.types_beside_arrows(hwnd) {
                        let before = view_state(hwnd).0;
                        let r = edit_messages(hwnd, msg, wparam, lparam);
                        if view_state(hwnd).0 != before {
                            InvalidateRect(hwnd, std::ptr::null(), 0);
                            UpdateWindow(hwnd);
                        }
                        return r;
                    }
                    return quiet(hwnd, msg, wparam, lparam);
                }
            }
        } else if msg == WM_ERASEBKGND && WindowFromDC(wparam as HDC) == hwnd && a.buffered(hwnd) {
            return 1;
        } else if msg == WM_PAINT && a.buffered(hwnd) && !a.scrolled_in(hwnd) {
            return a.paint_colored(hwnd);
        } else if (msg == WM_PRINTCLIENT || draws_at_once(hwnd, msg, wparam)) && a.marks_for(hwnd) {
            // Another tab's editor in a split pane, or the split clone: the
            // whitespace marks, the arrows and the hint.
            if msg == WM_PRINTCLIENT && wparam != 0 {
                let r = DefSubclassProc(hwnd, msg, wparam, lparam);
                let mut rc: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut rc);
                if a.whitespace_for(hwnd) {
                    a.paint_whitespace(hwnd, wparam as HDC, &rc);
                }
                if a.arrows_for(hwnd) {
                    a.paint_arrows(hwnd, wparam as HDC, &rc);
                }
                a.paint_marks(hwnd, wparam as HDC, &rc);
                a.paint_hint(hwnd, wparam as HDC);
                return r;
            }
            if draws_at_once(hwnd, msg, wparam) && QUIET.with(|q| q.get()) == 0 && IsWindowVisible(hwnd) != 0 {
                if hwnd == a.split_clone_edit {
                    return quiet(hwnd, msg, wparam, lparam);
                }
                // A click makes this pane the active one and lays the panes out: not
                // with its redraw off.
                let r = edit_messages(hwnd, msg, wparam, lparam);
                InvalidateRect(hwnd, std::ptr::null(), 0);
                UpdateWindow(hwnd);
                return r;
            }
        }
        watch_arrows = a.settings.show_arrows && draws_at_once(hwnd, msg, wparam) && QUIET.with(|q| q.get()) == 0;
    }
    let r = edit_messages(hwnd, msg, wparam, lparam);
    // The control drew this message itself, because no arrow was in view. A
    // paste, a load or a scroll to the caret can bring one in.
    if watch_arrows && IsWindowVisible(hwnd) != 0 && try_app().is_some_and(|a| a.arrows_for(hwnd)) {
        InvalidateRect(hwnd, std::ptr::null(), 0);
        if !SUPPRESS.with(|f| f.get()) && !matches!(msg, EM_REPLACESEL | EM_SETSEL | WM_SETTEXT) {
            UpdateWindow(hwnd);
        }
    }
    r
}

/// The editor's own message handling, with or without colors.
unsafe fn edit_messages(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    const EM_CANUNDO_: u32 = 0x00C6;
    const EM_UNDO_: u32 = 0x00C7;
    if let Some(a) = try_app() {
        if msg == WM_CONTEXTMENU {
            if let Some(pane) = a.pane_for_hwnd(hwnd) {
                a.show_split_pane_context_menu(hwnd, pane, lparam);
                return 0;
            }
        }
        // A mouse click or focus loss abandons any pending multi-key modal
        // sequence (g, dd, yy): g <click> g must not jump to the doc start.
        // WM_LBUTTONDOWN reaches the EDIT subclass (the main window handler
        // only sees clicks on the chrome); WM_KILLFOCUS covers focus moving
        // to another control or pane. Done before DefSubclassProc moves the
        // caret, and only in a non-Insert mode, where pending can be set.
        if (hwnd == a.edit() || (!a.split_clone_edit.is_null() && hwnd == a.split_clone_edit))
            && a.settings.modal_mode.is_enabled()
            && a.vim.mode() != vim::Mode::Insert
            && matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_KILLFOCUS)
        {
            a.vim.clear_pending();
        }
        // Tab takes the gray hint, and in a text file also Right. Esc hides it, and also
        // leaves Vim's insert mode.
        if msg == WM_CHAR && !SUPPRESS.with(|f| f.get()) && a.hint_settle(hwnd, wparam) {
            return 0;
        }
        if msg == WM_CHAR && wparam == 9 && GetKeyState(VK_SHIFT as i32) >= 0 && a.hint_take(hwnd, true) {
            return 0;
        }
        if msg == WM_KEYDOWN && hint::takes_right(hwnd, wparam) && a.hint_take(hwnd, false) {
            return 0;
        }
        if msg == WM_KEYDOWN && wparam == VK_ESCAPE as usize && a.hint_mute(hwnd) && !a.settings.modal_mode.is_enabled() {
            return 0;
        }
        if (hwnd == a.edit() || (!a.split_clone_edit.is_null() && hwnd == a.split_clone_edit)) && !a.preview_covers() {
            if msg == WM_KEYDOWN {
                // GetKeyState: < 0 means the key is down.
                if let Some(cmd) = bookmark_key_command(wparam as u16, GetKeyState(VK_CONTROL as i32) < 0, GetKeyState(VK_SHIFT as i32) < 0, GetKeyState(VK_MENU as i32) < 0) {
                    PostMessageW(a.hwnd, WM_COMMAND, cmd as usize, 0);
                    return 0;
                }
            }
            if msg == WM_CHAR && wparam == dialogs::CTRL_BACKSPACE_CHAR && !SUPPRESS.with(|f| f.get()) {
                return 0;
            }
            if let Some(forward) = dialogs::word_key(msg, wparam) {
                if !a.view_only() && !a.doc().large_mode {
                    if a.typing_mode() {
                        a.delete_word(hwnd, forward);
                    }
                    return 0;
                }
            }
            if a.settings.modal_mode.is_enabled() && !a.doc().image_hex_readonly && !a.doc().binary_readonly && !a.doc().large_mode {
                match msg {
                    WM_KEYDOWN if wparam == VK_ESCAPE as usize => {
                        if a.on_pane(hwnd, |a| a.handle_vim_key(vim::VimKey::Esc)) {
                            return 0;
                        }
                    }
                    WM_KEYDOWN
                        if wparam == b'R' as usize
                            && GetKeyState(VK_CONTROL as i32) < 0
                            && GetKeyState(VK_SHIFT as i32) >= 0
                            && GetKeyState(VK_MENU as i32) >= 0
                            && a.vim.mode() != vim::Mode::Insert =>
                    {
                        if a.on_pane(hwnd, |a| a.handle_vim_key(vim::VimKey::CtrlR)) {
                            return 0;
                        }
                    }
                    WM_KEYDOWN
                        if a.vim.mode() != vim::Mode::Insert
                            && GetKeyState(VK_CONTROL as i32) >= 0
                            && GetKeyState(VK_MENU as i32) >= 0
                            && matches!(wparam as u16, VK_BACK | VK_DELETE | VK_RETURN) =>
                    {
                        return 0;
                    }
                    WM_CHAR if wparam == 27 => {
                        return 0;
                    }
                    WM_CHAR if wparam == 18 && a.vim.mode() != vim::Mode::Insert => {
                        return 0;
                    }
                    WM_CHAR if a.vim.mode() != vim::Mode::Insert && wparam >= 32 && !(0xD800..0xE000).contains(&wparam) => {
                        if let Some(ch) = char::from_u32(wparam as u32) {
                            a.on_pane(hwnd, |a| a.handle_vim_key(vim::VimKey::Char(ch)));
                        }
                        return 0;
                    }
                    _ => {}
                }
            }
            match msg {
                // The control's context menu: our undo, not its own.
                WM_UNDO | EM_UNDO_ => {
                    PostMessageW(GetParent(hwnd), WM_COMMAND, IDM_UNDO as usize, 0);
                    return 1;
                }
                EM_CANUNDO_ => return a.doc().hist.can_undo() as LRESULT,
                // Plain Delete as a step right and a Backspace: with word wrap on,
                // the control's Delete wraps to the end of the text (85 ms on 500 KB).
                WM_KEYDOWN if wparam == VK_DELETE as usize && GetKeyState(VK_SHIFT as i32) >= 0 && GetKeyState(VK_CONTROL as i32) >= 0 && hwnd == a.edit() && a.fast_delete() => return 0,
                WM_KEYDOWN if wparam == VK_RETURN as usize && GetKeyState(VK_CONTROL as i32) < 0 && GetKeyState(VK_SHIFT as i32) >= 0 && GetKeyState(VK_MENU as i32) >= 0 && a.org_cycle_todo(hwnd) => return 0,
                WM_KEYDOWN if wparam == VK_RIGHT as usize && GetKeyState(VK_SHIFT as i32) < 0 && GetKeyState(VK_CONTROL as i32) >= 0 && GetKeyState(VK_MENU as i32) >= 0 && {
                    let (s, e) = dialogs::edit_sel(hwnd);
                    s == e && a.org_cycle_todo(hwnd)
                } => return 0,
                WM_SYSKEYDOWN if (GetKeyState(VK_MENU as i32) < 0 || (lparam & (1 << 29)) != 0) && GetKeyState(VK_CONTROL as i32) >= 0 && GetKeyState(VK_SHIFT as i32) >= 0 && match wparam as u16 {
                    VK_LEFT => a.org_promote_demote(hwnd, false),
                    VK_RIGHT => a.org_promote_demote(hwnd, true),
                    VK_UP => a.move_lines(hwnd, false),
                    VK_DOWN => a.move_lines(hwnd, true),
                    _ => false,
                } => return DefWindowProcW(hwnd, msg, wparam, lparam), // or the release of Alt opens the menu bar
                WM_CHAR if wparam == 10 && a.is_org_doc() => {
                    if GetKeyState(VK_CONTROL as i32) >= 0 {
                        a.org_cycle_todo(hwnd);
                    }
                    return 0;
                }
                WM_CHAR if wparam == 9 && !SUPPRESS.with(|f| f.get()) && a.tab_key(hwnd, GetKeyState(VK_SHIFT as i32) < 0) => return 0,
                WM_CHAR if wparam >= 32 && !(0xD800..0xE000).contains(&wparam) => {
                    let (s, e) = dialogs::edit_sel(hwnd);
                    TYPED.with(|t| t.set(Some((s, e, GetWindowTextLengthW(hwnd).max(0) as usize, wparam as u16))));
                    let r = DefSubclassProc(hwnd, msg, wparam, lparam);
                    TYPED.with(|t| t.set(None));
                    a.hint_typed(hwnd, wparam as u16);
                    return r;
                }
                _ => {}
            }
        }
        let wheel_delta = ((wparam >> 16) as u16) as i16;
        // A part of a notch (a precision touchpad) also with smooth scrolling
        // off: the controls themselves wait for a whole notch.
        if msg == WM_MOUSEWHEEL && (wparam & 0x0008) == 0 && (a.settings.smooth_scroll || wheel_delta % 120 != 0) {
            let is_preview = !a.preview().is_null() && hwnd == a.preview();
            let is_editor = hwnd == a.edit() || (!a.split_clone_edit.is_null() && hwnd == a.split_clone_edit);
            if (is_preview || is_editor) && a.start_smooth_wheel(hwnd, wheel_delta, is_preview) {
                return 0;
            }
        }
        if (msg == WM_VSCROLL || msg == WM_KEYDOWN) && a.smooth_scroll.is_active() {
            a.cancel_smooth_scroll();
        }
    }
    let r = DefSubclassProc(hwnd, msg, wparam, lparam);
    if msg == WM_CHAR && wparam >= 32 {
        // Half of a surrogate pair: the keys above leave it to the control.
        if let Some(a) = try_app() {
            a.hint_typed(hwnd, wparam as u16);
        }
    }
    if msg == WM_PAINT {
        if let Some(a) = try_app() {
            if hwnd == a.edit() {
                a.colored_painted = false;
            }
            a.paint_brackets(hwnd, std::ptr::null_mut());
        }
    }
    if msg == WM_MOUSEWHEEL {
        if let Some(a) = try_app() {
            if (wparam & 0x0008) != 0 {
                // MK_CONTROL: the control just zoomed itself.
                a.sync_zoom(hwnd);
            } else {
                a.sync_gutter();
            }
        }
    }
    if msg == WM_VSCROLL {
        if let Some(a) = try_app() {
            a.cancel_smooth_scroll();
            a.sync_gutter();
        }
    }
    r
}

/// The text rect of a preview in its client rect `rc`: `pad` above and under the
/// text, and at most `max_w` wide, centered. The padding under it keeps the last
/// block clear of the status bar when the preview scrolls to its end (issue #126).
fn preview_text_rect(mut rc: RECT, pad: i32, max_w: i32) -> RECT {
    let avail = rc.right - rc.left;
    let h_pad = if avail > max_w + pad * 2 { (avail - max_w) / 2 } else { pad };
    rc.left += h_pad;
    rc.top += pad;
    rc.right = (rc.right - h_pad).max(rc.left + 1);
    rc.bottom = (rc.bottom - pad).max(rc.top + 1);
    rc
}

/// The preview: Esc goes back to the editor, and Ctrl+wheel zooms the tab.
unsafe extern "system" fn preview_subclass(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _: usize, _: usize) -> LRESULT {
    if msg == WM_KEYDOWN && wparam as u16 == VK_ESCAPE {
        PostMessageW(GetParent(hwnd), WM_COMMAND, IDM_PREVIEW as usize, 0);
        return 0;
    }
    // The control copies on Ctrl+C and Ctrl+Insert by itself, without WM_COPY.
    let down = |k: u16| GetKeyState(k as i32) < 0;
    let copy_key = msg == WM_KEYDOWN && matches!(wparam as u16, VK_C | VK_INSERT) && down(VK_CONTROL) && !down(VK_SHIFT) && !down(VK_MENU);
    if (msg == WM_COPY || copy_key) && preview::copy_code(hwnd) {
        return 0;
    }
    if msg == WM_NCDESTROY {
        preview::forget(hwnd);
    }
    let r = edit_subclass(hwnd, msg, wparam, lparam, 0, 0);
    if msg == WM_PAINT {
        preview::paint_padding(hwnd);
    }
    r
}

unsafe extern "system" fn font_hook(dlg: HWND, msg: u32, wparam: WPARAM, _: LPARAM) -> usize {
    if msg == WM_INITDIALOG {
        theme::apply_dialog(dlg);
        return 1;
    }
    theme::dialog_color_msg(msg, wparam).map_or(0, |b| b as usize)
}

#[cfg(test)]
mod tests {
    use super::{bookmark_key_command, nav_key_target, save_guard, SaveGuard, MenuNav, MENU_COUNT, IDM_BOOKMARK_NEXT, IDM_BOOKMARK_PREV, IDM_BOOKMARK_TOGGLE};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_F2, VK_F3, VK_LEFT, VK_RIGHT};

    /// The indent precedence: the user's choice > .editorconfig > the
    /// detector > the saved default.
    #[test]
    fn indent_precedence_user_editorconfig_detector_default() {
        use super::{pick_indent, IndentSource};
        use crate::editorconfig::{parse, resolve_in};
        use crate::lines::IndentStyle;
        let ec = |t: &str| resolve_in(std::path::Path::new("/r/a.txt"), &[(std::path::PathBuf::from("/r"), parse(t))]);
        let spaces2 = ec("[*]\nindent_style = space\nindent_size = 2\n");
        let none = ec("");
        let spaces4 = IndentStyle { spaces: true, step: Some(4) };
        let det = Some(spaces4);
        let user = Some(IndentStyle::TABS);
        assert_eq!(pick_indent(user, &spaces2, det, IndentStyle::TABS), (IndentStyle::TABS, IndentSource::User));
        assert_eq!(pick_indent(None, &spaces2, Some(IndentStyle::TABS), IndentStyle::TABS), (IndentStyle { spaces: true, step: Some(2) }, IndentSource::EditorConfig));
        assert_eq!(pick_indent(None, &none, det, IndentStyle::TABS), (spaces4, IndentSource::Detected));
        assert_eq!(pick_indent(None, &none, None, IndentStyle::SPACES), (IndentStyle::SPACES, IndentSource::Default));
        // A size alone sharpens a detected space indent, and leaves tabs alone.
        let size3 = ec("[*]\nindent_size = 3\n");
        assert_eq!(pick_indent(None, &size3, det, IndentStyle::TABS), (IndentStyle { spaces: true, step: Some(3) }, IndentSource::EditorConfig));
        assert_eq!(pick_indent(None, &size3, Some(IndentStyle::TABS), IndentStyle::TABS), (IndentStyle::TABS, IndentSource::Detected));
    }

    /// Issue #126: the preview's text keeps the same padding under it as above
    /// it, so scrolled to the end the last block does not touch the status bar.
    #[test]
    fn preview_text_has_padding_above_and_under_it() {
        use windows_sys::Win32::Foundation::RECT;
        let narrow = super::preview_text_rect(RECT { left: 0, top: 0, right: 700, bottom: 500 }, 32, 920);
        assert_eq!((narrow.left, narrow.top, narrow.right, narrow.bottom), (32, 32, 668, 468));
        // A wide preview centers a 920 px column; the padding above and under stays 32 px.
        let wide = super::preview_text_rect(RECT { left: 0, top: 0, right: 1400, bottom: 800 }, 32, 920);
        assert_eq!((wide.left, wide.top, wide.right, wide.bottom), (240, 32, 1160, 768));
        // A preview lower than its padding keeps a text rect of 1 px, never an inverted one.
        let tiny = super::preview_text_rect(RECT { left: 0, top: 0, right: 50, bottom: 40 }, 32, 920);
        assert!(tiny.bottom > tiny.top && tiny.right > tiny.left);
    }

    #[test]
    fn f2_maps_to_bookmark_commands_in_the_editor() {
        assert_eq!(bookmark_key_command(VK_F2, false, false, false), Some(IDM_BOOKMARK_NEXT));
        assert_eq!(bookmark_key_command(VK_F2, false, true, false), Some(IDM_BOOKMARK_PREV));
        assert_eq!(bookmark_key_command(VK_F2, true, false, false), Some(IDM_BOOKMARK_TOGGLE));
        assert_eq!(bookmark_key_command(VK_F2, true, true, false), Some(IDM_BOOKMARK_TOGGLE));
    }

    #[test]
    fn f2_with_alt_and_other_keys_are_not_bookmark_commands() {
        assert_eq!(bookmark_key_command(VK_F2, false, false, true), None);
        assert_eq!(bookmark_key_command(VK_F2, true, false, true), None);
        assert_eq!(bookmark_key_command(VK_F3, false, false, false), None);
    }

    #[test]
    fn a_second_quick_left_steps_from_the_popup_that_opens_next() {
        // View (2) is open; the first Left asked for Edit (1). The second Left
        // reaches the closing loop and must ask for File (0), not Edit again.
        let state = MenuNav { current: 2, next: Some(1), from_keyboard: true, ..Default::default() };
        assert_eq!(nav_key_target(&state, VK_LEFT), Some(0));
        let state = MenuNav { current: 0, next: Some(1), on_popup_item: true, ..Default::default() };
        assert_eq!(nav_key_target(&state, VK_RIGHT), Some(2));
    }

    #[test]
    fn left_and_right_wrap_and_respect_submenus() {
        let first = MenuNav::default();
        assert_eq!(nav_key_target(&first, VK_LEFT), Some(MENU_COUNT - 1));
        assert_eq!(nav_key_target(&MenuNav { current: MENU_COUNT - 1, ..Default::default() }, VK_RIGHT), Some(0));
        assert_eq!(nav_key_target(&MenuNav { in_submenu: true, ..Default::default() }, VK_LEFT), None);
        assert_eq!(nav_key_target(&MenuNav { on_popup_item: true, ..Default::default() }, VK_RIGHT), None);
    }

    #[test]
    fn group_inserts_thousands_separators() {
        assert_eq!(super::group(0), "0");
        assert_eq!(super::group(999), "999");
        assert_eq!(super::group(1000), "1,000");
        assert_eq!(super::group(1234567), "1,234,567");
    }

    #[test]
    fn save_replaces_an_existing_file_and_leaves_no_temp() {
        let dir = crate::test_dir::TestDir::new("save");
        let path = dir.file("replace.txt");
        std::fs::write(&path, b"old content that is longer").unwrap();
        super::write_file(&path, b"new").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        assert!(!std::path::Path::new(&format!("{path}.{}.tmp", std::process::id())).exists());
    }

    #[test]
    fn save_keeps_the_hidden_attribute() {
        use std::os::windows::fs::MetadataExt;
        const HIDDEN: u32 = 0x2;
        let dir = crate::test_dir::TestDir::new("save");
        let path = dir.file("hidden.txt");
        std::fs::write(&path, b"old").unwrap();
        let mut perms_cmd = std::process::Command::new("attrib");
        assert!(perms_cmd.args(["+h", &path]).status().unwrap().success());
        super::write_file(&path, b"new").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        assert_ne!(std::fs::metadata(&path).unwrap().file_attributes() & HIDDEN, 0);
    }

    #[test]
    fn a_failed_staged_write_leaves_the_old_file() {
        let dir = crate::test_dir::TestDir::new("save");
        let path = dir.file("diskfull.txt");
        std::fs::write(&path, b"precious").unwrap();
        let full = std::io::Error::new(std::io::ErrorKind::StorageFull, "disk full");
        // The copy was made, then its write failed.
        let r = super::write_file_with(&path, b"new", |t| std::fs::File::create(t), |_, _| Err(full), |_, _| unreachable!());
        assert!(r.is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"precious");
        assert!(!std::path::Path::new(&format!("{path}.{}.tmp", std::process::id())).exists());
    }

    #[test]
    fn a_staged_copy_that_cannot_be_made_falls_back_to_a_write_in_place() {
        // Any kind of create error, not only access denied: a name too long, a share.
        for kind in [std::io::ErrorKind::InvalidFilename, std::io::ErrorKind::PermissionDenied, std::io::ErrorKind::Other] {
            let dir = crate::test_dir::TestDir::new("save");
            let path = dir.file("nocopy.txt");
            std::fs::write(&path, b"old").unwrap();
            let r = super::write_file_with(&path, b"new", |_| Err::<std::fs::File, _>(std::io::Error::from(kind)), |_, _| unreachable!(), |_, _| unreachable!());
            assert!(r.is_ok(), "{kind:?}");
            assert_eq!(std::fs::read(&path).unwrap(), b"new", "{kind:?}");
        }
    }

    #[test]
    fn a_new_file_is_saved_through_the_staged_copy_and_leaves_no_temp() {
        let dir = crate::test_dir::TestDir::new("save");
        let path = dir.file("newfile.txt");
        let _ = std::fs::remove_file(&path);
        let tmp = format!("{path}.{}.tmp", std::process::id());
        let _ = std::fs::remove_file(&tmp);
        super::write_file(&path, b"exact bytes").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"exact bytes");
        assert!(!std::path::Path::new(&tmp).exists());
    }

    #[test]
    fn a_failed_new_file_write_leaves_no_target_and_no_temp() {
        let dir = crate::test_dir::TestDir::new("save");
        let path = dir.file("newfile-fail.txt");
        let _ = std::fs::remove_file(&path);
        let tmp = format!("{path}.{}.tmp", std::process::id());
        let _ = std::fs::remove_file(&tmp);
        let msg = std::io::Error::new(std::io::ErrorKind::StorageFull, "disk full");
        let r = super::write_file_with(&path, b"new", |t| std::fs::File::create(t), |_, _| Err(msg), |_, _| unreachable!());
        assert!(r.is_err());
        assert!(!std::path::Path::new(&path).exists());
        assert!(!std::path::Path::new(&tmp).exists());
    }

    #[test]
    fn a_failed_swap_returns_the_error_and_never_truncates_the_old_file() {
        let dir = crate::test_dir::TestDir::new("save");
        let path = dir.file("swapfail.txt");
        std::fs::write(&path, b"precious longer old content").unwrap();
        let swap = std::io::Error::other("swap failed");
        let r = super::write_file_with(
            &path,
            b"new",
            |t| std::fs::File::create(t),
            |mut f, bytes| {
                use std::io::Write;
                f.write_all(bytes)?;
                f.sync_all()
            },
            |_, _| Err(swap),
        );
        assert!(r.is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"precious longer old content");
        assert!(!std::path::Path::new(&format!("{path}.{}.tmp", std::process::id())).exists());
    }

    #[test]
    fn a_nul_in_the_file_does_not_cut_the_text_in_the_editor() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, ES_MULTILINE, WS_POPUP};
        let class = super::wide("Edit");
        let e = unsafe { CreateWindowExW(0, class.as_ptr(), std::ptr::null(), WS_POPUP | ES_MULTILINE as u32, 0, 0, 100, 100, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null()) };
        assert!(!e.is_null());
        let mut text: Vec<u16> = "ab\0cd".encode_utf16().collect();
        super::nul_to_space(&mut text);
        super::set_edit_text(e, &text);
        assert_eq!(super::get_edit_text(e), "ab cd".encode_utf16().collect::<Vec<_>>());
        unsafe { DestroyWindow(e) };
    }

    #[test]
    fn encoding_switch_on_a_saved_text_marks_modified() {
        // The status-bar encoding switch only changes Doc::encoding. The
        // EDIT control is what close/save-title reads (EM_GETMODIFY), and
        // hist.modified() is what undo restores it from, so both must be
        // told the save point is gone. A same-encoding switch is a no-op in
        // set_active_encoding and must leave a clean tab clean.
        use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, ES_MULTILINE, WS_POPUP};
        const EM_GETMODIFY: u32 = 0x00B8;
        const EM_SETMODIFY: u32 = 0x00B9;
        use windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW;
        let class = super::wide("Edit");
        let e = unsafe { CreateWindowExW(0, class.as_ptr(), std::ptr::null(), WS_POPUP | ES_MULTILINE as u32, 0, 0, 100, 100, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) };
        assert!(!e.is_null());
        let text: Vec<u16> = "hello".encode_utf16().collect();
        super::set_edit_text(e, &text);
        unsafe { SendMessageW(e, EM_SETMODIFY, 0, 0) };
        let mut hist = super::undo::History::default();
        hist.reset();
        assert!(!hist.modified());
        // One different-encoding switch, as set_active_encoding now does it.
        hist.forget_saved();
        unsafe { SendMessageW(e, EM_SETMODIFY, 1, 0) };
        assert_ne!(unsafe { SendMessageW(e, EM_GETMODIFY, 0, 0) }, 0);
        assert!(hist.modified(), "undo to the new text must not clear the encoding change");
        // Save writes the new encoding and clears both flags again.
        hist.mark_saved();
        unsafe { SendMessageW(e, EM_SETMODIFY, 0, 0) };
        assert_eq!(unsafe { SendMessageW(e, EM_GETMODIFY, 0, 0) }, 0);
        assert!(!hist.modified());
        unsafe { DestroyWindow(e) };
    }

    #[test]
    fn same_file_sees_through_case_and_dots() {
        let dir = crate::test_dir::TestDir::new("same-file");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let at = |n: &str| dir.join(n).to_string_lossy().into_owned();
        std::fs::write(at("a.bin"), b"a").unwrap();
        std::fs::write(at("b.bin"), b"b").unwrap();
        assert!(super::same_file(&at("a.bin"), &at("A.BIN")));
        assert!(super::same_file(&at("a.bin"), &at(r"sub\..\a.bin")));
        assert!(!super::same_file(&at("a.bin"), &at("b.bin")));
        assert!(!super::same_file(&at("a.bin"), &at("missing.bin")));
    }

    #[test]
    fn save_guard_asks_only_when_the_disk_moved() {
        use std::time::{Duration, UNIX_EPOCH};
        let t0 = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let before = Some((t0, 10u64));
        assert_eq!(save_guard(before, before), SaveGuard::Unchanged);
        // Another program rewrote the file: a later time, or a new length.
        assert_eq!(save_guard(before, Some((t0 + Duration::from_secs(1), 10))), SaveGuard::Changed(false));
        assert_eq!(save_guard(before, Some((t0, 11))), SaveGuard::Changed(false));
        // Deleted or moved away: prompt, but there is nothing to reload.
        assert_eq!(save_guard(before, None), SaveGuard::Changed(true));
        // No stamp remembered: a chosen Save As path is never second-guessed.
        assert_eq!(save_guard(None, before), SaveGuard::Unchanged);
        assert_eq!(save_guard(None, None), SaveGuard::Unchanged);
    }

    #[test]
    fn failed_flush_keeps_dirty_state_and_successful_flush_commits_it() {
        // Exercises the real flush_session path against a hidden EDIT control.
        // A read-only session dir makes save_snapshot_to fail: the rev must not
        // advance and the session must stay dirty so the timer retries. After
        // the dir is writable again, the same flush commits both fields.
        use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, ES_MULTILINE, WS_POPUP};
        const EM_GETMODIFY: u32 = 0x00B8;
        use windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW;
        let class = super::wide("Edit");
        let e = unsafe { CreateWindowExW(0, class.as_ptr(), std::ptr::null(), WS_POPUP | ES_MULTILINE as u32, 0, 0, 100, 100, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) };
        assert!(!e.is_null());
        let mut hist = super::undo::History::default();
        hist.reset();
        let doc = super::Doc { edit: e, kind: super::DocKind::Text, preview: std::ptr::null_mut(), image_view: std::ptr::null_mut(), image_kind: None, table_view: std::ptr::null_mut(), pdf_view: std::ptr::null_mut(), docx_doc: None, image_hex_readonly: false, binary_readonly: false, gate: std::ptr::null_mut(), pending_gate: None, large_mode: false, encoding: super::Encoding::Utf8, path: None, zoom: 100, details: Vec::new(), shadow: "unsaved draft".encode_utf16().collect(), hist, bookmarks: super::bookmarks::Bookmarks::default(), brackets: None, disk_stamp: None, follow_tail: false, rev: 7, session_id: 424242, saved_session_rev: 3, saved_top_line: None, indent: crate::lines::IndentStyle::TABS, indent_source: super::IndentSource::Default, indent_rev: 0, ec: Default::default(), pmap: Default::default() };
        super::set_edit_text(e, &"unsaved draft".encode_utf16().collect::<Vec<u16>>());
        unsafe { SendMessageW(e, EM_GETMODIFY, 0, 0) };
        let mut app = super::App::from_raw_parts_for_test(vec![doc]);
        app.session_dirty = true;
        let base = crate::test_dir::TestDir::new("flush");
        let ro = base.join("ro");
        std::fs::create_dir_all(&ro).unwrap();
        // A file where the session dir should be makes create_dir_all fail.
        let blocked = base.join("blocked");
        std::fs::write(&blocked, b"x").unwrap();
        app.flush_session_inner(Some(&blocked));
        assert_eq!(app.docs[0].saved_session_rev, 3, "failed flush must not advance saved_session_rev");
        assert!(app.session_dirty, "failed flush must keep session_dirty for retry");
        app.flush_session_inner(Some(&ro));
        assert_eq!(app.docs[0].saved_session_rev, 7, "successful flush advances saved_session_rev");
        assert!(!app.session_dirty, "successful flush clears session_dirty");
        let loaded = super::session::load_snapshot_from(&ro).expect("manifest saved");
        assert_eq!(loaded.tabs.len(), 1);
        assert_eq!(super::session::read_buffer(&ro, &super::session::buffer_filename(424242)).as_deref(), Some("unsaved draft"));
        unsafe { DestroyWindow(e) };
    }

    #[test]
    fn pin_toggle_and_focus_sync_update_the_pinned_set() {
        let mut hist = super::undo::History::default();
        hist.reset();
        let doc = super::Doc { edit: std::ptr::null_mut(), kind: super::DocKind::Text, preview: std::ptr::null_mut(), image_view: std::ptr::null_mut(), image_kind: None, table_view: std::ptr::null_mut(), pdf_view: std::ptr::null_mut(), docx_doc: None, image_hex_readonly: false, binary_readonly: false, gate: std::ptr::null_mut(), pending_gate: None, large_mode: false, encoding: super::Encoding::Utf8, path: Some(r"C:\Notes\Todo.txt".into()), zoom: 100, details: Vec::new(), shadow: Vec::new(), hist, bookmarks: super::bookmarks::Bookmarks::default(), brackets: None, disk_stamp: None, follow_tail: false, rev: 0, session_id: 1, saved_session_rev: 0, saved_top_line: None, indent: crate::lines::IndentStyle::TABS, indent_source: super::IndentSource::Default, indent_rev: 0, ec: Default::default(), pmap: Default::default() };
        let mut app = super::App::from_raw_parts_for_test(vec![doc]);
        use super::jumplist::PinToggle;
        assert!(!app.active_pinned());

        // A toggle that pins: the key goes in, the generation moves on.
        app.pending_pin_path = Some(r"C:\Notes\Todo.txt".into());
        let g0 = app.pin_gen;
        app.pin_toggled(Some(PinToggle::Pinned));
        assert!(app.active_pinned() && app.pending_pin_path.is_none() && app.pin_gen != g0);

        // A result with nothing pending changes nothing.
        app.pin_toggled(Some(PinToggle::Unpinned));
        assert!(app.active_pinned());

        // A failed toggle keeps the state.
        app.pending_pin_path = Some(r"C:\Notes\Todo.txt".into());
        app.pin_toggled(None);
        assert!(app.active_pinned());

        // A query that started before a toggle is stale: dropped.
        app.pin_sync_running = true;
        let stale = app.pin_gen.wrapping_sub(1);
        app.pins_listed(stale, Some(std::collections::HashSet::new()));
        assert!(app.active_pinned() && !app.pin_sync_running);

        // A current query replaces the set (unpinned on the taskbar).
        app.pin_sync_running = true;
        app.pins_listed(app.pin_gen, Some(std::collections::HashSet::new()));
        assert!(!app.active_pinned() && !app.pin_sync_running);

        // A failed query keeps the set.
        app.pinned_paths.insert(super::jumplist::pin_key("c:/notes/TODO.txt"));
        app.pins_listed(app.pin_gen, None);
        assert!(app.active_pinned());

        // A toggle that unpins: the key goes out.
        app.pending_pin_path = Some(r"C:\Notes\Todo.txt".into());
        app.pin_toggled(Some(PinToggle::Unpinned));
        assert!(!app.active_pinned() && app.pinned_paths.is_empty());
    }

    #[test]
    fn save_creates_a_new_file() {
        let dir = crate::test_dir::TestDir::new("save");
        let path = dir.file("fresh.txt");
        let _ = std::fs::remove_file(&path);
        super::write_file(&path, b"hello").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"hello");
    }
}

#[cfg(test)]
mod viewer_routing_tests {
    use super::*;

    #[test]
    fn routes_all_document_and_media_formats() {
        assert_eq!(route_doc_kind("report.pdf"), DocKind::Pdf);
        assert_eq!(route_doc_kind("data.csv"), DocKind::Csv);
        assert_eq!(route_doc_kind("data.TSV"), DocKind::Csv);
        assert_eq!(route_doc_kind("letter.rtf"), DocKind::Rtf);
        assert_eq!(route_doc_kind("memo.docx"), DocKind::Docx);
        assert_eq!(route_doc_kind("budget.xlsx"), DocKind::Spreadsheet);
        assert_eq!(route_doc_kind("legacy.xls"), DocKind::Spreadsheet);
        assert_eq!(route_doc_kind("binary.xlsb"), DocKind::Spreadsheet);
        assert_eq!(route_doc_kind("calc.ods"), DocKind::Spreadsheet);
        assert_eq!(route_doc_kind("bundle.zip"), DocKind::Zip);
        assert_eq!(route_doc_kind("README.md"), DocKind::Markdown);
        assert_eq!(route_doc_kind("notes.txt"), DocKind::Text);
        assert!(matches!(route_doc_kind("photo.png"), DocKind::Image(image_view::ImageKind::Raster(_))));
        assert!(matches!(route_doc_kind("icon.svg"), DocKind::Image(image_view::ImageKind::Svg)));
    }

    #[test]
    fn gutter_line_number_formatter_matches_to_string() {
        for n in [1usize, 2, 9, 10, 42, 99, 100, 999, 1000, 12345, 1000000, usize::MAX] {
            let mut buf = [0u16; 20];
            let got = fmt_u32_u16(n, &mut buf);
            let expect: Vec<u16> = n.to_string().encode_utf16().collect();
            assert_eq!(got, expect.as_slice(), "formatter mismatch");
        }
        let mut buf = [0u16; 20];
        assert_eq!(fmt_u32_u16(0, &mut buf), [b'0' as u16].as_slice());
        let mut buf = [0u16; 20];
        assert_eq!(fmt_u32_u16(1, &mut buf), [b'1' as u16].as_slice());
    }


}

#[cfg(test)]
mod tooltip_tests {
    use super::*;

    /// "Ctrl+Shift+M" as an accelerator entry's (flags, key).
    fn parse_key(s: &str) -> (u8, u16) {
        let mut flags = FVIRTKEY;
        let mut key = 0;
        for part in s.split('+') {
            match part {
                "Ctrl" => flags |= FCONTROL,
                "Shift" => flags |= FSHIFT,
                "Alt" => flags |= FALT,
                k if k.len() == 1 => key = k.as_bytes()[0].to_ascii_uppercase() as u16,
                k => panic!("unknown key {k:?} in {s:?}"),
            }
        }
        (flags, key)
    }

    /// Each shortcut that a chrome tooltip shows is a real key: an entry of the
    /// accelerator table for the command that the button runs, or for a menu
    /// its access key in each language (WM_SYSCOMMAND SC_KEYMENU opens it).
    #[test]
    fn tooltip_shortcuts_match_the_accelerator_table() {
        let table = accel_list();
        let mut checked = 0;
        for hit in TIP_BUTTONS {
            let Some(key) = chrome::tip_shortcut(&i18n::EN, hit) else { continue };
            checked += 1;
            if let Hit::Menu(i) = hit {
                for lang in i18n::ALL {
                    let s = i18n::strings_for(lang);
                    let key = chrome::menu_key(s, i).unwrap_or_else(|| panic!("{lang:?}: menu {i} has no access key"));
                    assert_eq!(chrome::tip_shortcut(s, hit), Some(format!("Alt+{key}")), "{lang:?}");
                }
                continue;
            }
            let cmd = match hit {
                Hit::Pane => IDM_FOLDER_PANE,
                Hit::NewTab => IDM_NEW,
                Hit::TabClose(_) => IDM_CLOSE_TAB,
                Hit::Preview => IDM_PREVIEW,
                // Quick open, then the > of the commands.
                Hit::CommandSearch => IDM_QUICK_OPEN,
                h => panic!("{h:?} shows {key:?}: add its command to this test"),
            };
            let (flags, vk) = parse_key(key.trim_end_matches(", >"));
            assert!(table.contains(&(flags, vk, cmd)), "{hit:?}: {key:?} is not the accelerator of command {cmd}");
        }
        assert_eq!(checked, 8, "Pane, New tab, Close tab, File, Edit, View, Command search and the mode button show a shortcut");
        for hit in [Hit::TabList, Hit::AutoComplete, Hit::WordWrap, Hit::LineNumbers, Hit::SplitView, Hit::Pin, Hit::DefaultApp, Hit::Menu(SETTINGS_MENU)] {
            assert_eq!(chrome::tip_shortcut(&i18n::EN, hit), None, "{hit:?} has no shortcut of its own");
        }
    }
}
