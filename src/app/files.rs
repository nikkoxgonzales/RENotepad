use super::*;

/// The body of File > Properties: one "Label: value" line for each fact.
pub(super) fn properties_text(rows: &[(&str, String)]) -> String {
    rows.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join("\n")
}

impl App {
    // ------------------------------------------------------------ files

    /// False = the user cancelled: the start that asked for the file ends.
    pub(super) fn open_from_command_line(&mut self, arg: &str, forced: Option<Encoding>) -> bool {
        let mut path = std::path::absolute(arg).unwrap_or_else(|_| arg.into());
        if path.is_dir() {
            // A folder (Notepad fails on one) opens in the folder pane.
            self.set_folder(Some(path));
            return true;
        }
        if !path.exists() && path.extension().is_none() {
            path.set_extension("txt");
        }
        let p = path.to_string_lossy().into_owned();
        if path.exists() {
            // In a tab of its own: the active tab can hold a draft that the session gave back.
            self.open_path(&p, forced);
            return true;
        }
        let tr = crate::i18n::tr();
        let msg = format!("{}\n\n{}", tr.msg_file_not_found.replace("{path}", &p), tr.prompt_create_file);
        match dialogs::message_box(self.hwnd, APP_NAME, &msg, &[(tr.dlg_yes, IDYES), (tr.dlg_no, IDNO), (tr.dlg_cancel, IDCANCEL)]) {
            IDYES => match std::fs::File::create(&path) {
                Ok(_) => self.open_path(&p, forced),
                Err(e) => self.error(&format!("{p}\n{e}")),
            },
            IDCANCEL => return false,
            _ => {}
        }
        true
    }

