use super::*;
use crate::dialogs::{COMBOBOX, STATIC};

const FIND_HISTORY_MAX: usize = 20;
const CB_ADDSTRING: u32 = 0x0143;
const CB_GETCURSEL: u32 = 0x0147;
const CB_GETLBTEXTLEN: u32 = 0x0149;
const CB_RESETCONTENT: u32 = 0x014B;
const CB_SETEDITSEL: u32 = 0x0142;
const CBS_DROPDOWN: u32 = 0x0002;
const CBS_AUTOHSCROLL: u32 = 0x0040;
const CBN_SELCHANGE: u32 = 1;
const CBN_EDITCHANGE: u32 = 5;

fn push_history(list: &mut Vec<String>, item: &str) {
    if item.is_empty() {
        return;
    }
    list.retain(|x| x != item);
    list.insert(0, item.to_string());
    if list.len() > FIND_HISTORY_MAX {
        list.truncate(FIND_HISTORY_MAX);
    }
}

fn format_match_count(n: usize) -> String {
    let tr = crate::i18n::tr();
    if n == 1 {
        tr.find_matches_one.to_string()
    } else {
        format!("{n} {}", tr.find_matches_many_suffix)
    }
}

fn format_replaced_count(n: usize) -> String {
    let tr = crate::i18n::tr();
    if n == 1 {
        tr.find_replaced_one.to_string()
    } else {
        format!("{} {n} {}", tr.find_replaced_prefix, tr.find_replaced_suffix)
    }
}

fn short_regex_error(err: &str) -> String {
    let tr = crate::i18n::tr();
    let line = err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or(err).trim();
    format!("{} {}", tr.find_invalid_regex_prefix, line)
}

unsafe fn populate_combo(combo: HWND, items: &[String], current: &str) {
    if combo.is_null() {
        return;
    }
    SendMessageW(combo, CB_RESETCONTENT, 0, 0);
    for item in items {
        let w = wide(item);
        SendMessageW(combo, CB_ADDSTRING, 0, w.as_ptr() as isize);
    }
    dialogs::set_text(combo, current);
}

impl App {
    // ------------------------------------------------------------ search

    pub(super) fn search_opts(&self) -> text::SearchOpts {
        text::SearchOpts {
            match_case: self.settings.match_case,
            wrap: self.settings.wrap_around,
            mode: self.search_mode,
            dot_matches_newline: self.dot_matches_newline,
        }
    }

    pub(super) fn set_find_status(&mut self, msg: &str) {
        if !self.find_dlg.is_null() {
            unsafe {
                let st = GetDlgItem(self.find_dlg, IDC_FIND_STATUS as i32);
                if !st.is_null() {
                    dialogs::set_text(st, msg);
                }
            }
        }
        self.set_message(msg);
    }

    pub(super) fn record_search_history(&mut self, include_replace: bool) {
        let search = self.settings.search.clone();
        push_history(&mut self.find_history, &search);
        if include_replace {
            let replace = self.settings.replace.clone();
            push_history(&mut self.replace_history, &replace);
        }
        if !self.find_dlg.is_null() {
            unsafe {
                let f = GetDlgItem(self.find_dlg, IDC_FIND_TEXT as i32);
                populate_combo(f, &self.find_history, &self.settings.search);
                if include_replace {
                    let r = GetDlgItem(self.find_dlg, IDC_REPLACE_TEXT as i32);
                    populate_combo(r, &self.replace_history, &self.settings.replace);
                }
            }
        }
    }

    pub(super) fn not_found(&self) {
        let owner = if self.find_dlg.is_null() { self.hwnd } else { self.find_dlg };
        let tr = crate::i18n::tr();
        dialogs::message_box(owner, APP_NAME, &format!("{} \"{}\"", tr.find_cannot_find_prefix, self.settings.search), &[(tr.dlg_ok, IDOK)]);
    }

