use super::*;

impl App {
    // ------------------------------------------------------------ search

    pub(super) fn search_text(&self) -> Vec<u16> {
        self.settings.search.encode_utf16().collect()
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
        let content = get_edit_text(self.edit());
        let mut sel = self.sel();
        if sel == (0, content.len()) {
            sel = (0, 0); // everything selected: start from the top
        }
        let pat = self.search_text();
        match text::find(&content, &pat, sel, down, self.settings.match_case, self.settings.wrap_around) {
            Some(hit) => {
                unsafe {
                    SendMessageW(self.edit(), EM_SETSEL, hit.start, (hit.start + hit.len) as isize);
                    SendMessageW(self.edit(), EM_SCROLLCARET, 0, 0);
                }
                let msg = match (hit.wrapped, down) {
                    (true, true) => crate::i18n::tr().find_wrapped_top,
                    (true, false) => crate::i18n::tr().find_wrapped_bottom,
                    _ => "",
                };
                self.set_message(msg);
                true
            }
            None => {
                self.not_found();
                false
            }
        }
    }

    pub(super) fn replace_one(&mut self) {
        let (s, e) = self.sel();
        let content = get_edit_text(self.edit());
        let selected = &content[s.min(content.len())..e.min(content.len())];
        if text::selection_matches(selected, &self.search_text(), self.settings.match_case) {
            let with: Vec<u16> = self.settings.replace.encode_utf16().collect();
            self.replace_sel(&with);
        }
        self.find_next(true);
    }

    pub(super) fn replace_all(&mut self) {
        let content = get_edit_text(self.edit());
        let with: Vec<u16> = self.settings.replace.encode_utf16().collect();
        let (out, n) = text::replace_all(&content, &self.search_text(), &with, self.settings.match_case);
        if n == 0 {
            self.not_found();
            return;
        }
        let e = self.edit();
        unsafe {
            SendMessageW(e, WM_SETREDRAW, 0, 0);
            SendMessageW(e, EM_SETSEL, 0, -1);
            self.replace_sel(&out);
            SendMessageW(e, EM_SETSEL, 0, 0);
            SendMessageW(e, EM_SCROLLCARET, 0, 0);
            SendMessageW(e, WM_SETREDRAW, 1, 0);
            InvalidateRect(e, std::ptr::null(), 1);
        }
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
                    SendMessageW(edit, EM_SETSEL, 0, -1);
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
    let mut t = Template::new(if replace { tr.replace_title } else { tr.find_title }, 0, 246, if replace { 94 } else { 62 });
    t.label(tr.find_what, 6, 9, 48, 8);
    t.item(EDIT, "", IDC_FIND_TEXT, WS_BORDER | WS_TABSTOP | WS_GROUP | ES_AUTOHSCROLL as u32, 56, 7, 122, 12);
    if replace {
        t.label(tr.replace_with, 6, 27, 48, 8);
        t.item(EDIT, "", IDC_REPLACE_TEXT, WS_BORDER | WS_TABSTOP | WS_GROUP | ES_AUTOHSCROLL as u32, 56, 25, 122, 12);
        t.check(tr.find_match_case, IDC_MATCH_CASE, false, true, 6, 62, 90);
        t.check(tr.find_wrap_around, IDC_WRAP_AROUND, false, true, 6, 76, 90);
        t.button(tr.find_next_btn, IDOK as u16, true, 184, 6);
        t.button(tr.find_replace_btn, IDC_REPLACE_ONE, false, 184, 24);
        t.button(tr.find_replace_all_btn, IDC_REPLACE_ALL, false, 184, 42);
        t.button(tr.dlg_cancel, IDCANCEL as u16, false, 184, 60);
    } else {
        t.check(tr.find_match_case, IDC_MATCH_CASE, false, true, 6, 30, 90);
        t.check(tr.find_wrap_around, IDC_WRAP_AROUND, false, true, 6, 44, 90);
        t.label(tr.find_direction, 104, 30, 60, 8);
        t.check(tr.find_up, IDC_UP, true, true, 104, 44, 34);
        t.check(tr.find_down, IDC_DOWN, true, false, 140, 44, 40);
        t.button(tr.find_next_btn, IDOK as u16, true, 184, 6);
        t.button(tr.dlg_cancel, IDCANCEL as u16, false, 184, 24);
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
        a.settings.search_up = checked(IDC_UP);
    }
    a.settings.match_case = checked(IDC_MATCH_CASE);
    a.settings.wrap_around = checked(IDC_WRAP_AROUND);
}

unsafe fn enable_find_buttons(dlg: HWND) {
    let has = GetWindowTextLengthW(GetDlgItem(dlg, IDC_FIND_TEXT as i32)) > 0;
    for id in [IDOK as u16, IDC_REPLACE_ONE, IDC_REPLACE_ALL] {
        let b = GetDlgItem(dlg, id as i32);
        if !b.is_null() {
            EnableWindow(b, has as i32);
        }
    }
}

pub(super) unsafe extern "system" fn find_proc(dlg: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> isize {
    let _ = (BUTTON, LABEL_OFFSET, lparam);
    match msg {
        WM_INITDIALOG => {
            let a = app();
            let s = &a.settings;
            dialogs::set_text(GetDlgItem(dlg, IDC_FIND_TEXT as i32), &s.search);
            let rep = GetDlgItem(dlg, IDC_REPLACE_TEXT as i32);
            if !rep.is_null() {
                dialogs::set_text(rep, &s.replace);
            } else {
                CheckRadioButton(dlg, IDC_UP as i32, IDC_DOWN as i32, if s.search_up { IDC_UP } else { IDC_DOWN } as i32);
            }
            CheckDlgButton(dlg, IDC_MATCH_CASE as i32, if s.match_case { BST_CHECKED } else { BST_UNCHECKED });
            CheckDlgButton(dlg, IDC_WRAP_AROUND as i32, if s.wrap_around { BST_CHECKED } else { BST_UNCHECKED });
            enable_find_buttons(dlg);
            theme::apply_dialog(dlg);
            dialogs::center_on_owner(dlg);
            let edit = GetDlgItem(dlg, IDC_FIND_TEXT as i32);
            SetFocus(edit);
            SendMessageW(edit, EM_SETSEL, 0, -1);
            0 // focus set by hand
        }
        WM_COMMAND => {
            let id = (wparam & 0xFFFF) as u16;
            let code = (wparam >> 16) as u32;
            if dialogs::forward_label_click(dlg, id, code) {
                return 1;
            }
            // The box stays open when the tab shows its preview. Like the greyed-out
            // menu items (EDITING_ONLY), it must not change or search the hidden text.
            let searches = id == IDOK as u16 || id == IDC_REPLACE_ONE || id == IDC_REPLACE_ALL;
            if searches && !app().preview().is_null() {
                return 1;
            }
            match id {
                IDC_FIND_TEXT if code == EN_CHANGE => enable_find_buttons(dlg),
                x if x == IDOK as u16 => {
                    read_find_dialog(dlg);
                    let a = app();
                    let down = !a.find_is_replace && !a.settings.search_up || a.find_is_replace;
                    a.find_next(down);
                }
                IDC_REPLACE_ONE => {
                    read_find_dialog(dlg);
                    app().replace_one();
                }
                IDC_REPLACE_ALL => {
                    read_find_dialog(dlg);
                    app().replace_all();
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
        _ => theme::dialog_color_msg(msg, wparam).unwrap_or(0),
    }
}

pub(super) fn open_url(hwnd: HWND, url: &str) {
    let (verb, target) = (wide("open"), wide(url));
    unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(hwnd, verb.as_ptr(), target.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL);
    }
}