    /// Open a file in its own tab: switch to it if already open, reuse an untouched Untitled tab.
    pub(super) fn open_path(&mut self, path: &str, forced: Option<Encoding>) {
        let same = |d: &Doc| d.path.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(path));
        if let Some(i) = self.docs.iter().position(same) {
            // Opened again, so it moves to the top of the recent files like a first open.
            settings::add_recent(path);
            add_to_shell_recent(path);
            self.switch_to(i);
            if forced.is_some() && !self.modified() {
                self.load(path, forced);
            }
            return;
        }
        let reuse = self.is_pristine(self.cur);
        if !reuse {
            self.new_tab();
        }
        if !self.load(path, forced) && !reuse {
            self.close_tab_with(self.cur, false);
        }
    }

    /// Load a file into the active tab. Images open in the image viewer; very
    /// large files show the non-blocking in-tab gate before reading.
    /// A load that fails leaves the tab as it was: each loader reads its file first.
    pub(super) fn load(&mut self, path: &str, forced: Option<Encoding>) -> bool {
        let len = match std::fs::metadata(path) {
            Ok(m) if m.len() >= MAX_FILE => {
                let t = crate::i18n::tr();
                self.error(&format!("{}{path}{}{APP_NAME}{}", t.file_too_large_prefix, t.file_too_large_mid, t.file_too_large_suffix));
                return false;
            }
            Ok(m) => m.len(),
            Err(e) => {
                self.error(&format!("{path}\n{e}"));
                return false;
            }
        };
        if forced.is_none() {
            // Large native files gate like Image/Rtf: the viewer parses the
            // whole file into memory up front, so an explicit "Open anyway"
            // confirms that cost. Pdf (WinRT renders on demand / metadata
            // only) and Zip (central-directory listing only, entries are
            // never decompressed) stay ungated at any size below MAX_FILE.
            let kind = route_doc_kind(path);
            if len < gate::threshold() || matches!(kind, DocKind::Pdf | DocKind::Zip) {
                if let Some(ok) = self.load_viewer(path, kind) {
                    return ok;
                }
            }
        }
        let gate_kind = if forced.is_none() {
            // A native viewer file over the threshold gets the plain Large
            // card ("Open file"), not the Binary card classify() would give
            // its extension; "Open anyway" re-enters the viewer.
            match route_doc_kind(path) {
                DocKind::Spreadsheet | DocKind::Docx | DocKind::Csv | DocKind::Rtf
                    if len >= gate::threshold() =>
                {
                    Some(gate::GateKind::Large)
                }
                _ => gate::classify(path, len),
            }
        } else if len >= gate::threshold() {
            Some(gate::GateKind::Large)
        } else {
            None
        };
        if let Some(kind) = gate_kind {
            self.clear_views();
            self.show_gate(path, len, kind, forced);
            return true;
        }
        self.load_text(path, forced, false)
    }

    /// Load `path` into the viewer of `kind`, or None: that kind is text.
    pub(super) fn load_viewer(&mut self, path: &str, kind: DocKind) -> Option<bool> {
        Some(match kind {
            DocKind::Image(k) => self.load_image(path, k),
            DocKind::Pdf => self.load_pdf(path),
            DocKind::Spreadsheet => self.load_spreadsheet(path),
            DocKind::Zip => self.load_zip(path),
            DocKind::Docx => self.load_docx(path),
            DocKind::Csv => self.load_csv(path),
            DocKind::Rtf => self.load_rtf(path),
            DocKind::Text | DocKind::Markdown => return None,
        })
    }

    /// Back to a bare editor. Only after the new file is read: a tab that lost
    /// its viewer but kept its path would save its empty editor over the file.
    /// The caller shows the tab again (switch_to) when its new content is in.
    fn clear_views(&mut self) {
        // Cleared first: destroying the focused preview sends WM_SETFOCUS, which focuses view().
        let p = std::mem::replace(&mut self.doc_mut().preview, std::ptr::null_mut());
        if !p.is_null() {
            unsafe { DestroyWindow(p) };
        }
        self.clear_image_and_gate();
    }

    /// Load the active tab's file again, after another program changed it, in
    /// the view that the tab shows now: its viewer, or the raw text or hex view.
    fn reload(&mut self, path: &str) {
        let d = self.doc();
        let (kind, enc) = (d.kind, d.encoding);
        let previewed = !d.preview.is_null();
        let raw = !previewed && d.image_view.is_null() && d.table_view.is_null();
        if let Some((_, forced, _)) = d.pending_gate {
            self.load(path, forced);
        } else if !std::fs::metadata(path).is_ok_and(|m| m.len() < MAX_FILE) {
            self.load(path, Some(enc)); // shows the error
        } else if d.image_hex_readonly && kind == DocKind::Text {
            self.load_hex(path);
        } else if d.binary_readonly {
            if self.load_text(path, Some(enc), true) {
                self.set_binary_readonly();
            }
        } else if raw && matches!(kind, DocKind::Csv | DocKind::Rtf) {
            if self.load_text(path, Some(enc), false) {
                self.doc_mut().kind = kind;
                self.switch_to(self.cur);
            }
        } else if let Some(ok) = self.load_viewer(path, kind) {
            if ok && raw && matches!(kind, DocKind::Image(_)) {
                self.toggle_image_view();
            }
        } else if self.load(path, Some(enc)) && previewed && self.gate().is_null() {
            self.set_preview(true);
        }
    }

    /// The active tab's text is a binary file, decoded: to look at, not to edit.
    pub(super) fn set_binary_readonly(&mut self) {
        unsafe {
            SendMessageW(self.edit(), EM_SETREADONLY, 1, 0);
            if !self.split_clone_edit.is_null() {
                SendMessageW(self.split_clone_edit, EM_SETREADONLY, 1, 0); // the second pane of the same tab
            }
        }
        self.doc_mut().binary_readonly = true;
        self.update_status();
    }

    /// The tab's file is not in its editor: a viewer read it, or the gate
    /// waits. That editor is empty, so its text must never be saved.
    fn no_text(&self) -> bool {
        let d = self.doc();
        matches!(d.kind, DocKind::Pdf | DocKind::Spreadsheet | DocKind::Zip | DocKind::Docx)
            || !d.image_view.is_null()
            || !d.pdf_view.is_null()
            || !d.gate.is_null()
    }

    /// Nothing in this tab's editor may change: it is hidden and empty, or a
    /// hex dump or a decoded binary to look at.
    pub(super) fn view_only(&self) -> bool {
        self.no_text() || self.doc().binary_readonly || self.doc().image_hex_readonly
    }

    pub(super) fn load_image(&mut self, path: &str, kind: image_view::ImageKind) -> bool {
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) => {
                self.error(&format!("{path}\n{e}"));
                return false;
            }
        };
        let iv = image_view::create(self.hwnd, kind, &bytes, path);
        self.clear_views();
        let d = self.doc_mut();
        d.path = Some(path.to_string());
        d.encoding = Encoding::Utf8;
        d.kind = DocKind::Image(kind);
        d.image_kind = Some(kind);
        d.image_view = iv;
        d.image_hex_readonly = false;
        d.large_mode = false;
        d.disk_stamp = file_stamp(path);
        d.hist.reset();
        settings::add_recent(path);
        add_to_shell_recent(path);
        self.switch_to(self.cur);
        self.follow_tab();
        true
    }


    pub(super) fn load_pdf(&mut self, path: &str) -> bool {
        let pv = pdf_view::create(self.hwnd, path);
        self.clear_views();
        let d = self.doc_mut();
        d.path = Some(path.to_string());
        d.kind = DocKind::Pdf;
        d.encoding = Encoding::Utf8;
        d.pdf_view = pv;
        d.disk_stamp = file_stamp(path);
        d.hist.reset();
        settings::add_recent(path);
        add_to_shell_recent(path);
        self.switch_to(self.cur);
        self.follow_tab();
        true
    }

    pub(super) fn load_csv(&mut self, path: &str) -> bool {
        if !self.load_text(path, None, false) {
            return false;
        }
        let text = String::from_utf16_lossy(&self.doc().shadow);
        let model = table_view::parse_csv_tsv(&text, path);
        let tv = table_view::create(self.hwnd, model);
        let d = self.doc_mut();
        d.kind = DocKind::Csv;
        d.table_view = tv;
        self.switch_to(self.cur);
        self.follow_tab();
        true
    }

    pub(super) fn load_spreadsheet(&mut self, path: &str) -> bool {
        let model = match table_view::load_spreadsheet(path) {
            Ok(m) => m,
            Err(e) => {
                self.error(&format!("{path}
{e}"));
                return false;
            }
        };
        let tv = table_view::create(self.hwnd, model);
        self.clear_views();
        let d = self.doc_mut();
        d.path = Some(path.to_string());
        d.kind = DocKind::Spreadsheet;
        d.encoding = Encoding::Utf8;
        d.table_view = tv;
        d.disk_stamp = file_stamp(path);
        d.hist.reset();
        settings::add_recent(path);
        add_to_shell_recent(path);
        self.switch_to(self.cur);
        self.follow_tab();
        true
    }

    pub(super) fn load_zip(&mut self, path: &str) -> bool {
        let model = match table_view::load_zip(path) {
            Ok(m) => m,
            Err(e) => {
                self.error(&format!("{path}
{e}"));
                return false;
            }
        };
        let tv = table_view::create(self.hwnd, model);
        self.clear_views();
        let d = self.doc_mut();
        d.path = Some(path.to_string());
        d.kind = DocKind::Zip;
        d.encoding = Encoding::Utf8;
        d.table_view = tv;
        d.disk_stamp = file_stamp(path);
        d.hist.reset();
        settings::add_recent(path);
        add_to_shell_recent(path);
        self.switch_to(self.cur);
        self.follow_tab();
        true
    }

    pub(super) fn load_rtf(&mut self, path: &str) -> bool {
        if !self.load_text(path, None, false) {
            return false;
        }
        self.doc_mut().kind = DocKind::Rtf;
        if self.preview().is_null() {
            self.set_preview(true);
        } else {
            self.render_preview(self.cur); // the live split's pane, rendered as Markdown until now
        }
        self.follow_tab();
        true
    }

    pub(super) fn load_docx(&mut self, path: &str) -> bool {
        let doc = match docx_view::load_docx(path) {
            Ok(d) => d,
            Err(e) => {
                self.error(&format!("{path}
{e}"));
                return false;
            }
        };
        self.clear_views();
        let d = self.doc_mut();
        d.path = Some(path.to_string());
        d.kind = DocKind::Docx;
        d.encoding = Encoding::Utf8;
        d.docx_doc = Some(doc);
        d.disk_stamp = file_stamp(path);
        d.hist.reset();
        settings::add_recent(path);
        add_to_shell_recent(path);
        self.set_preview(true);
        self.follow_tab();
        true
    }

    pub(super) fn load_text(&mut self, path: &str, forced: Option<Encoding>, large_mode: bool) -> bool {
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) => {
                self.error(&format!("{path}\n{e}"));
                return false;
            }
        };
        let covered = self.overlay_active() || !self.preview().is_null();
        self.clear_views();
        unsafe { SendMessageW(self.edit(), EM_SETREADONLY, 0, 0) };
        self.doc_mut().large_mode = large_mode;
        self.doc_mut().binary_readonly = false;
        let ec = editorconfig::resolve(path);
        // A new (empty) file saves in .editorconfig's charset.
        let enc = forced.unwrap_or_else(|| match ec.charset {
            Some(c) if bytes.is_empty() => c,
            _ => encoding::detect(&bytes),
        });
        let mut content = encoding::decode(&bytes, enc);
        nul_to_space(&mut content);
        // A binary file opened as text with a chosen encoding (Open, /A, /W)
        // skipped the gate. When its bytes do not survive the decode, look only.
        let lossy_binary = forced.is_some()
            && matches!(gate::classify(path, bytes.len() as u64), Some(gate::GateKind::Binary { .. }))
            && encoding::encode(&content, enc, false).ok().as_deref() != Some(&bytes[..]);
        // A minified .json opens formatted, not marked as changed: a save
        // writes it formatted. Text that is not JSON opens as it is.
        let formatted = !large_mode && self.settings.format_json && json::is_json(path) && json::is_one_line(&content) && {
            match json::format(&content, &[13, 10]) {
                Ok(f) if f != content => {
                    content = f;
                    true
                }
                _ => false,
            }
        };
        // A big text needs the vertical bar on any screen. Showing it after the
        // text is in narrows the text, and a wrapped text wraps again (240 ms
        // for 500 KB). A wrong guess costs only that: fit_scrollbars corrects it.
        if self.settings.wrap && content.len() > 200_000 && !self.bars.0 {
            self.bars.0 = true;
            self.layout();
        }
        let e = self.edit();
        unsafe {
            SendMessageW(e, WM_SETREDRAW, 0, 0);
            SUPPRESS.with(|f| f.set(true));
            set_edit_text(e, &content);
            SUPPRESS.with(|f| f.set(false));
            SendMessageW(e, EM_SETENDOFLINE, EC_ENDOFLINE_DETECTFROMCONTENT, 0);
            // A text with no line break yet (a new or one-line file) takes
            // .editorconfig's end_of_line: for the lines typed and the status bar.
            // A file that has line breaks keeps its own.
            if let Some(eol) = ec.end_of_line {
                if !content.iter().any(|&c| c == 10 || c == 13) {
                    SendMessageW(e, EM_SETENDOFLINE, eol_mode(eol), 0);
                }
            }
            SendMessageW(e, EM_EMPTYUNDOBUFFER, 0, 0);
            SendMessageW(e, EM_SETMODIFY, 0, 0);
            SendMessageW(e, EM_SETSEL, 0, 0);
            SendMessageW(e, EM_SCROLLCARET, 0, 0);
            SendMessageW(e, WM_SETREDRAW, 1, 0);
            InvalidateRect(e, std::ptr::null(), 0);
        }
        let def = self.default_indent();
        let d = self.doc_mut();
        d.path = Some(path.to_string());
        d.kind = if markdown::is_markdown(path) { DocKind::Markdown } else { DocKind::Text };
        d.encoding = enc;
        d.disk_stamp = file_stamp(path);
        // The toggled `<details>` numbers belong to the text that this load replaced.
        d.details.clear();
        d.hist.reset();
        d.bookmarks.clear();
        d.brackets = None;
        let log = text::is_log_file(&content);
        let end = content.len();
        d.rev = d.rev.wrapping_add(1);
        d.shadow = content;
        d.ec = ec;
        d.detect_indent(def);
        if covered {
            self.switch_to(self.cur); // the editor shows, or the live split's preview of the new text
        }
        // The control sends no EN_CHANGE for a whole new text: the second pane of the same file follows here.
        self.sync_split_edit(false);
        if log {
            unsafe {
                SendMessageW(e, EM_SETSEL, end, end as isize);
                SendMessageW(e, EM_SCROLLCARET, 0, 0);
            }
            self.replace_sel(&text::timestamp(true));
        }
        self.queue_shell_recent(path);
        settings::add_recent(path);
        self.update_title();
        self.invalidate_chrome();
        self.set_message(if formatted { crate::i18n::tr().msg_json_formatted_on_open } else { "" });
        self.update_status();
        self.fit_scrollbars();
        if lossy_binary {
            self.set_binary_readonly();
        }
        true
    }


    pub(super) fn toggle_follow_tail(&mut self) {
        if self.doc().path.is_none() {
            return;
        }
        let on = !self.doc().follow_tail;
        self.doc_mut().follow_tail = on;
        self.schedule_autosave();
        if on {
            unsafe { SetTimer(self.hwnd, TAIL_TIMER, 500, None) };
            let e = self.edit();
            let end = self.doc().shadow.len();
            unsafe {
                SendMessageW(e, EM_SETSEL, end, end as isize);
                SendMessageW(e, EM_SCROLLCARET, 0, 0);
            }
            self.set_message(crate::i18n::tr().msg_following_tail);
        } else {
            if !self.docs.iter().any(|d| d.follow_tail) {
                unsafe { KillTimer(self.hwnd, TAIL_TIMER) };
            }
            self.set_message("");
        }
    }

    /// Reload an unmodified file in Follow tail mode and scroll to its end.
    pub(super) fn reload_tail(&mut self, path: &str) {
        if self.overlay_active() || self.view_only() {
            // The text of a viewer or a hex view is not what shows: load the view again.
            self.doc_mut().disk_stamp = file_stamp(path);
            return self.reload(path);
        }
        let Ok(meta) = std::fs::metadata(path) else { return };
        if meta.len() >= MAX_FILE {
            return;
        }
        let Ok(bytes) = std::fs::read(path) else { return };
        let enc = self.doc().encoding;
        let mut content = encoding::decode(&bytes, enc);
        nul_to_space(&mut content);
        let end = content.len();
        let e = self.edit();
        unsafe {
            SendMessageW(e, WM_SETREDRAW, 0, 0);
            SUPPRESS.with(|f| f.set(true));
            set_edit_text(e, &content);
            SUPPRESS.with(|f| f.set(false));
            SendMessageW(e, EM_SETMODIFY, 0, 0);
            SendMessageW(e, EM_SETSEL, end, end as isize);
            SendMessageW(e, EM_SCROLLCARET, 0, 0);
            SendMessageW(e, WM_SETREDRAW, 1, 0);
            InvalidateRect(e, std::ptr::null(), 0);
        }
        let def = self.default_indent();
        let d = self.doc_mut();
        d.disk_stamp = file_stamp(path);
        d.hist.reset();
        d.brackets = None;
        d.rev = d.rev.wrapping_add(1);
        d.shadow = content;
        d.ec = editorconfig::resolve(path);
        d.detect_indent(def);
        self.sync_split_edit(false);
        self.render_preview(self.cur);
        self.update_status();
        self.fit_scrollbars();
    }

    pub(super) fn poll_tail(&mut self) {
        if !self.docs.iter().any(|d| d.follow_tail) {
            unsafe { KillTimer(self.hwnd, TAIL_TIMER) };
            return;
        }
        if !self.doc().follow_tail || self.modified() || !self.preview().is_null() || !self.gate().is_null() {
            return;
        }
        let Some(path) = self.doc().path.clone() else { return };
        let Some(now) = file_stamp(&path) else { return };
        if self.doc().disk_stamp != Some(now) {
            self.reload_tail(&path);
        }
    }

    /// Check whether the active tab's file changed on disk since last load/save.
    pub(super) fn check_external_change(&mut self) {
        if self.prompting_reload || CLOSING.with(|c| c.get()) || unsafe { IsWindowVisible(self.hwnd) == 0 } {
            return;
        }
        let Some(path) = self.doc().path.clone() else { return };
        let Some(prev) = self.doc().disk_stamp else { return };
        let Some(now) = file_stamp(&path) else { return };
        if now == prev {
            return;
        }
        // Update stamp first so we never prompt twice for the same disk version.
        self.doc_mut().disk_stamp = Some(now);
        if self.doc().follow_tail && !self.modified() {
            self.reload_tail(&path);
            return;
        }
        self.prompting_reload = true;
        let tr = crate::i18n::tr();
        let msg = format!("{path}\n\n{}", tr.prompt_reload_body);
        let ans = dialogs::message_box(self.hwnd, APP_NAME, &msg, &[(tr.dlg_reload, IDYES), (tr.dlg_keep_mine, IDNO)]);
        self.prompting_reload = false;
        if ans == IDYES {
            self.reload(&path);
        } else if !self.image_view().is_null() {
            image_view::mark_unsaved(self.image_view());
        } else if !self.view_only() {
            // The text is not what is on disk now: it is unsaved, and no undo step makes it saved.
            self.doc_mut().hist.forget_saved();
            unsafe { SendMessageW(self.edit(), EM_SETMODIFY, 1, 0) };
            self.schedule_autosave();
            self.update_title();
        }
    }

    /// Before Save writes the tab's own file: if another program changed or
    /// deleted it since the tab loaded or saved, ask Reload / Keep mine /
    /// Cancel. True = go ahead and overwrite.
    fn guard_external_change(&mut self, path: &str) -> bool {
        let SaveGuard::Changed(deleted) = save_guard(self.doc().disk_stamp, file_stamp(path)) else { return true };
        let tr = crate::i18n::tr();
        let body = if deleted { tr.prompt_overwrite_deleted_body } else { tr.prompt_overwrite_body };
        let msg = format!("{path}\n\n{body}");
        let mut buttons: Vec<(&str, i32)> = Vec::new();
        if !deleted {
            buttons.push((tr.dlg_reload, IDYES));
        }
        buttons.push((tr.dlg_keep_mine, IDNO));
        buttons.push((tr.dlg_cancel, IDCANCEL));
        self.prompting_reload = true;
        let ans = dialogs::message_box(self.hwnd, APP_NAME, &msg, &buttons);
        self.prompting_reload = false;
        match ans {
            x if x == IDYES => {
                self.reload(path);
                false // reloaded: nothing of ours is saved
            }
            x if x == IDNO => true, // overwrite, on purpose
            _ => false,             // cancelled: keep our edits, write nothing
        }
    }

    /// Write the active tab to `path`. `own_path` is true only for Save
    /// (and Save All through it): the tab's own file, where an external
    /// change must be asked about first. Save As passes false: the file
    /// dialog already confirmed overwriting the path the user picked,
    /// even when that is this tab's own file.
    pub(super) fn write(&mut self, path: &str, enc: Encoding, own_path: bool) -> bool {
        // The one place that writes an editor to disk. A viewer's empty editor
        // never goes to a file; a hex dump or a decoded binary never to its own.
        let d = self.doc();
        let dump = d.binary_readonly || d.image_hex_readonly;
        if self.no_text() || (dump && d.path.as_deref().is_some_and(|p| same_file(p, path))) {
            self.set_message(crate::i18n::tr().msg_view_only);
            return false;
        }
        // Never silently replace changes another program made since the
        // tab loaded or last saved. The activate-time check only covers
        // the active tab while the window is being reactivated, so a
        // background tab (Save All switches to it here) or an edit made
        // while RENotepad kept focus would be clobbered.
        if own_path && !self.guard_external_change(path) {
            return false;
        }
        self.apply_save_fixups(path);
        let content = get_edit_text(self.edit());
        let bytes = match encoding::encode(&content, enc, false) {
            Ok(b) => b,
            Err(()) => {
                let tr = crate::i18n::tr();
                if dialogs::message_box(self.hwnd, APP_NAME, tr.prompt_unicode_ansi, &[(tr.dlg_ok, IDOK), (tr.dlg_cancel, IDCANCEL)]) != IDOK {
                    return false;
                }
                encoding::encode(&content, enc, true).unwrap_or_default()
            }
        };
        if let Err(e) = write_file(path, &bytes) {
            self.error(&format!("{path}\n{e}"));
            return false;
        }
        let def = self.default_indent();
        let d = self.doc_mut();
        let moved = d.path.as_deref().map(|p| std::path::Path::new(p).parent()) != Some(std::path::Path::new(path).parent());
        let renamed = !d.path.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(path));
        d.path = Some(path.to_string());
        d.encoding = enc;
        d.disk_stamp = file_stamp(path);
        if renamed {
            // Another file: its own .editorconfig.
            d.ec = editorconfig::resolve(path);
            d.detect_indent(def);
        }
        settings::add_recent(path);
        if moved {
            // Pictures and relative links resolve against the new folder.
            self.render_preview(self.cur);
        }
        unsafe { SendMessageW(self.edit(), EM_SETMODIFY, 0, 0) };
        self.doc_mut().hist.mark_saved();
        crate::session::cleanup_buffer(&self.session_dir, &crate::session::buffer_filename(self.doc().session_id));
        self.schedule_autosave();
        self.update_title();
        self.invalidate_chrome();
        self.update_status();
        true
    }

    pub(super) fn save(&mut self) -> bool {
        if !self.pdf_view().is_null() {
            return match self.doc().path.clone() {
                Some(p) => self.guard_external_change(&p) && self.save_pdf_to(&p),
                None => self.save_as(),
            };
        }
        if image_view::is_editable(self.image_view()) {
            // PNG, JPEG and BMP save in place; SVG, GIF and the rest keep their source and go to Save As.
            return match self.doc().path.clone() {
                // Nothing to write: a JPEG would only lose quality.
                Some(p) if !self.modified() && self.doc().disk_stamp.is_some() && self.doc().disk_stamp == file_stamp(&p) => true,
                Some(p) if crate::image_edit::format_for_path(&p).is_some() => self.guard_external_change(&p) && self.save_image_to(&p),
                _ => self.save_as(),
            };
        }
        match self.doc().path.clone() {
            Some(p) => self.write(&p, self.doc().encoding, true),
            None => self.save_as(),
        }
    }

    fn save_pdf_to(&mut self, path: &str) -> bool {
        match pdf_view::save(self.pdf_view(), path) {
            Ok(()) => {
                if self.doc().path.as_deref() != Some(path) {
                    settings::add_recent(path);
                }
                self.doc_mut().path = Some(path.to_string());
                self.doc_mut().disk_stamp = file_stamp(path);
                self.update_title();
                self.invalidate_chrome();
                self.update_status();
                true
            }
            Err(e) => {
                self.error(&e);
                false
            }
        }
    }

    fn save_image_to(&mut self, path: &str) -> bool {
        match image_view::save(self.image_view(), path) {
            Ok(()) => {
                let moved = self.doc().path.as_deref() != Some(path);
                let d = self.doc_mut();
                d.path = Some(path.to_string());
                d.disk_stamp = file_stamp(path);
                if moved {
                    if let Some(k) = image_view::detect(path) {
                        d.kind = DocKind::Image(k);
                        d.image_kind = Some(k);
                    }
                    settings::add_recent(path);
                }
                self.update_title();
                self.invalidate_chrome();
                self.update_status();
                true
            }
            Err(e) => {
                self.error(&format!("{}{e}", crate::i18n::tr().img_save_failed_prefix));
                false
            }
        }
    }

    pub(super) fn save_as(&mut self) -> bool {
        if image_view::is_editable(self.image_view()) {
            return match filedlg::save_image_as(self.hwnd, self.doc().path.as_deref()) {
                Some(path) => self.save_image_to(&path),
                None => false,
            };
        }
        if !self.pdf_view().is_null() {
            return match filedlg::save_pdf_as(self.hwnd, self.doc().path.as_deref()) {
                Some(path) => self.save_pdf_to(&path),
                None => false,
            };
        }
        if self.no_text() {
            self.set_message(crate::i18n::tr().msg_view_only);
            return false;
        }
        match filedlg::save_as(self.hwnd, self.doc().path.as_deref(), self.doc().encoding) {
            Some(picked) => {
                let mut enc = picked.encoding.unwrap_or(self.doc().encoding);
                // An untitled tab saved to a new file, with the encoding left as
                // it was: .editorconfig's charset decides.
                if self.doc().path.is_none() && enc == self.doc().encoding && !std::path::Path::new(&picked.path).exists() {
                    if let Some(c) = editorconfig::resolve(&picked.path).charset {
                        enc = c;
                    }
                }
                self.write(&picked.path, enc, false)
            }
            None => false,
        }
    }

    /// Before Save writes `path`: trim the spaces and tabs at line ends (Settings ›
    /// Trim trailing whitespace on save, or the file's .editorconfig
    /// trim_trailing_whitespace, which wins), never a Markdown hard line
    /// break; and end the text with a line break when .editorconfig says
    /// insert_final_newline = true. One undo step; the caret keeps its line
    /// and column where it can.
    fn apply_save_fixups(&mut self, path: &str) {
        let d = self.doc();
        if d.large_mode || self.view_only() || self.edit().is_null() {
            return;
        }
        // Spaces and tabs at a line end are data here: the last cells of a CSV
        // or TSV row, a space between two words of an RTF text.
        if matches!(route_doc_kind(path), DocKind::Csv | DocKind::Rtf) {
            return;
        }
        let same = d.path.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(path));
        let ec = if same { d.ec.clone() } else { editorconfig::resolve(path) };
        let trim = ec.trim_trailing_whitespace.unwrap_or(self.settings.trim_on_save);
        let eol: &[u16] = match unsafe { SendMessageW(self.edit(), EM_GETENDOFLINE, 0, 0) } as usize {
            EC_ENDOFLINE_LF => &[10],
            EC_ENDOFLINE_CR => &[13],
            _ => &[13, 10],
        };
        let final_eol = (ec.insert_final_newline == Some(true)).then_some(eol);
        if !trim && final_eol.is_none() {
            return;
        }
        if let Some(ed) = lines::save_fixups(&self.doc().shadow, self.sel(), trim, markdown::is_markdown(path), final_eol) {
            self.apply_edit_preserving_scroll(ed);
        }
    }

    pub(super) fn save_all(&mut self) {
        let back = self.cur;
        for i in 0..self.docs.len() {
            if self.doc_modified(i) {
                self.switch_to(i);
                if !self.save() {
                    return; // cancelled: stay on the tab that needs attention
                }
            }
        }
        self.switch_to(back);
    }

    /// true = go ahead (saved or discarded), false = user cancelled.
    pub(super) fn check_save(&mut self) -> bool {
        if !self.modified() {
            return true;
        }
        let tr = crate::i18n::tr();
        let name = self.doc().path.clone().unwrap_or_else(|| tr.untitled.into());
        let msg = tr.prompt_save.replace("{name}", &name);
        match dialogs::message_box(self.hwnd, APP_NAME, &msg, &[(tr.dlg_save, IDYES), (tr.dlg_dont_save, IDNO), (tr.dlg_cancel, IDCANCEL)]) {
            IDYES => self.save(),
            IDNO => true,
            _ => false,
        }
    }

    pub(super) fn open(&mut self) {
        if let Some(picked) = filedlg::open(self.hwnd, self.doc().path.as_deref()) {
            self.open_path(&picked.path, picked.encoding);
        }
    }

    pub(super) fn error(&self, msg: &str) {
        dialogs::message_box(self.hwnd, APP_NAME, msg, &[(crate::i18n::tr().dlg_ok, IDOK)]);
    }

    pub(super) fn print(&mut self, ask: bool) {
        print::set_page(&self.settings.page);
        self.print_tab(ask);
        if let Some(p) = print::page() {
            self.settings.page = p;
        }
    }

    fn print_tab(&mut self, ask: bool) {
        let title = self.tab_title(self.cur);
        if !self.pdf_view().is_null() {
            if let Err(e) = pdf_view::print_document(self.pdf_view(), self.hwnd, &title, ask) {
                self.error(&e);
            }
            return;
        }
        if !self.image_view().is_null() {
            if let Err(e) = image_view::print_image(self.image_view(), self.hwnd, &title, ask) {
                self.error(&e);
            }
            return;
        }
        let content = get_edit_text(self.edit());
        let s = &self.settings;
        let job = print::Job { text: &content, title: &title, face: &s.face, point_size: s.point_size, weight: s.weight, italic: s.italic, margins: s.margins, tab_width: s.tab_width };
        if let Err(e) = print::print(self.hwnd, &job, ask) {
            self.error(&e);
        }
    }

    /// File > New image: a blank canvas in a new image tab.
    pub(super) fn new_image(&mut self) {
        if let Some((w, h, transparent)) = dialogs::new_image(self.hwnd, "1280 x 720") {
            let iv = image_view::create_blank(self.hwnd, w, h, transparent);
            self.open_new_image(iv);
        }
    }

    /// File > New image from clipboard (Ctrl+Shift+V): the clipboard picture in a new image tab.
    pub(super) fn new_image_from_clipboard(&mut self) {
        match crate::image_edit::paste_from_clipboard(self.hwnd) {
            Some(c) => {
                let iv = image_view::create_from_canvas(self.hwnd, c);
                self.open_new_image(iv);
            }
            None => self.set_message(crate::i18n::tr().msg_no_clipboard_image),
        }
    }

    /// Shows a new image view in an untouched Untitled text tab, else in a new tab.
    fn open_new_image(&mut self, iv: HWND) {
        if iv.is_null() {
            return;
        }
        let reuse = self.is_pristine(self.cur) && !self.overlay_active() && self.doc().kind == DocKind::Text;
        if !reuse {
            self.new_tab();
        }
        let kind = image_view::ImageKind::Raster("PNG");
        let d = self.doc_mut();
        d.path = None;
        d.kind = DocKind::Image(kind);
        // No View hex button: there are no file bytes yet. Save As sets it.
        d.image_kind = None;
        d.image_view = iv;
        d.encoding = Encoding::Utf8;
        d.image_hex_readonly = false;
        d.large_mode = false;
        d.disk_stamp = None;
        d.hist.reset();
        self.switch_to(self.cur);
        self.update_title();
        self.invalidate_chrome();
        self.update_status();
    }

    /// Edit > Go to (Ctrl+G) and a click on "Page X of N" on a PDF tab.
    pub(super) fn pdf_goto(&mut self) {
        let pdf = self.pdf_view();
        let (cur, total) = pdf_view::page_info(pdf);
        if total == 0 {
            return;
        }
        if let Some(p) = dialogs::goto_page(self.hwnd, cur.max(1), total) {
            pdf_view::go_to_page(pdf, p);
            self.update_status();
        }
    }

    /// File > Properties: the facts of the active tab's file, with Resize for an image.
    pub(super) fn show_properties(&mut self) {
        const ID_RESIZE: i32 = 1003;
        let tr = crate::i18n::tr();
        let size = match self.file_size() {
            Some(n) => format!("{} ({} bytes)", status::format_bytes(n), group(n as usize)),
            None => tr.prop_not_saved.to_string(),
        };
        let mut rows: Vec<(&str, String)> = Vec::new();
        let iv = self.image_view();
        let pdf = self.pdf_view();
        let tv = self.table_view();
        if let Some(i) = image_view::info(iv) {
            rows.push((tr.prop_dimensions, tr.status_size_px.replace("{w}", &i.w.to_string()).replace("{h}", &i.h.to_string())));
            rows.push((tr.prop_format, if i.bpp > 0 { format!("{} · {}-bit", i.format, i.bpp) } else { i.format.to_string() }));
            rows.push((tr.prop_layers, i.layers.to_string()));
        } else if let Some(pdf_view::Info { pages, page_pt, edits }) = pdf_view::info(pdf) {
            rows.push((tr.prop_pages, pages.to_string()));
            if let Some((w, h)) = page_pt {
                rows.push((tr.prop_page_size, tr.status_page_pt.replace("{w}", &format!("{}", w.round())).replace("{h}", &format!("{}", h.round()))));
            }
            rows.push((tr.prop_annotations, edits.to_string()));
            rows.push((tr.prop_format, "PDF".into()));
        } else if let Some((rows_n, cols, kind)) = table_view::dims(tv) {
            rows.push((tr.prop_rows, group(rows_n)));
            rows.push((tr.prop_columns, cols.to_string()));
            rows.push((tr.prop_format, kind));
        } else {
            let (_, chars) = self.char_counts();
            let lines = unsafe { SendMessageW(self.edit(), EM_GETFILELINECOUNT, 0, 0) }.max(1) as usize;
            rows.push((tr.prop_lines, group(lines)));
            rows.push((tr.prop_chars, group(chars)));
            rows.push((tr.prop_encoding, self.doc().encoding.label().to_string()));
        }
        rows.push((tr.prop_size, size));
        rows.push((tr.prop_path, self.doc().path.clone().unwrap_or_else(|| tr.prop_not_saved.to_string())));
        let text = properties_text(&rows);
        let resize = image_view::is_editable(iv);
        let buttons: &[(&str, i32)] = if resize { &[(tr.dlg_ok, IDOK), (tr.dlg_props_resize, ID_RESIZE)] } else { &[(tr.dlg_ok, IDOK)] };
        let title = format!("{} - {}", tr.dlg_props_title, self.tab_title(self.cur));
        if dialogs::message_box(self.hwnd, &title, &text, buttons) == ID_RESIZE {
            image_view::resize(iv);
            self.update_title();
            self.invalidate_chrome();
            self.update_status();
        }
    }

}