    /// F3 / Shift+F3 / Find Next button.
    pub(super) fn find_next(&mut self, down: bool) -> bool {
        if self.settings.search.is_empty() {
            self.open_find(false);
            return false;
        }
        self.record_search_history(false);
        let content = get_edit_text(self.edit());
        let mut sel = self.sel();
        if sel == (0, content.len()) {
            sel = (0, 0); // everything selected: start from the top
        }
        let opts = self.search_opts();
        match text::find_with_mode(&content, &self.settings.search, sel, down, opts) {
            Ok(Some(hit)) => {
                unsafe {
                    SendMessageW(self.edit(), EM_SETSEL, hit.start, (hit.start + hit.len) as isize);
                    SendMessageW(self.edit(), EM_SCROLLCARET, 0, 0);
                }
                let msg = match (hit.wrapped, down) {
                    (true, true) => crate::i18n::tr().find_wrapped_top,
                    (true, false) => crate::i18n::tr().find_wrapped_bottom,
                    _ => "",
                };
                self.set_find_status(msg);
                true
            }
            Ok(None) => {
                self.set_find_status("");
                self.not_found();
                false
            }
            Err(err) => {
                let msg = short_regex_error(&err);
                self.set_find_status(&msg);
                false
            }
        }
    }

    pub(super) fn count_matches(&mut self) -> Option<usize> {
        if self.settings.search.is_empty() {
            return None;
        }
        self.record_search_history(false);
        let content = get_edit_text(self.edit());
        let range = if self.in_selection { Some(self.sel()) } else { None };
        let opts = self.search_opts();
        match text::count_matches(&content, &self.settings.search, opts, range) {
            Ok(n) => {
                let msg = format_match_count(n);
                self.set_find_status(&msg);
                Some(n)
            }
            Err(err) => {
                let msg = short_regex_error(&err);
                self.set_find_status(&msg);
                None
            }
        }
    }

    pub(super) fn replace_one(&mut self) {
        self.record_search_history(true);
        let (s, e) = self.sel();
        let content = get_edit_text(self.edit());
        let selected = &content[s.min(content.len())..e.min(content.len())];
        let opts = self.search_opts();
        match text::replace_selection_with_mode(selected, &self.settings.search, &self.settings.replace, opts) {
            Ok(Some(with)) => {
                self.replace_sel(&text::sanitize_for_edit(&with));
                self.find_next(true);
            }
            Ok(None) => {
                self.find_next(true);
            }
            Err(err) => {
                let msg = short_regex_error(&err);
                self.set_find_status(&msg);
            }
        }
    }

    pub(super) fn replace_all(&mut self) {
        self.record_search_history(true);
        let content = get_edit_text(self.edit());
        let sel = self.sel();
        let range = if self.in_selection { Some(sel) } else { None };
        let opts = self.search_opts();
        let (out, n) = match text::replace_all_with_mode(&content, &self.settings.search, &self.settings.replace, opts, range) {
            Ok(res) => res,
            Err(err) => {
                let msg = short_regex_error(&err);
                self.set_find_status(&msg);
                return;
            }
        };
        if n == 0 {
            self.set_find_status(&format_match_count(0));
            self.not_found();
            return;
        }
        let e = self.edit();
        unsafe {
            SendMessageW(e, WM_SETREDRAW, 0, 0);
            if let Some((s, end)) = range {
                SendMessageW(e, EM_SETSEL, s, end as isize);
                self.replace_sel(&text::sanitize_for_edit(&out));
                SendMessageW(e, EM_SETSEL, s, (s + out.len()) as isize);
            } else {
                SendMessageW(e, EM_SETSEL, 0, -1);
                self.replace_sel(&text::sanitize_for_edit(&out));
                SendMessageW(e, EM_SETSEL, 0, 0);
            }
            SendMessageW(e, EM_SCROLLCARET, 0, 0);
            SendMessageW(e, WM_SETREDRAW, 1, 0);
            InvalidateRect(e, std::ptr::null(), 1);
        }
        let msg = format_replaced_count(n);
        self.set_find_status(&msg);
    }

    pub(super) fn open_find(&mut self, replace: bool) {
        unsafe {
            // Seed with a short single-line selection, like Notepad.
            let (s, e) = self.sel();
            if e > s && e - s < 128 {
                let content = get_edit_text(self.edit());
                let picked = &content[s.min(content.len())..e.min(content.len())];
                if !picked.contains(&10) && !picked.contains(&13) {
                    self.settings.search = String::from_utf16_lossy(picked);
                }
            }
            if !self.find_dlg.is_null() {
                if self.find_is_replace == replace {
                    let edit = GetDlgItem(self.find_dlg, IDC_FIND_TEXT as i32);
                    dialogs::set_text(edit, &self.settings.search);
                    SetFocus(edit);
                    SendMessageW(edit, CB_SETEDITSEL, 0, -1);
                    return;
                }
                DestroyWindow(self.find_dlg);
            }
            self.find_is_replace = replace;
            let tpl = find_template(replace).build();
            self.find_dlg = CreateDialogIndirectParamW(dialogs::hinstance(), tpl.as_ptr().cast(), self.hwnd, Some(find_proc), 0);
            ShowWindow(self.find_dlg, SW_SHOW);
        }
    }

