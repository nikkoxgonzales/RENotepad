//! Dialogs. Find/Replace are built from in-memory templates, so they can be
//! themed dark (comdlg's can't be). Message boxes, Go to line and About are
//! Windows 11 content dialogs (`content_dialog`).

use crate::{theme, wide};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{DeleteObject, DrawTextW, GetDC, ReleaseDC, SelectObject, DT_CALCRECT, DT_SINGLELINE, DT_WORDBREAK, HDC, HFONT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{EM_GETSEL, EM_SETSEL};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, IsWindowEnabled, SetFocus, VK_BACK, VK_CONTROL, VK_DELETE, VK_LEFT, VK_MENU, VK_RIGHT, VK_SHIFT};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const BUTTON: u16 = 0x0080;
pub const EDIT: u16 = 0x0081;
pub const STATIC: u16 = 0x0082;
pub const COMBOBOX: u16 = 0x0085;

pub const SS_NOTIFY: u32 = 0x100;
pub const STN_CLICKED: u32 = 0;
/// Labels for caption-less checkboxes/radios use id + LABEL_OFFSET.
pub const LABEL_OFFSET: u16 = 100;

/// DLGTEMPLATE + DLGITEMTEMPLATEs, in the dialog font at 9 pt.
pub struct Template {
    words: Vec<u16>,
    count: u16,
    /// Each item for the layout tests: text, x, y, cx, cy.
    #[cfg(test)]
    items: Vec<(String, [i16; 4])>,
    #[cfg(test)]
    size: (i16, i16),
}

impl Template {
    pub fn new(title: &str, extra_style: u32, cx: i16, cy: i16) -> Template {
        let style = DS_SETFONT as u32 | DS_MODALFRAME as u32 | WS_POPUP | WS_CAPTION | WS_SYSMENU | extra_style;
        let mut t = Template {
            words: Vec::new(),
            count: 0,
            #[cfg(test)]
            items: Vec::new(),
            #[cfg(test)]
            size: (cx, cy),
        };
        t.dword(style);
        t.dword(0);
        t.words.push(0); // item count, patched in build()
        for v in [0i16, 0, cx, cy] {
            t.words.push(v as u16);
        }
        t.words.push(0); // no menu
        t.words.push(0); // default class
        t.string(title);
        t.words.push(9);
        t.string(theme::dialog_face());
        t
    }

    fn dword(&mut self, v: u32) {
        self.words.push(v as u16);
        self.words.push((v >> 16) as u16);
    }

