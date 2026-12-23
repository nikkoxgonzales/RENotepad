use super::*;

impl App {
    // ------------------------------------------------------------ folder pane

    /// Lay out again after the pane showed, hid or changed width.
    pub(super) fn relayout(&mut self) {
        self.layout();
        self.fit_scrollbars();
        self.invalidate_chrome(); // layout repaints the pane header, the splitters and the split frames
    }

    /// A new root for the pane (None = no folder), with where it came from.
    pub(super) fn set_root(&mut self, root: Option<std::path::PathBuf>, kind: settings::RootKind) {
        self.assign_root(root, kind);
        self.follow_tab();
    }

    /// Store a root without revealing: the caller continues with follow_tab.
    pub(super) fn assign_root(&mut self, root: Option<std::path::PathBuf>, kind: settings::RootKind) {
        self.settings.folder_root = root.as_ref().map(|r| r.to_string_lossy().into_owned());
        self.settings.folder_root_kind = kind;
        if root.is_some() {
            self.ensure_explorer();
        }
        self.explorer.set_root(root);
        self.explorer.reopen_folders(&self.settings.open_folders);
        self.revealed = None;
    }

    /// Open a chosen folder in the pane and show it, or close it and hide the pane.
    pub(super) fn set_folder(&mut self, root: Option<std::path::PathBuf>) {
        self.pending_startup_root = None; // a folder argument wins over the saved folder
        self.settings.folder_pane = root.is_some();
        let kind = if root.is_some() { settings::RootKind::Chosen } else { settings::RootKind::Automatic };
        self.set_root(root, kind);
        self.relayout();
    }

    /// File › Quick open (`initial` ""), View › Command search (">").
    /// With no folder and no file, the box lists only the commands.
    pub(super) fn quick_open(&mut self, initial: &str) {
        let root = self
            .explorer
            .root()
            .map(std::path::Path::to_path_buf)
            .or_else(|| {
                self.doc()
                    .path
                    .as_deref()
                    .and_then(|p| std::path::Path::new(p).parent().map(std::path::Path::to_path_buf))
            });
        let commands = self.menu_commands();
        match quick_open::show(self.hwnd, root.as_deref(), self.settings.show_hidden, commands, initial) {
            Some(quick_open::Choice::File(path)) => self.open_path(&path.to_string_lossy(), None),
            // Posted: the command runs from the message loop, as a menu click does.
            Some(quick_open::Choice::Command(id)) => unsafe {
                PostMessageW(self.hwnd, WM_COMMAND, id as usize, 0);
            },
            None => {}
        }
    }

    /// The menu commands as the menus show them now: the state (greyed
    /// items) and the language. File › Recent files is not in it.
    pub(super) fn menu_commands(&mut self) -> Vec<crate::commands::Command> {
        self.ensure_menus();
        let tr = crate::i18n::tr();
        let gear = tr.tip_settings.split('\n').next().unwrap_or_default();
        let names = [tr.menu_file, tr.menu_edit, tr.menu_view, gear];
        let mut tops = Vec::with_capacity(self.menus.len());
        for (k, &m) in self.menus.iter().enumerate() {
            self.init_menu(m);
            let items = unsafe { crate::commands::read_menu(m, self.recent_menu) };
            tops.push((names.get(k).copied().unwrap_or_default().to_string(), items));
        }
        // The status bar's menus: they open with a click only, so list them here.
        let on = !self.overlay_active() && !self.active_edit().is_null();
        let item = |id: u16, label: &str, enabled: bool| crate::commands::MenuNode { label: label.to_string(), id, enabled, children: Vec::new() };
        let enc = on && !self.doc().large_mode;
        let editable = on && self.indent_editable();
        tops.push((tr.cmd_path_eol.to_string(), vec![item(IDM_EOL_CRLF, tr.status_eol_crlf, on), item(IDM_EOL_LF, tr.status_eol_lf, on), item(IDM_EOL_CR, tr.status_eol_cr, on)]));
        tops.push((tr.cmd_path_encoding.to_string(), [(IDM_ENC_UTF8, Encoding::Utf8), (IDM_ENC_UTF8_BOM, Encoding::Utf8Bom), (IDM_ENC_UTF16_LE, Encoding::Utf16Le), (IDM_ENC_UTF16_BE, Encoding::Utf16Be), (IDM_ENC_ANSI, Encoding::Ansi)].into_iter().map(|(id, e)| item(id, e.label(), enc)).collect()));
        tops.push((tr.cmd_path_indent.to_string(), vec![item(IDM_INDENT_SPACES, tr.indent_use_spaces, on), item(IDM_INDENT_TABS, tr.indent_use_tabs, on), item(IDM_CONVERT_TO_SPACES, tr.indent_convert_spaces, editable), item(IDM_CONVERT_TO_TABS, tr.indent_convert_tabs, editable)]));
        let rename = [(IDM_TOOLBAR_SPLIT, tr.cmd_show_split_btn), (IDM_TOOLBAR_PIN, tr.cmd_show_pin_btn), (IDM_TOOLBAR_LINE_NUMBERS, tr.cmd_show_line_numbers_btn), (IDM_TOOLBAR_AUTO_COMPLETE, tr.cmd_show_auto_complete_btn), (IDM_TOOLBAR_COMMAND_SEARCH, tr.cmd_show_command_search_btn), (IDM_TOOLBAR_WORD_WRAP, tr.cmd_show_word_wrap_btn), (IDM_TOOLBAR_FOLDER_PANE, tr.cmd_show_folder_pane_btn), (IDM_TOOLBAR_PREVIEW, tr.cmd_show_preview_btn)];
        // The gear (the last top) ranks below File, Edit and View on equal scores.
        let tweaks = crate::commands::Tweaks { skip: &[IDM_COMMAND_SEARCH], rename: &rename, secondary_from: crate::chrome::SETTINGS_MENU };
        crate::commands::build(&tops, &tweaks)
    }