    pub(super) fn goto(&mut self) {
        let (line, _) = self.caret();
        let e = self.edit();
        let max = unsafe { SendMessageW(e, EM_GETFILELINECOUNT, 0, 0) }.max(1) as u32;
        if let Some(n) = dialogs::goto_line(self.hwnd, line as u32, max) {
            unsafe {
                let idx = SendMessageW(e, EM_FILELINEINDEX, (n - 1) as usize, 0) as usize;
                SendMessageW(e, EM_SETSEL, idx, idx as isize);
                SendMessageW(e, EM_SCROLLCARET, 0, 0);
            }
        }
    }
}

// ---------------------------------------------------------------- find/replace

pub(super) fn find_template(replace: bool) -> Template {
    let tr = crate::i18n::tr();
    let combo_style = CBS_DROPDOWN | CBS_AUTOHSCROLL | WS_VSCROLL | WS_TABSTOP | WS_GROUP;
    let mut t = Template::new(
        if replace { tr.replace_title } else { tr.find_title },
        0,
        294,
        if replace { 140 } else { 126 },
    );
    t.label(tr.find_what, 6, 9, 54, 9);
    t.item(COMBOBOX, "", IDC_FIND_TEXT, combo_style, 62, 7, 152, 90);
    if replace {
        t.label(tr.replace_with, 6, 27, 54, 9);
        t.item(COMBOBOX, "", IDC_REPLACE_TEXT, combo_style, 62, 25, 152, 90);

        t.check(tr.find_match_case, IDC_MATCH_CASE, false, true, 6, 46, 100);
        t.check(tr.find_in_selection, IDC_IN_SELECTION, false, true, 112, 46, 102);
        t.check(tr.find_wrap_around, IDC_WRAP_AROUND, false, true, 6, 60, 100);

        t.label(tr.find_search_mode, 6, 76, 100, 9);
        t.check(tr.find_mode_normal, IDC_MODE_NORMAL, true, true, 6, 88, 66);
        t.check(tr.find_mode_extended, IDC_MODE_EXTENDED, true, false, 74, 88, 142);
        t.check(tr.find_mode_regex, IDC_MODE_REGEX, true, false, 6, 102, 110);
        t.check(tr.find_dot_newline, IDC_DOT_NEWLINE, false, true, 118, 102, 98);

        t.button_sized(tr.find_next_btn, IDOK as u16, true, 222, 6, 66);
        t.button_sized(tr.find_replace_btn, IDC_REPLACE_ONE, false, 222, 24, 66);
        t.button_sized(tr.find_replace_all_btn, IDC_REPLACE_ALL, false, 222, 42, 66);
        t.button_sized(tr.find_count_btn, IDC_COUNT, false, 222, 60, 66);
        t.button_sized(tr.dlg_cancel, IDCANCEL as u16, false, 222, 78, 66);

        t.item(STATIC, "", IDC_FIND_STATUS, 0, 6, 122, 282, 10);
    } else {
        t.check(tr.find_match_case, IDC_MATCH_CASE, false, true, 6, 28, 100);
        t.check(tr.find_wrap_around, IDC_WRAP_AROUND, false, true, 6, 41, 100);
        t.check(tr.find_in_selection, IDC_IN_SELECTION, false, true, 6, 54, 100);

        t.label(tr.find_direction, 112, 28, 90, 9);
        t.check(tr.find_up, IDC_UP, true, true, 112, 41, 46);
        t.check(tr.find_down, IDC_DOWN, true, false, 160, 41, 52);

        t.label(tr.find_search_mode, 6, 70, 100, 9);
        t.check(tr.find_mode_normal, IDC_MODE_NORMAL, true, true, 6, 82, 66);
        t.check(tr.find_mode_extended, IDC_MODE_EXTENDED, true, false, 74, 82, 142);
        t.check(tr.find_mode_regex, IDC_MODE_REGEX, true, false, 6, 96, 110);
        t.check(tr.find_dot_newline, IDC_DOT_NEWLINE, false, true, 118, 96, 98);

        t.button_sized(tr.find_next_btn, IDOK as u16, true, 222, 6, 66);
        t.button_sized(tr.find_count_btn, IDC_COUNT, false, 222, 24, 66);
        t.button_sized(tr.dlg_cancel, IDCANCEL as u16, false, 222, 42, 66);

        t.item(STATIC, "", IDC_FIND_STATUS, 0, 6, 111, 282, 10);
    }
    t
}