    fn string(&mut self, s: &str) {
        self.words.extend(s.encode_utf16());
        self.words.push(0);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn item(&mut self, class: u16, text: &str, id: u16, style: u32, x: i16, y: i16, cx: i16, cy: i16) -> &mut Self {
        self.any_item(&[0xFFFF, class], text, id, style, [x, y, cx, cy])
    }

    /// An item of a window class with a name, for example SysListView32.
    pub fn class_item(&mut self, class: &str, id: u16, style: u32, at: [i16; 4]) -> &mut Self {
        self.any_item(&wide(class), "", id, style, at)
    }

    fn any_item(&mut self, class: &[u16], text: &str, id: u16, style: u32, at: [i16; 4]) -> &mut Self {
        #[cfg(test)]
        self.items.push((text.to_string(), at));
        if self.words.len() % 2 == 1 {
            self.words.push(0);
        }
        self.dword(WS_CHILD | WS_VISIBLE | style);
        self.dword(0);
        self.words.extend(at.map(|v| v as u16));
        self.words.push(id);
        self.words.extend_from_slice(class);
        self.string(text);
        self.words.push(0);
        self.count += 1;
        self
    }

    pub fn label(&mut self, text: &str, x: i16, y: i16, cx: i16, cy: i16) -> &mut Self {
        self.item(STATIC, text, 0xFFFF, 0, x, y, cx, cy)
    }

    pub fn button_sized(&mut self, text: &str, id: u16, default: bool, x: i16, y: i16, cx: i16) -> &mut Self {
        let style = WS_TABSTOP | if default { BS_DEFPUSHBUTTON as u32 } else { BS_PUSHBUTTON as u32 };
        self.item(BUTTON, text, id, style, x, y, cx, 14)
    }

    /// Checkbox or radio with a separate clickable label (themed check text ignores
    /// dialog colors in dark mode).
    #[allow(clippy::too_many_arguments)]
    pub fn check(&mut self, text: &str, id: u16, radio: bool, group: bool, x: i16, y: i16, cx: i16) -> &mut Self {
        let kind = if radio { BS_AUTORADIOBUTTON } else { BS_AUTOCHECKBOX } as u32;
        let style = kind | WS_TABSTOP | if group { WS_GROUP } else { 0 };
        self.item(BUTTON, "", id, style, x, y, 10, 10);
        self.item(STATIC, text, id + LABEL_OFFSET, SS_NOTIFY, x + 12, y + 1, cx - 12, 9)
    }

    /// Bytes for DialogBoxIndirectParam, DWORD-aligned as the API requires.
    pub fn build(&self) -> Vec<u32> {
        let mut w = self.words.clone();
        w[4] = self.count;
        if w.len() % 2 == 1 {
            w.push(0);
        }
        w.as_chunks::<2>().0.iter().map(|c| c[0] as u32 | (c[1] as u32) << 16).collect()
    }
}

/// Measures texts for a `Template` in its dialog units, so that a layout grows with
/// the text of a language.
pub struct Ruler {
    hdc: HDC,
    /// At each usual scale: the dialog font, the title font of Setup, the width of 4 units in px.
    scales: Vec<(HFONT, HFONT, i32)>,
}

impl Ruler {
    pub fn new() -> Ruler {
        unsafe {
            let hdc = GetDC(std::ptr::null_mut());
            // A unit is a whole number of px, so it is not equally wide at each scale.
            let scales = [96, 120, 144, 168, 192]
                .map(|dpi| {
                    let font = theme::font(theme::dialog_face(), 12, dpi);
                    let base = (Ruler::px(hdc, font, "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz") / 26 + 1) / 2;
                    (font, theme::font_weight(theme::ui_face(), 20, dpi, 600), base.max(1))
                })
                .to_vec();
            Ruler { hdc, scales }
        }
    }

    fn px(hdc: HDC, font: HFONT, text: &str) -> i32 {
        let w = wide(text);
        let mut r: RECT = unsafe { std::mem::zeroed() };
        unsafe {
            let old = SelectObject(hdc, font);
            DrawTextW(hdc, w.as_ptr(), -1, &mut r, DT_CALCRECT | DT_SINGLELINE);
            SelectObject(hdc, old);
        }
        r.right
    }

    fn units(&self, text: &str, title: bool) -> i16 {
        let need = |&(font, big, base): &(HFONT, HFONT, i32)| (Ruler::px(self.hdc, if title { big } else { font }, text) * 4 + base - 1) / base;
        self.scales.iter().map(need).max().unwrap_or(0) as i16
    }

    /// The width of a label.
    pub fn text(&self, text: &str) -> i16 {
        self.units(text, false) + 1
    }

    /// The width of a label in the title font of Setup.
    pub fn title(&self, text: &str) -> i16 {
        self.units(text, true) + 1
    }

    /// The width of a button: `min`, or more for a long text.
    pub fn button(&self, text: &str, min: i16) -> i16 {
        min.max(self.text(text) + 10)
    }

    /// The width of a `Template::check` with its box: `min`, or more for a long text.
    pub fn check(&self, text: &str, min: i16) -> i16 {
        min.max(self.text(text) + 12)
    }