    pub(super) fn open_folder(&mut self) {
        let start = self.explorer.root().map(|r| r.to_path_buf()).or_else(|| self.doc().path.as_deref().and_then(|p| std::path::Path::new(p).parent()).map(|d| d.to_path_buf()));
        if let Some(dir) = filedlg::pick_folder(self.hwnd, start.as_deref()) {
            self.set_folder(Some(dir.into()));
        }
    }

    /// Show or hide the pane. Showing it with no root roots it at the active
    /// file's folder (automatic), else asks for a folder (chosen).
    /// false = the user cancelled.
    pub(super) fn show_pane(&mut self, on: bool) -> bool {
        if on && self.explorer.root().is_none() {
            let dir = self.doc().path.as_deref().and_then(|p| std::path::Path::new(p).parent()).filter(|d| d.is_dir()).map(|d| d.to_path_buf());
            let (root, kind) = match dir {
                Some(d) => (d, settings::RootKind::Automatic),
                None => match filedlg::pick_folder(self.hwnd, None) {
                    Some(d) => (std::path::PathBuf::from(d), settings::RootKind::Chosen),
                    None => return false,
                },
            };
            self.settings.folder_pane = true;
            self.set_root(Some(root), kind);
        } else {
            self.settings.folder_pane = on;
            if on {
                self.follow_tab();
            }
        }
        self.relayout();
        true
    }

    pub(super) fn pane_on(&self) -> bool {
        self.settings.folder_pane && self.explorer.root().is_some()
    }

    pub(super) fn focus_in_tree(&self) -> bool {
        self.explorer.owns(unsafe { GetFocus() })
    }

    /// Ctrl+Shift+E: show and focus the folder pane (or return focus to the editor if already focused).
    pub(super) fn folder_pane_key(&mut self) {
        if !self.pane_on() && !self.show_pane(true) {
            return;
        }
        if !self.pane_shown() {
            self.set_message(crate::i18n::tr().msg_widen_for_folder_pane);
            return;
        }
        if self.focus_in_tree() {
            unsafe { SetFocus(self.view()) };
        } else {
            unsafe { SetFocus(self.explorer.focus_target()) };
        }
    }

    // ------------------------------------------------------------ find in files

    /// Edit › Find in files (Ctrl+Shift+F): the box of the pane, in text mode, with
    /// the selected text in it.
    pub(super) fn find_in_files(&mut self) {
        // From the pane the box keeps its text: the selection of the editor is an older one.
        let picked = if self.focus_in_tree() || self.overlay_active() { None } else { self.selected_line_part() };
        if !self.pane_on() && !self.show_pane(true) {
            return;
        }
        if !self.pane_shown() {
            self.set_message(crate::i18n::tr().msg_widen_for_folder_pane);
            return;
        }
        self.set_files_text(true);
        let edit = self.explorer.filter_edit;
        if let Some(t) = picked {
            dialogs::set_text(edit, &if self.settings.files_regex { regex_lite::escape(&t) } else { t });
            self.flush_filter();
        }
        unsafe {
            SetFocus(edit);
            SendMessageW(edit, EM_SETSEL, 0, -1);
        }
    }