unsafe fn read_find_dialog(dlg: HWND) {
    let a = app();
    let checked = |id: u16| IsDlgButtonChecked(dlg, id as i32) == BST_CHECKED;
    a.settings.search = dialogs::get_text(GetDlgItem(dlg, IDC_FIND_TEXT as i32));
    let rep = GetDlgItem(dlg, IDC_REPLACE_TEXT as i32);
    if !rep.is_null() {
        a.settings.replace = dialogs::get_text(rep);
    } else {
        // Only the Find template carries the Up/Down radios.
        a.settings.search_up = checked(IDC_UP);
    }
    a.settings.match_case = checked(IDC_MATCH_CASE);
    a.settings.wrap_around = checked(IDC_WRAP_AROUND);
    a.in_selection = checked(IDC_IN_SELECTION);
    a.dot_matches_newline = checked(IDC_DOT_NEWLINE);
    a.search_mode = if checked(IDC_MODE_EXTENDED) {
        text::SearchMode::Extended
    } else if checked(IDC_MODE_REGEX) {
        text::SearchMode::Regex
    } else {
        text::SearchMode::Normal
    };
}

unsafe fn update_dot_newline_enabled(dlg: HWND) {
    let is_regex = IsDlgButtonChecked(dlg, IDC_MODE_REGEX as i32) == BST_CHECKED;
    let check = GetDlgItem(dlg, IDC_DOT_NEWLINE as i32);
    if !check.is_null() {
        // The label stays enabled: Windows draws the text of a disabled label with
        // a white edge, which breaks the letters in dark mode. find_proc grays it.
        EnableWindow(check, is_regex as i32);
        InvalidateRect(GetDlgItem(dlg, (IDC_DOT_NEWLINE + LABEL_OFFSET) as i32), std::ptr::null(), 1);
    }
}

unsafe fn enable_find_buttons_with(dlg: HWND, has: bool) {
    for id in [IDOK as u16, IDC_REPLACE_ONE, IDC_REPLACE_ALL, IDC_COUNT] {
        let b = GetDlgItem(dlg, id as i32);
        if !b.is_null() {
            EnableWindow(b, has as i32);
        }
    }
}

unsafe fn enable_find_buttons(dlg: HWND) {
    let combo = GetDlgItem(dlg, IDC_FIND_TEXT as i32);
    let has = GetWindowTextLengthW(combo) > 0;
    enable_find_buttons_with(dlg, has);
}