    /// The lines of a label that wraps at `width` units. A line is 8 units high.
    pub fn lines(&self, text: &str, width: i16) -> i16 {
        let w = wide(text);
        let count = |&(font, _, base): &(HFONT, HFONT, i32)| unsafe {
            let old = SelectObject(self.hdc, font);
            let mut one: RECT = std::mem::zeroed();
            DrawTextW(self.hdc, w.as_ptr(), -1, &mut one, DT_CALCRECT | DT_SINGLELINE);
            let mut all = RECT { right: width as i32 * base / 4, ..std::mem::zeroed() };
            DrawTextW(self.hdc, w.as_ptr(), -1, &mut all, DT_CALCRECT | DT_WORDBREAK);
            SelectObject(self.hdc, old);
            all.bottom / one.bottom.max(1)
        };
        self.scales.iter().map(count).max().unwrap_or(1) as i16
    }
}

impl Drop for Ruler {
    fn drop(&mut self) {
        unsafe {
            for (font, big, _) in &self.scales {
                DeleteObject(*font);
                DeleteObject(*big);
            }
            ReleaseDC(std::ptr::null_mut(), self.hdc);
        }
    }
}

/// Panics when a text of `t` is cut, or when two items overlap. `big` is the text
/// in the title font of Setup.
#[cfg(test)]
pub fn assert_layout_fits(t: &Template, big: &str, what: &str) {
    let ruler = Ruler::new();
    let (cx, cy) = t.size;
    for (i, (text, [x, y, w, h])) in t.items.iter().enumerate() {
        assert!(*x >= 0 && *y >= 0 && x + w <= cx && y + h <= cy, "{what}: {text:?} leaves the dialog");
        let need = if text == big { ruler.title(text) } else { ruler.text(text) };
        let lines = if text != big && need > *w { ruler.lines(text, *w) } else { 1 };
        assert!(need <= *w || lines > 1 && lines * 8 <= *h, "{what}: {text:?} needs {need} units or {lines} lines, it has {w} x {h}");
        for (other, [ox, oy, ow, oh]) in &t.items[i + 1..] {
            // A combo box has the height of its open list.
            let (h, oh) = ((*h).min(if *h == 90 { 14 } else { *h }), (*oh).min(if *oh == 90 { 14 } else { *oh }));
            assert!(x + w <= *ox || ox + ow <= *x || y + h <= *oy || oy + oh <= *y, "{what}: {text:?} and {other:?} overlap");
        }
    }
}

pub fn hinstance() -> windows_sys::Win32::Foundation::HINSTANCE {
    unsafe { GetModuleHandleW(std::ptr::null()) }
}

pub fn center_on_owner(dlg: HWND) {
    unsafe {
        let owner = GetWindow(dlg, GW_OWNER);
        if owner.is_null() {
            return;
        }
        let (mut o, mut d): (RECT, RECT) = (std::mem::zeroed(), std::mem::zeroed());
        GetWindowRect(owner, &mut o);
        GetWindowRect(dlg, &mut d);
        let x = o.left + ((o.right - o.left) - (d.right - d.left)) / 2;
        let y = o.top + ((o.bottom - o.top) - (d.bottom - d.top)) / 3;
        SetWindowPos(dlg, std::ptr::null_mut(), x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER);
    }
}

/// Toggle a checkbox/radio when its separate label is clicked.
pub fn forward_label_click(dlg: HWND, id: u16, code: u32) -> bool {
    if code == STN_CLICKED && id > LABEL_OFFSET && id != 0xFFFF {
        unsafe {
            let target = GetDlgItem(dlg, (id - LABEL_OFFSET) as i32);
            if !target.is_null() && theme::is_check_or_radio(target) && IsWindowEnabled(target) != 0 {
                SendMessageW(target, BM_CLICK, 0, 0);
                return true;
            }
        }
    }
    false
}

/// Alt+letter on a separate check/radio label: click the box, as Windows does
/// for a normal checkbox caption. Call from the message loop before IsDialogMessage.
pub fn check_mnemonic(dlg: HWND, msg: &MSG) -> bool {
    if msg.message != WM_SYSCHAR {
        return false;
    }
    let key = char::from_u32(msg.wParam as u32).map(|c| c.to_lowercase().next().unwrap_or(c));
    unsafe {
        let mut child = GetWindow(dlg, GW_CHILD);
        while !child.is_null() {
            let id = GetDlgCtrlID(child) as u16;
            if id > LABEL_OFFSET && id != 0xFFFF {
                let target = GetDlgItem(dlg, (id - LABEL_OFFSET) as i32);
                if !target.is_null() && theme::is_check_or_radio(target) && IsWindowEnabled(target) != 0 {
                    let text = get_text(child);
                    let hot = text.split('&').nth(1).and_then(|s| s.chars().next()).map(|c| c.to_lowercase().next().unwrap_or(c));
                    if hot.is_some() && hot == key {
                        SetFocus(target);
                        SendMessageW(target, BM_CLICK, 0, 0);
                        return true;
                    }
                }
            }
            child = GetWindow(child, GW_HWNDNEXT);
        }
    }
    false
}

pub fn get_text(hwnd: HWND) -> String {
    unsafe {
        let n = GetWindowTextLengthW(hwnd);
        let mut buf = vec![0u16; n as usize + 1];
        let got = GetWindowTextW(hwnd, buf.as_mut_ptr(), n + 1);
        String::from_utf16_lossy(&buf[..got.max(0) as usize])
    }
}

pub fn set_text(hwnd: HWND, s: &str) {
    let w = wide(s);
    unsafe { SetWindowTextW(hwnd, w.as_ptr()) };
}

// ---------------------------------------------------------------- word delete

/// The character that the keyboard sends for Ctrl+Backspace. An EDIT types it.
pub const CTRL_BACKSPACE_CHAR: WPARAM = 0x7F;

/// Ctrl+Backspace is Some(false), Ctrl+Delete Some(true). Not with Shift, and not
/// with Alt: AltGr is Ctrl+Alt.
pub fn word_key(msg: u32, wparam: WPARAM) -> Option<bool> {
    let down = |vk: u16| unsafe { GetKeyState(vk as i32) } < 0;
    let forward = match wparam as u16 {
        VK_BACK => false,
        VK_DELETE => true,
        _ => return None,
    };
    (msg == WM_KEYDOWN && down(VK_CONTROL) && !down(VK_SHIFT) && !down(VK_MENU)).then_some(forward)
}

pub fn edit_sel(edit: HWND) -> (usize, usize) {
    let (mut s, mut e) = (0u32, 0u32);
    unsafe { SendMessageW(edit, EM_GETSEL, &mut s as *mut u32 as usize, &mut e as *mut u32 as isize) };
    (s as usize, e as usize)
}

/// What a word key takes away in `edit`: the selection, or the text up to the word
/// stop. The control itself finds the stop, with its own Ctrl+Left or Ctrl+Right,
/// so the caret can move. Only for a window procedure of `edit`, while Ctrl is down.
pub unsafe fn word_key_range(edit: HWND, forward: bool) -> Option<(usize, usize)> {
    let (s, e) = edit_sel(edit);
    if s != e {
        return Some((s, e));
    }
    // In right-to-left reading the control itself swaps the two keys: Left goes on in the text.
    let rtl = GetWindowLongW(edit, GWL_EXSTYLE) as u32 & WS_EX_RTLREADING != 0;
    DefSubclassProc(edit, WM_KEYDOWN, if forward != rtl { VK_RIGHT } else { VK_LEFT } as usize, 1);
    let stop = edit_sel(edit).0;
    crate::app::with_edit_text(edit, |t| crate::lines::word_range(t, s, stop, forward))
}

/// Ctrl+Backspace and Ctrl+Delete in a single-line text box.
pub fn add_word_keys(edit: HWND) {
    unsafe { SetWindowSubclass(edit, Some(word_keys_proc), 2, 0) };
}

unsafe extern "system" fn word_keys_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _: usize, _: usize) -> LRESULT {
    if msg == WM_CHAR && wparam == CTRL_BACKSPACE_CHAR {
        return 0;
    }
    if let Some(forward) = word_key(msg, wparam) {
        if let Some((s, e)) = word_key_range(hwnd, forward) {
            // A Backspace on the selection: one step for the box's own undo.
            SendMessageW(hwnd, EM_SETSEL, s, e as isize);
            DefSubclassProc(hwnd, WM_CHAR, VK_BACK as usize, 1);
        }
        return 0;
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}

// ---------------------------------------------------------------- Windows 11 dialogs

use crate::content_dialog::{self, Input, Slider, Spec, ID_SLIDER_RESET};

/// Replacement for MessageBox in the Windows 11 style. `buttons` are (caption, id);
/// the first is the accent button and has the focus.
pub fn message_box(owner: HWND, title: &str, text: &str, buttons: &[(&str, i32)]) -> i32 {
    content_dialog::show(owner, &Spec { title, text, buttons, icon: false, input: None, slider: None, link: None }).id
}

/// Windows 11 content dialog with a clickable link above the button bar.
pub fn message_box_with_link(owner: HWND, title: &str, text: &str, link: (&str, &str), buttons: &[(&str, i32)]) -> i32 {
    content_dialog::show(owner, &Spec { title, text, buttons, icon: false, input: None, slider: None, link: Some(link) }).id
}

/// Windows 11 content dialog with a live-preview Opacity slider (40%..=100%),
/// a Reset (100%) button, and OK / Cancel. Returns `Some(opacity)` on OK.
pub fn opacity_slider(owner: HWND, current: i32, on_change: &dyn Fn(i32)) -> Option<i32> {
    let tr = crate::i18n::tr();
    let spec = Spec {
        title: tr.dlg_opacity_title,
        text: tr.dlg_opacity_desc,
        buttons: &[
            (tr.dlg_ok, IDOK),
            (tr.dlg_opacity_reset, ID_SLIDER_RESET),
            (tr.dlg_cancel, IDCANCEL),
        ],
        icon: false,
        input: None,
        slider: Some(Slider {
            min: crate::settings::OPACITY_MIN,
            max: crate::settings::OPACITY_MAX,
            value: crate::settings::clamp_opacity(current),
            reset_value: crate::settings::OPACITY_MAX,
            on_change,
        }),
        link: None,
    };
    let answer = content_dialog::show(owner, &spec);
    (answer.id == IDOK).then_some(crate::settings::clamp_opacity(answer.slider_value))
}

/// Returns the 1-based line the user asked for.
pub fn goto_line(owner: HWND, current: u32, max: u32) -> Option<u32> {
    let tr = crate::i18n::tr();
    let check = |s: &str| match s.trim().parse::<u32>() {
        Ok(n) if n >= 1 && n <= max => Ok(()),
        _ => Err(tr.dlg_goto_err.to_string()),
    };
    let current = current.to_string();
    let spec = Spec {
        title: tr.dlg_goto_title,
        text: tr.dlg_goto_label,
        buttons: &[(tr.dlg_goto_ok, IDOK), (tr.dlg_cancel, IDCANCEL)],
        icon: false,
        input: Some(Input { text: &current, numeric: true, password: false, check: &check }),
        slider: None,
        link: None,
    };
    let answer = content_dialog::show(owner, &spec);
    if answer.id == IDOK { answer.input.trim().parse().ok() } else { None }
}

/// The answer id of the New image dialog's Transparent button.
const ID_TRANSPARENT: i32 = 1002;

/// Parses "1280 x 720" (also "1280x720", "1280 720", "1280, 720", "1280×720"):
/// a width and a height that the image editor can make.
pub fn parse_image_size(s: &str) -> Option<(i32, i32)> {
    let mut nums = s.split(|c: char| !c.is_ascii_digit()).filter(|p| !p.is_empty());
    let w = nums.next()?.parse::<i32>().ok()?;
    let h = nums.next()?.parse::<i32>().ok()?;
    let rest_ok = nums.next().is_none() && s.chars().all(|c| c.is_ascii_digit() || c.is_whitespace() || matches!(c, 'x' | 'X' | '×' | '*' | ','));
    (rest_ok && crate::image_edit::size_ok(w, h)).then_some((w, h))
}

/// File > New image: the size and the background. Returns (width, height, transparent).
pub fn new_image(owner: HWND, default: &str) -> Option<(i32, i32, bool)> {
    let tr = crate::i18n::tr();
    let check = |s: &str| parse_image_size(s).map(|_| ()).ok_or_else(|| tr.dlg_new_image_err.to_string());
    let spec = Spec {
        title: tr.dlg_new_image_title,
        text: tr.dlg_new_image_label,
        buttons: &[(tr.dlg_new_image_create, IDOK), (tr.dlg_new_image_transparent, ID_TRANSPARENT), (tr.dlg_cancel, IDCANCEL)],
        icon: false,
        input: Some(Input { text: default, numeric: false, password: false, check: &check }),
        slider: None,
        link: None,
    };
    let answer = content_dialog::show(owner, &spec);
    if answer.id != IDOK && answer.id != ID_TRANSPARENT {
        return None;
    }
    parse_image_size(&answer.input).map(|(w, h)| (w, h, answer.id == ID_TRANSPARENT))
}

/// Edit > Go to on a PDF tab: the 1-based page the user asked for.
pub fn goto_page(owner: HWND, current: usize, total: usize) -> Option<usize> {
    let tr = crate::i18n::tr();
    let check = |s: &str| crate::pdf_view::parse_page(s, total).map(|_| ()).ok_or_else(|| tr.dlg_goto_page_err.to_string());
    let current = current.to_string();
    let label = tr.dlg_goto_page_label.replace("{n}", &total.to_string());
    let spec = Spec {
        title: tr.dlg_goto_page_title,
        text: &label,
        buttons: &[(tr.dlg_goto_ok, IDOK), (tr.dlg_cancel, IDCANCEL)],
        icon: false,
        input: Some(Input { text: &current, numeric: true, password: false, check: &check }),
        slider: None,
        link: None,
    };
    let answer = content_dialog::show(owner, &spec);
    if answer.id == IDOK { crate::pdf_view::parse_page(&answer.input, total) } else { None }
}

/// Prompt for a new file or folder name before creating anything on disk.
pub fn prompt_name(owner: HWND, folder: bool, dir_label: &str, check: &dyn Fn(&str) -> Result<(), String>) -> Option<String> {
    let tr = crate::i18n::tr();
    let title = if folder { tr.dlg_new_folder } else { tr.dlg_new_file };
    let text = format!("{}{}{}", tr.dlg_name_in_prefix, dir_label, tr.dlg_name_in_suffix);
    let spec = Spec {
        title,
        text: &text,
        buttons: &[(tr.dlg_create, IDOK), (tr.dlg_cancel, IDCANCEL)],
        icon: false,
        input: Some(Input { text: "", numeric: false, password: false, check }),
        slider: None,
        link: None,
    };
    let answer = content_dialog::show(owner, &spec);
    (answer.id == IDOK).then_some(answer.input)
}


/// Prompt for a PDF password using the native Windows 11-style content dialog.
pub fn prompt_password(owner: HWND, filename: &str, err: Option<&str>) -> Option<String> { let tr = crate::i18n::tr();
    let check = |s: &str| {
        if s.is_empty() {
            Err(tr.pwd_empty_err.to_string())
        } else {
            Ok(())
        }
    };
    let text = match err {
        Some(e) => format!("{filename} {}\n{e}", tr.pwd_protected_suffix),
        None => format!("{filename} {}", tr.pwd_prompt_suffix),
    };
    let spec = Spec {
        title: tr.pwd_title,
        text: &text,
        buttons: &[(tr.dlg_open, IDOK), (tr.dlg_cancel, IDCANCEL)],
        icon: false,
        input: Some(Input { text: "", numeric: false, password: true, check: &check }),
        slider: None,
        link: None,
    };
    let answer = content_dialog::show(owner, &spec);
    (answer.id == IDOK).then_some(answer.input)
}

// ---------------------------------------------------------------- about

pub const REPO_URL: &str = "https://github.com/nikkoxgonzales/RENotepad";

pub fn about(owner: HWND) {
    let tr = crate::i18n::tr();
    let portable = if crate::portable::on() { format!(" \u{b7} {}", tr.about_portable) } else { String::new() };
    let text = format!("{} {}{portable} \u{b7} {}\n\n{}", tr.about_version_prefix, env!("CARGO_PKG_VERSION"), tr.about_by, tr.about_story);
    let spec = Spec {
        title: crate::app::APP_NAME,
        text: &text,
        buttons: &[(tr.dlg_ok, IDOK)],
        icon: true,
        input: None,
        slider: None,
        link: Some((REPO_URL, REPO_URL)),
    };
    content_dialog::show(owner, &spec);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_image_size_takes_common_spellings_and_refuses_bad_sizes() {
        assert_eq!(parse_image_size("1280 x 720"), Some((1280, 720)));
        assert_eq!(parse_image_size(" 1920X1080 "), Some((1920, 1080)));
        assert_eq!(parse_image_size("800×600"), Some((800, 600)));
        assert_eq!(parse_image_size("640, 480"), Some((640, 480)));
        assert_eq!(parse_image_size("64 48"), Some((64, 48)));
        assert_eq!(parse_image_size("1 x 1"), Some((1, 1)));
        assert_eq!(parse_image_size("16384 x 4096"), Some((16384, 4096)));
        for bad in ["", "1280", "0 x 720", "1280 x 0", "16385 x 10", "16384 x 16384", "12a0 x 720", "1 x 2 x 3", "-5 x 5", "1280 by 720"] {
            assert_eq!(parse_image_size(bad), None, "{bad}");
        }
    }
}