    /// The selection when it is a short part of one line, as Find takes it.
    fn selected_line_part(&self) -> Option<String> {
        let e = self.pane_edit();
        let (s, end) = dialogs::edit_sel(e);
        if end <= s || end - s >= 128 {
            return None;
        }
        let text = get_edit_text(e);
        let part = text.get(s..end)?;
        (!part.contains(&10) && !part.contains(&13)).then(|| String::from_utf16_lossy(part))
    }

    /// Switch the box of the pane between file names and text.
    pub(super) fn set_files_text(&mut self, on: bool) {
        self.settings.files_text = on;
        if self.explorer.text_mode() != on {
            self.explorer.set_text_mode(on);
            self.layout();
            self.flush_filter();
        }
    }

    /// A click on the switch row, Alt+C or Alt+R.
    pub(super) fn pane_switch(&mut self, part: chrome::PaneSwitch) {
        use chrome::PaneSwitch;
        match part {
            PaneSwitch::Names => self.set_files_text(false),
            PaneSwitch::Text => self.set_files_text(true),
            PaneSwitch::Case => self.settings.files_match_case = !self.settings.files_match_case,
            PaneSwitch::Regex => self.settings.files_regex = !self.settings.files_regex,
        }
        self.flush_filter();
        unsafe { InvalidateRect(self.hwnd, &self.pane_filter_rect(), 0) };
    }

    pub(super) fn files_query(&self) -> crate::file_search::Query {
        let s = &self.settings;
        crate::file_search::Query { text: self.explorer.filter_text(), match_case: s.files_match_case, regex: s.files_regex, pattern: s.files_pattern.clone() }
    }

    /// Search or filter by what the box has now. force: also when its answer shows already.
    pub(super) fn run_filter(&mut self, force: bool) {
        if !self.explorer.text_mode() {
            return self.explorer.start_filter();
        }
        let q = self.files_query();
        if force || !self.explorer.text_current(&q) {
            let open = self.unsaved_texts();
            self.explorer.start_text(q, force, open);
        }
    }

    /// The tabs with changes that are not saved: the search reads their text, not the file.
    fn unsaved_texts(&self) -> std::collections::HashMap<String, Vec<u16>> {
        let Some(root) = self.explorer.root() else { return Default::default() };
        let text = |d: &Doc| {
            !matches!(d.kind, DocKind::Pdf | DocKind::Spreadsheet | DocKind::Zip | DocKind::Docx) && d.image_view.is_null() && d.pdf_view.is_null() && d.gate.is_null() && !d.binary_readonly && !d.image_hex_readonly
        };
        (0..self.docs.len())
            .filter(|&i| text(&self.docs[i]) && self.doc_modified(i))
            .filter_map(|i| {
                let path = self.docs[i].path.as_deref()?;
                explorer::rel_components(root, std::path::Path::new(path))?;
                Some((path.to_lowercase(), get_edit_text(self.docs[i].edit)))
            })
            .collect()
    }

    /// F5 and Refresh: list the folders again, and search the text again.
    pub(super) fn refresh_pane(&mut self) {
        self.explorer.refresh_all();
        if self.explorer.text_mode() && self.explorer.filter_active() {
            self.run_filter(true);
        }
    }

    /// Open the file of a match in a tab, select the match and scroll to it.
    pub(super) fn open_hit(&mut self, h: &explorer::HitRef) {
        self.open_path(&h.path.to_string_lossy(), None);
        let opened = self.doc().path.as_deref().is_some_and(|p| std::path::Path::new(p) == h.path || p.eq_ignore_ascii_case(&h.path.to_string_lossy()));
        // The card of a large file waits for the user.
        if !opened || !self.gate().is_null() {
            return;
        }
        // The match is in the text: a page, a table or a picture goes back to it.
        if !self.preview().is_null() && !self.view_split.is_markdown_live() {
            self.set_preview(false);
        }
        if !self.table_view().is_null() {
            self.toggle_table_view();
        }
        if !self.image_view().is_null() {
            self.toggle_image_view();
        }
        if self.overlay_active() {
            return;
        }
        let e = self.edit();
        if let Some((s, end)) = crate::file_search::locate(&h.query, &get_edit_text(e), h.line, h.nth, h.total) {
            unsafe {
                SendMessageW(e, EM_SETSEL, s, end as isize);
                SendMessageW(e, EM_SCROLLCARET, 0, 0);
            }
        }
        unsafe { SetFocus(self.view()) };
        self.update_status();
    }