pub(super) unsafe extern "system" fn find_proc(dlg: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> isize {
    let _ = (BUTTON, EDIT);
    match msg {
        WM_INITDIALOG => {
            let a = app();
            let s = &a.settings;
            let find_ctrl = GetDlgItem(dlg, IDC_FIND_TEXT as i32);
            populate_combo(find_ctrl, &a.find_history, &s.search);
            let rep = GetDlgItem(dlg, IDC_REPLACE_TEXT as i32);
            if !rep.is_null() {
                populate_combo(rep, &a.replace_history, &s.replace);
            } else {
                CheckRadioButton(dlg, IDC_UP as i32, IDC_DOWN as i32, if s.search_up { IDC_UP } else { IDC_DOWN } as i32);
            }
            CheckDlgButton(dlg, IDC_MATCH_CASE as i32, if s.match_case { BST_CHECKED } else { BST_UNCHECKED });
            CheckDlgButton(dlg, IDC_WRAP_AROUND as i32, if s.wrap_around { BST_CHECKED } else { BST_UNCHECKED });
            CheckDlgButton(dlg, IDC_IN_SELECTION as i32, if a.in_selection { BST_CHECKED } else { BST_UNCHECKED });
            CheckDlgButton(dlg, IDC_DOT_NEWLINE as i32, if a.dot_matches_newline { BST_CHECKED } else { BST_UNCHECKED });
            let mode_id = match a.search_mode {
                text::SearchMode::Normal => IDC_MODE_NORMAL,
                text::SearchMode::Extended => IDC_MODE_EXTENDED,
                text::SearchMode::Regex => IDC_MODE_REGEX,
            };
            CheckRadioButton(dlg, IDC_MODE_NORMAL as i32, IDC_MODE_REGEX as i32, mode_id as i32);
            update_dot_newline_enabled(dlg);
            enable_find_buttons(dlg);
            for combo in [find_ctrl, rep] {
                // The text box is the only child of a combo box.
                let edit = GetWindow(combo, GW_CHILD);
                if !edit.is_null() {
                    dialogs::add_word_keys(edit);
                }
            }
            theme::apply_dialog(dlg);
            dialogs::center_on_owner(dlg);
            SetFocus(find_ctrl);
            SendMessageW(find_ctrl, CB_SETEDITSEL, 0, -1);
            0 // focus set by hand
        }
        WM_COMMAND => {
            let id = (wparam & 0xFFFF) as u16;
            let code = (wparam >> 16) as u32;
            if dialogs::forward_label_click(dlg, id, code) {
                return 1;
            }
            let searches = id == IDOK as u16 || id == IDC_REPLACE_ONE || id == IDC_REPLACE_ALL || id == IDC_COUNT;
            if searches && !app().preview().is_null() {
                return 1;
            }
            match id {
                IDC_FIND_TEXT if code == CBN_EDITCHANGE => enable_find_buttons(dlg),
                IDC_FIND_TEXT if code == CBN_SELCHANGE => {
                    let combo = GetDlgItem(dlg, IDC_FIND_TEXT as i32);
                    let idx = SendMessageW(combo, CB_GETCURSEL, 0, 0);
                    let has = idx >= 0 && SendMessageW(combo, CB_GETLBTEXTLEN, idx as usize, 0) > 0;
                    enable_find_buttons_with(dlg, has);
                }
                IDC_MODE_NORMAL | IDC_MODE_EXTENDED | IDC_MODE_REGEX => {
                    update_dot_newline_enabled(dlg);
                }
                IDC_COUNT => {
                    read_find_dialog(dlg);
                    let a = app();
                    a.on_pane(a.pane_edit(), |a| a.count_matches());
                }
                x if x == IDOK as u16 => {
                    read_find_dialog(dlg);
                    let a = app();
                    let down = !a.find_is_replace && !a.settings.search_up || a.find_is_replace;
                    a.on_pane(a.pane_edit(), |a| a.find_next(down));
                }
                IDC_REPLACE_ONE => {
                    read_find_dialog(dlg);
                    let a = app();
                    a.on_pane(a.pane_edit(), |a| a.replace_one());
                }
                IDC_REPLACE_ALL => {
                    read_find_dialog(dlg);
                    let a = app();
                    a.on_pane(a.pane_edit(), |a| a.replace_all());
                }
                x if x == IDCANCEL as u16 => {
                    read_find_dialog(dlg);
                    DestroyWindow(dlg);
                }
                _ => {}
            }
            1
        }
        WM_CLOSE => {
            DestroyWindow(dlg);
            1
        }
        WM_DESTROY => {
            app().find_dlg = std::ptr::null_mut();
            0
        }
        WM_CTLCOLORSTATIC
            if GetDlgCtrlID(lparam as HWND) == (IDC_DOT_NEWLINE + LABEL_OFFSET) as i32
                && IsWindowEnabled(GetDlgItem(dlg, IDC_DOT_NEWLINE as i32)) == 0 =>
        {
            let brush = theme::dialog_color_msg(msg, wparam).unwrap_or_else(|| DefWindowProcW(dlg, msg, wparam, lparam));
            let dc = wparam as HDC;
            let gray = if theme::high_contrast() { GetSysColor(COLOR_GRAYTEXT) } else { theme::mix(GetBkColor(dc), GetTextColor(dc), 0.45) };
            SetTextColor(dc, gray);
            brush
        }
        _ => theme::dialog_color_msg(msg, wparam).unwrap_or(0),
    }
}

pub(super) fn open_url(hwnd: HWND, url: &str) {
    let (verb, target) = (wide("open"), wide(url));
    unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(hwnd, verb.as_ptr(), target.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL);
    }
}