    /// View › Reveal active file in pane: open/focus the pane and scroll to the active tab's file.
    pub(super) fn reveal_active_file(&mut self) {
        let Some(path) = self.doc().path.clone() else {
            self.set_message(crate::i18n::tr().msg_save_first_to_reveal);
            return;
        };
        if !self.pane_on() && !self.show_pane(true) {
            return;
        }
        if !self.pane_shown() {
            self.set_message(crate::i18n::tr().msg_widen_for_folder_pane);
            return;
        }
        if let Some(root) = self.explorer.root() {
            if self.settings.folder_root_kind == settings::RootKind::Chosen
                && explorer::rel_components(root, std::path::Path::new(&path)).is_none()
            {
                self.set_message(crate::i18n::tr().msg_file_outside_folder);
                return;
            }
        }
        // The file shows in the tree: a filter on would hide it.
        self.explorer.clear_filter();
        self.revealed = None;
        self.follow_tab();
        unsafe { SetFocus(self.explorer.hwnd) };
    }

    /// Prompt for a name before touching disk; opens newly created files immediately.
    pub(super) fn create_new_in(&mut self, dir: &std::path::Path, folder: bool) {
        let dir_label = self
            .explorer
            .root()
            .and_then(|r| explorer::relative_path(r, dir))
            .or_else(|| dir.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_else(|| dir.to_string_lossy().into_owned());
        let check = |typed: &str| {
            let Some(name) = explorer::valid_name(typed) else {
                return Err(crate::i18n::tr().name_invalid.into());
            };
            if dir.join(&name).exists() {
                return Err(crate::i18n::tr().name_exists.replace("{name}", &name)); 
            }
            Ok(())
        };
        let Some(typed) = dialogs::prompt_name(self.hwnd, folder, &dir_label, &check) else {
            return;
        };
        let Some(name) = explorer::valid_name(&typed) else { return };
        match self.explorer.create_named(dir, &name, folder) {
            Ok(path) => {
                if folder {
                    self.explorer.reveal(Some(&path));
                } else {
                    self.open_path(&path.to_string_lossy(), None);
                }
            }
            Err(e) => self.error(&e),
        }
    }

    /// Target directory for sidebar header New File / New Folder buttons.
    pub(super) fn pane_create_dir(&self) -> Option<std::path::PathBuf> {
        let t = self.explorer.target()?;
        if t.kind == explorer::Kind::File {
            t.path.parent().map(std::path::Path::to_path_buf)
        } else {
            Some(t.path)
        }
    }

    /// A command on the folder pane's selected item (or its root).
    pub(super) fn tree_command(&mut self, id: u16) {
        use explorer::*;
        if id == CMD_OPEN_FOLDER {
            return self.open_folder();
        }
        let Some(t) = self.explorer.target() else { return };
        let folder = if t.kind == Kind::File { t.path.parent().map(|p| p.to_path_buf()) } else { Some(t.path.clone()) };
        match id {
            CMD_OPEN if t.kind == Kind::File => self.open_path(&t.path.to_string_lossy(), None),
            CMD_SPLIT_PANE_1..=CMD_SPLIT_PANE_4 if t.kind == Kind::File => {
                self.open_path_in_split_pane(&t.path.to_string_lossy(), Some((id - CMD_SPLIT_PANE_1) as usize));
            }
            CMD_SPLIT_NEW_PANE if t.kind == Kind::File => {
                self.open_path_in_split_pane(&t.path.to_string_lossy(), None);
            }
            CMD_OPEN | CMD_TOGGLE => self.explorer.toggle(),
            CMD_NEW_WINDOW => {
                self.store_settings();
                if let Ok(exe) = std::env::current_exe() {
                    let _ = std::process::Command::new(exe).arg(&t.path).spawn();
                }
            }
            CMD_REVEAL => reveal_in_explorer(&t.path),
            CMD_COPY_PATH => copy_text(self.hwnd, &t.path.to_string_lossy()),
            CMD_COPY_REL_PATH => {
                if let Some(rel) = self.explorer.root().and_then(|r| relative_path(r, &t.path)) {
                    copy_text(self.hwnd, &rel);
                }
            }
            CMD_NEW_FILE | CMD_NEW_FOLDER => {
                if let Some(dir) = folder {
                    self.create_new_in(&dir, id == CMD_NEW_FOLDER);
                }
            }
            CMD_RENAME => self.explorer.start_rename(),
            CMD_DELETE if t.kind != Kind::Root => self.delete_path(&t.path),
            CMD_SET_ROOT if t.kind != Kind::File => self.set_root(Some(t.path), settings::RootKind::Chosen),
            CMD_REFRESH => self.refresh_pane(),
            CMD_COLLAPSE_ALL => self.explorer.collapse_all(),
            CMD_SHOW_HIDDEN => {
                self.settings.show_hidden = !self.settings.show_hidden;
                self.explorer.show_hidden = self.settings.show_hidden;
                self.refresh_pane();
            }
            CMD_CLOSE_FOLDER => self.set_folder(None),
            _ => {}
        }
    }

    /// Delete from the pane: to the Recycle Bin. A tab of a deleted file stays
    /// open, marked modified, so its text can still be saved.
    pub(super) fn delete_path(&mut self, path: &std::path::Path) {
        let inside = |d: &Doc| d.path.as_deref().is_some_and(|p| explorer::rel_components(path, std::path::Path::new(p)).is_some());
        let unsaved = (0..self.docs.len()).any(|i| inside(&self.docs[i]) && self.doc_modified(i));
        if unsaved {
            let name = path.file_name().map_or_else(|| path.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned());
            let tr = crate::i18n::tr();
            let msg = format!("{name} {}", tr.prompt_delete_unsaved_suffix);
            if dialogs::message_box(self.hwnd, APP_NAME, &msg, &[(tr.dlg_delete, IDYES), (tr.dlg_cancel, IDCANCEL)]) != IDYES {
                return;
            }
        }
        if !explorer::recycle(self.hwnd, path) {
            return;
        }
        self.explorer.forget(path);
        for d in self.docs.iter_mut().filter(|d| inside(d)) {
            unsafe { SendMessageW(d.edit, EM_SETMODIFY, 1, 0) };
            d.hist.forget_saved();
        }
        self.update_title();
        self.invalidate_chrome();
    }

    /// Run a folder pane action that came out of a tree notification.
    pub(super) fn folder_action(&mut self, act: explorer::Action) {
        use explorer::Action;
        match act {
            Action::Open(p) => self.open_path(&p.to_string_lossy(), None),
            Action::OpenHit(h) => self.open_hit(&h),
            Action::Toggle(id) => self.explorer.toggle_id(id),
            Action::Command(c) => self.tree_command(c),
            Action::FocusEditor => unsafe {
                SetFocus(self.view());
            },
            Action::FollowTab => self.follow_tab(),
            Action::FocusFilter => unsafe {
                SetFocus(self.explorer.filter_edit);
            },
            Action::RenameRow { row, name } => match self.explorer.rename_row(row, &name) {
                Ok(Some((old, new))) => self.renamed_on_disk(&old, &new),
                Ok(None) => {}
                Err(e) => self.error(&e),
            },
            Action::Drag(p) => unsafe {
                use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_LBUTTON};
                // The OLE drag shows the file's picture and can leave the window
                // (a copy on File Explorer). The capture drag is the fallback.
                if GetKeyState(VK_LBUTTON as i32) < 0 && !crate::dragdrop::drag_file(self.hwnd, &p, self.dpi) {
                    self.drag_file = Some(p);
                    SetCapture(self.hwnd);
                }
            },
            Action::Rename { id, name } => match self.explorer.rename(id, &name) {
                Ok(Some((old, new))) => self.renamed_on_disk(&old, &new),
                Ok(None) => self.follow_tab(),
                Err(e) => {
                    self.error(&e);
                    self.follow_tab();
                }
            },
        }
    }

    /// A file or folder of the pane was renamed: open tabs of it, or of files in it, take the new path.
    fn renamed_on_disk(&mut self, old: &std::path::Path, new: &std::path::Path) {
        let (old, new) = (old.to_string_lossy().into_owned(), new.to_string_lossy().into_owned());
        for d in &mut self.docs {
            if let Some(p) = d.path.as_mut() {
                if explorer::rel_components(std::path::Path::new(&old), std::path::Path::new(p.as_str())).is_some() {
                    *p = format!("{new}{}", &p[old.len()..]);
                }
            }
        }
        self.revealed = None;
        self.update_title();
        self.invalidate_chrome();
    }

    /// Drop of a file dragged out of the pane by the fallback capture drag: on
    /// the editor, or on the title bar and the menu bar, opens it
    /// (`split::drop_target`). The status bar and the pane do not.
    pub(super) fn end_file_drag(&mut self, x: i32, y: i32) {
        let Some(path) = self.drag_file.take() else { return };
        unsafe { ReleaseCapture() };
        let t = self.drop_target_at(x, y, false);
        self.set_drop_highlight(None);
        if let Some(t) = t {
            self.apply_drop(t, crate::dragdrop::Payload::Files(vec![path.to_string_lossy().into_owned()]));
        }
    }

}
