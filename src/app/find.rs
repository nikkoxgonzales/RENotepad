use super::*;
use crate::dialogs::{COMBOBOX, STATIC};

use crate::settings::FIND_HISTORY_MAX;
use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, VK_F3};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

const CB_ADDSTRING: u32 = 0x0143;
const CB_GETCURSEL: u32 = 0x0147;
const CB_GETLBTEXTLEN: u32 = 0x0149;
const CB_GETDROPPEDSTATE: u32 = 0x0157;
const CB_RESETCONTENT: u32 = 0x014B;
const CB_SETEDITSEL: u32 = 0x0142;
const CBS_DROPDOWN: u32 = 0x0002;
const CBS_AUTOHSCROLL: u32 = 0x0040;
const SS_NOPREFIX: u32 = 0x80;
const SS_ENDELLIPSIS: u32 = 0x4000;
const CBN_SELCHANGE: u32 = 1;
const CBN_EDITCHANGE: u32 = 5;

/// The line of the dialog says "3 of 12" while the user types, and the editor marks the
/// matches (marks.rs). One worker does both, so that the keys never wait, and only after a
/// pause. This number belongs to the last thing that the user did: a worker with an older
/// one ends, and its answer does not count.
static COUNTING: AtomicU64 = AtomicU64::new(0);
/// The workers that run. A worker cannot end in the middle of one slow step of a regex, so
/// no more than two run side by side: each has a copy of the text.
static WORKERS: AtomicUsize = AtomicUsize::new(0);
const MOST_WORKERS: usize = 2;
const PLACE_TIMER: usize = 1;
const PLACE_PAUSE_MS: u32 = 150;
/// To the dialog: LPARAM = Box<Counted>.
const WM_FIND_PLACE: u32 = WM_APP + 1;

/// To the dialog, after a search selected a match: go out of its way.
const WM_FIND_CLEAR: u32 = WM_APP + 2;

/// The place for a window of the size of r that lies on the screen part work.
fn on_screen(r: RECT, work: RECT) -> (i32, i32) {
    let fit = |at: i32, size: i32, lo: i32, hi: i32| at.min(hi - size).max(lo);
    (fit(r.left, r.right - r.left, work.left, work.right), fit(r.top, r.bottom - r.top, work.top, work.bottom))
}

/// The nearest place for the dialog where it does not cover hit: above, below, left or
/// right of it. None: it does not cover it, or no place is free.
fn clear_of(dlg: RECT, hit: RECT, work: RECT) -> Option<(i32, i32)> {
    if dlg.left >= hit.right || hit.left >= dlg.right || dlg.top >= hit.bottom || hit.top >= dlg.bottom {
        return None;
    }
    let (w, h) = (dlg.right - dlg.left, dlg.bottom - dlg.top);
    let (x, y) = on_screen(dlg, work);
    [(x, hit.top - h), (x, hit.bottom), (hit.left - w, y), (hit.right, y)]
        .into_iter()
        .filter(|&(x, y)| on_screen(RECT { left: x, top: y, right: x + w, bottom: y + h }, work) == (x, y))
        .min_by_key(|&(x, y)| (x - dlg.left).abs() + (y - dlg.top).abs())
}

/// The part of the nearest screen that the taskbar leaves free.
unsafe fn work_area(near: RECT) -> RECT {
    let mut mi: MONITORINFO = std::mem::zeroed();
    mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(MonitorFromRect(&near, MONITOR_DEFAULTTONEAREST), &mut mi);
    mi.rcWork
}

unsafe fn window_rect(h: HWND) -> RECT {
    let mut r: RECT = std::mem::zeroed();
    GetWindowRect(h, &mut r);
    r
}

unsafe fn move_to(h: HWND, (x, y): (i32, i32)) {
    SetWindowPos(h, std::ptr::null_mut(), x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
}

struct Counted {
    id: u64,
    ask: marks::Asked,
    found: Result<Option<text::Found>, String>,
}

/// The longest text, in characters, that is counted while the user types. Measured on
/// predator for one million characters: 6 to 13 ms for a plain text, 120 to 450 ms for a
/// regex (perf.rs search_cost). So a count takes 0.2 s, or 0.9 s for a slow regex.
fn place_limit(mode: text::SearchMode) -> usize {
    if mode == text::SearchMode::Regex { 2 << 20 } else { 16 << 20 }
}

/// Look for the matches again after a pause. A search that runs ends.
pub(super) fn search_again(dlg: HWND) {
    COUNTING.fetch_add(1, Relaxed);
    unsafe { SetTimer(dlg, PLACE_TIMER, PLACE_PAUSE_MS, None) };
}

/// The user did something in the dialog: the same, and the line shows the count.
fn count_soon(dlg: HWND) {
    let a = app();
    (a.find_asked, a.find_line_done) = (true, false);
    search_again(dlg);
}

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
        tr.find_replaced_many.replace("{n}", &n.to_string())
    }
}

/// Highlight the text of a box, so that typing replaces it. The start is in the low word
/// and the end in the high word: a plain -1 has -1 as the start, and removes the selection.
unsafe fn highlight(combo: HWND) {
    SendMessageW(combo, CB_SETEDITSEL, 0, 0xFFFF_0000u32 as isize);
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
    // The new list took the selection away. Only the box with the focus shows one.
    if GetFocus() == GetWindow(combo, GW_CHILD) {
        highlight(combo);
    }
}

/// What was selected when the user ticked "In selection" or opened the dialog. It holds
/// for one text: another change than a Replace makes another rev.
#[derive(Clone, Copy)]
pub(super) struct FindRange {
    tab: u64,
    rev: u64,
    at: (usize, usize),
}

/// The selection to search from. With everything selected the search starts at the top,
/// and with the whole range selected at its first end.
fn search_from(sel: (usize, usize), len: usize, range: Option<(usize, usize)>, down: bool) -> (usize, usize) {
    match range {
        Some((lo, hi)) if sel == (lo, hi) => if down { (lo, lo) } else { (hi, hi) },
        None if sel == (0, len) => (0, 0),
        _ => sel,
    }
}

impl App {
    // ------------------------------------------------------------ search

    pub(super) fn search_opts(&self) -> text::SearchOpts {
        text::SearchOpts {
            match_case: self.settings.match_case,
            wrap: self.settings.wrap_around || self.settings.search_direction == text::Direction::All,
            mode: self.settings.search_mode,
            dot_matches_newline: self.settings.dot_newline,
            whole_word: self.settings.whole_word,
        }
    }

    /// The range of "In selection", while it still fits the text.
    pub(super) fn kept_range(&self) -> Option<(usize, usize)> {
        let d = self.doc();
        self.find_range.filter(|r| (r.tab, r.rev) == (d.session_id, d.rev)).map(|r| r.at)
    }

    /// Keep what is selected now as the range. An empty selection is none.
    fn keep_range(&mut self) {
        let at = dialogs::edit_sel(self.pane_edit());
        let d = self.doc();
        self.find_range = (at.0 < at.1).then_some(FindRange { tab: d.session_id, rev: d.rev, at });
    }

    /// The dialog opens, or its key comes again: a new selection is a new range. The
    /// match of the last search lies in the old range, and does not make it smaller.
    fn keep_range_on_open(&mut self) {
        let (s, e) = dialogs::edit_sel(self.pane_edit());
        if self.in_selection && !self.kept_range().is_some_and(|r| r.0 <= s && e <= r.1) {
            self.keep_range();
            // Opened with nothing selected: a tick from the last time would find nothing.
            if self.find_dlg.is_null() {
                self.in_selection = self.find_range.is_some();
            }
        }
    }

    /// The part to search: None is all of the text. With "In selection" and no kept range it
    /// is the selection of now, also an empty one: never more than the user can expect. With
    /// the dialog closed nobody sees the tick, so F3 searches everywhere.
    fn search_range(&mut self) -> Option<(usize, usize)> {
        if !self.in_selection || self.find_dlg.is_null() {
            return None;
        }
        if self.kept_range().is_none() {
            self.keep_range();
        }
        Some(self.kept_range().unwrap_or_else(|| dialogs::edit_sel(self.pane_edit())))
    }

    /// Replace at..e with text, and let the range grow or shrink with it. Returns the new end.
    fn replace_in_range(&mut self, at: (usize, usize), with: &[u16]) -> usize {
        let kept = self.kept_range();
        let len = |a: &App| unsafe { GetWindowTextLengthW(a.edit()) } as usize;
        let before = len(self);
        unsafe { SendMessageW(self.edit(), EM_SETSEL, at.0, at.1 as isize) };
        self.replace_sel(&text::sanitize_for_edit(with));
        // Counted, not with.len(): the control can write a line break as CR LF.
        let after = len(self);
        let moved = |i: usize| i + after - before;
        if let Some(r) = kept {
            let d = self.doc();
            self.find_range = Some(FindRange { tab: d.session_id, rev: d.rev, at: (r.0, moved(r.1)) });
        }
        moved(at.1)
    }

    /// The way of Find next and Replace in the dialogs. F3 and Shift+F3 have their own.
    fn search_down(&self) -> bool {
        self.settings.search_direction != text::Direction::Up
    }

    /// An answer of a command: no count writes over it.
    pub(super) fn set_find_status(&mut self, msg: &str) {
        if !self.find_dlg.is_null() {
            self.find_line_done = true;
            self.set_dialog_line(msg);
        }
        self.set_message(msg);
    }

    fn set_dialog_line(&self, msg: &str) {
        dialogs::set_text(unsafe { GetDlgItem(self.find_dlg, IDC_FIND_STATUS as i32) }, msg);
    }

    /// PLACE_TIMER: give the text to a worker, which finds the matches.
    fn count_place(&mut self) {
        let dlg = self.find_dlg;
        if WORKERS.load(Relaxed) >= MOST_WORKERS {
            return search_again(dlg); // the old ones end soon
        }
        let id = COUNTING.fetch_add(1, Relaxed) + 1;
        unsafe {
            KillTimer(dlg, PLACE_TIMER);
            read_find_dialog(dlg);
        }
        // Only an action in the dialog sets the range of "In selection". After an edit the
        // user can still select another one.
        if std::mem::take(&mut self.find_asked) {
            self.search_range();
        }
        let ask = self.marks_ask();
        self.marks.asked = Some(ask);
        let edit = self.pane_edit();
        let limit = place_limit(self.settings.search_mode);
        let shown = self.preview().is_null() && self.table_view().is_null() && self.gate().is_null();
        if self.settings.search.is_empty() || !shown || unsafe { GetWindowTextLengthW(edit) } as usize > limit {
            self.set_marks(ask, Vec::new());
            if !self.find_line_done {
                self.set_dialog_line(self.find_note);
            }
            return;
        }
        let content = with_edit_text(edit, <[u16]>::to_vec);
        let (range, down) = (ask.range, self.search_down());
        let sel = search_from(dialogs::edit_sel(edit), content.len(), range, down);
        let (pat, opts) = (self.settings.search.clone(), self.search_opts());
        let dlg = dlg as usize;
        WORKERS.fetch_add(1, Relaxed);
        std::thread::spawn(move || {
            let start = std::time::Instant::now();
            // A regex can take much longer than the measured ones: then the line says nothing,
            // and the editor marks nothing.
            let found = text::find_all(&content, &pat, sel, down, opts, range, &|| COUNTING.load(Relaxed) == id && start.elapsed().as_secs() < 2);
            WORKERS.fetch_sub(1, Relaxed);
            let p = Box::into_raw(Box::new(Counted { id, ask, found }));
            unsafe {
                if PostMessageW(dlg as HWND, WM_FIND_PLACE, 0, p as isize) == 0 {
                    drop(Box::from_raw(p));
                }
            }
        });
    }

    /// WM_FIND_PLACE: the marks, "3 of 12", and what the search said.
    fn show_found(&mut self, counted: Counted) {
        if counted.id != COUNTING.load(Relaxed) || self.docs.is_empty() {
            return;
        }
        let (place, hits) = match counted.found {
            Ok(Some(f)) => (Ok(Some(f.place)), f.hits),
            Ok(None) => (Ok(None), Vec::new()),
            Err(err) => (Err(err), Vec::new()),
        };
        self.set_marks(counted.ask, hits);
        if self.find_line_done {
            return;
        }
        let line = match place {
            Ok(None) => String::new(),
            Ok(Some(text::Place { at: Some(n), count })) => crate::i18n::tr().find_place.replace("{n}", &n.to_string()).replace("{count}", &count.to_string()),
            Ok(Some(text::Place { at: None, count })) => format_match_count(count),
            Err(err) => text::regex_error(&err),
        };
        let gap = if line.is_empty() || self.find_note.is_empty() { "" } else { " \u{b7} " };
        self.set_dialog_line(&format!("{line}{gap}{}", self.find_note));
    }

    pub(super) fn record_search_history(&mut self, include_replace: bool) {
        let search = self.settings.search.clone();
        push_history(&mut self.settings.find_history, &search);
        if include_replace {
            let replace = self.settings.replace.clone();
            push_history(&mut self.settings.replace_history, &replace);
        }
        if !self.find_dlg.is_null() {
            unsafe {
                let f = GetDlgItem(self.find_dlg, IDC_FIND_TEXT as i32);
                populate_combo(f, &self.settings.find_history, &self.settings.search);
                if include_replace {
                    let r = GetDlgItem(self.find_dlg, IDC_REPLACE_TEXT as i32);
                    populate_combo(r, &self.settings.replace_history, &self.settings.replace);
                }
            }
        }
    }

    /// "Cannot find": no box to close when a line can say it.
    fn not_found(&mut self) {
        let tr = crate::i18n::tr();
        let msg = tr.find_cannot_find.replace("{text}", &self.settings.search);
        if !self.find_dlg.is_null() {
            self.set_find_status(&msg);
            unsafe {
                // F3 in the editor leaves the focus there.
                if GetActiveWindow() == self.find_dlg {
                    let combo = GetDlgItem(self.find_dlg, IDC_FIND_TEXT as i32);
                    SetFocus(combo);
                    highlight(combo);
                }
            }
        } else if self.settings.status_bar {
            self.set_message(&msg);
            if !crate::settings::is_test_mode() {
                unsafe { MessageBeep(MB_ICONWARNING) };
            }
        } else {
            dialogs::message_box(self.hwnd, APP_NAME, &msg, &[(tr.dlg_ok, IDOK)]);
        }
    }

    /// F3 / Shift+F3 / Find Next button.
    pub(super) fn find_next(&mut self, down: bool) -> bool {
        if self.settings.search.is_empty() {
            self.open_find(false);
            return false;
        }
        self.record_search_history(false);
        let content = get_edit_text(self.edit());
        let range = self.search_range();
        let sel = search_from(self.sel(), content.len(), range, down);
        let opts = self.search_opts();
        match text::find_with_mode(&content, &self.settings.search, sel, down, opts, range) {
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
                self.set_message(msg);
                if !self.find_dlg.is_null() {
                    self.find_note = msg;
                    count_soon(self.find_dlg);
                    // Posted: a second pane gets its selection only after this.
                    unsafe { PostMessageW(self.find_dlg, WM_FIND_CLEAR, 0, 0) };
                }
                // Without the focus the editor has no caret, and nothing tells that it moved.
                self.update_status();
                true
            }
            Ok(None) => {
                self.not_found();
                false
            }
            Err(err) => {
                let msg = text::regex_error(&err);
                self.set_find_status(&msg);
                false
            }
        }
    }

    /// The selection of the editor on the screen, with some room around it, and the height
    /// of its first line. Only the part that the editor shows.
    fn match_on_screen(&mut self, edit: HWND) -> Option<(RECT, i32)> {
        let (s, e) = dialogs::edit_sel(edit);
        let font = self.syntax_font(edit);
        let room = self.s(8);
        unsafe {
            let at = |i: usize| {
                let r = SendMessageW(edit, EM_POSFROMCHAR, i, 0) as i32;
                (r != -1).then_some(((r & 0xFFFF) as i16 as i32, (r >> 16) as i16 as i32))
            };
            let dc = GetDC(edit);
            let old = SelectObject(dc, font);
            let mut tm: TEXTMETRICW = std::mem::zeroed();
            GetTextMetricsW(dc, &mut tm);
            SelectObject(dc, old);
            ReleaseDC(edit, dc);
            let mut view: RECT = std::mem::zeroed();
            SendMessageW(edit, EM_GETRECT, 0, &mut view as *mut RECT as isize);
            let (x, y) = at(s)?;
            // The end of the text has no place: a wide letter behind the last one.
            let (right, last) = at(e).or_else(|| at(e.max(1) - 1).map(|p| (p.0 + 2 * tm.tmAveCharWidth, p.1)))?;
            // Right-to-left text ends at the left of its start.
            let (left, right) = if last == y { (x.min(right), x.max(right)) } else { (view.left, view.right) };
            let mut r = RECT {
                left: left.max(view.left) - room,
                top: y.max(view.top) - room,
                right: right.min(view.right) + room,
                bottom: (last + tm.tmHeight).min(view.bottom) + room,
            };
            MapWindowPoints(edit, std::ptr::null_mut(), (&mut r as *mut RECT).cast(), 2);
            Some((r, tm.tmHeight + 2 * room))
        }
    }

    /// WM_FIND_CLEAR: the dialog never covers the match that it found.
    fn clear_the_match(&mut self) {
        let edit = self.pane_edit();
        let Some((hit, line)) = self.match_on_screen(edit) else { return };
        unsafe {
            let dlg = window_rect(self.find_dlg);
            let work = work_area(dlg);
            // Of a match that leaves no free place, the first line.
            let first = RECT { bottom: hit.top + line, ..hit };
            if let Some(at) = clear_of(dlg, hit, work).or_else(|| clear_of(dlg, first, work)) {
                move_to(self.find_dlg, at);
            }
        }
    }

    pub(super) fn count_matches(&mut self) -> Option<usize> {
        if self.settings.search.is_empty() {
            return None;
        }
        self.record_search_history(false);
        let content = get_edit_text(self.edit());
        let range = self.search_range();
        let opts = self.search_opts();
        match text::count_matches(&content, &self.settings.search, opts, range) {
            Ok(n) => {
                let msg = format_match_count(n);
                self.set_find_status(&msg);
                Some(n)
            }
            Err(err) => {
                let msg = text::regex_error(&err);
                self.set_find_status(&msg);
                None
            }
        }
    }

    pub(super) fn replace_one(&mut self) {
        self.record_search_history(true);
        let (s, e) = self.sel();
        let content = get_edit_text(self.edit());
        let (opts, down) = (self.search_opts(), self.search_down());
        let outside = self.search_range().is_some_and(|r| s < r.0 || r.1 < e);
        match text::replace_selection_with_mode(&content, (s, e), &self.settings.search, &self.settings.replace, opts) {
            Ok(Some(with)) if !outside => {
                self.replace_in_range((s, e), &with);
                if !down {
                    // The way up starts before the new text, or it finds a match in it.
                    unsafe { SendMessageW(self.edit(), EM_SETSEL, s, s as isize) };
                }
                self.find_next(down);
            }
            Ok(_) => {
                self.find_next(down);
            }
            Err(err) => {
                let msg = text::regex_error(&err);
                self.set_find_status(&msg);
            }
        }
    }

    pub(super) fn replace_all(&mut self) {
        self.record_search_history(true);
        let content = get_edit_text(self.edit());
        let range = self.search_range();
        let opts = self.search_opts();
        let (out, n) = match text::replace_all_with_mode(&content, &self.settings.search, &self.settings.replace, opts, range) {
            Ok(res) => res,
            Err(err) => {
                let msg = text::regex_error(&err);
                self.set_find_status(&msg);
                return;
            }
        };
        if n == 0 {
            self.not_found();
            return;
        }
        let e = self.edit();
        unsafe {
            SendMessageW(e, WM_SETREDRAW, 0, 0);
            let end = self.replace_in_range(range.unwrap_or((0, content.len())), &out);
            let (s, end) = range.map_or((0, 0), |r| (r.0, end));
            SendMessageW(e, EM_SETSEL, s, end as isize);
            SendMessageW(e, EM_SCROLLCARET, 0, 0);
            SendMessageW(e, WM_SETREDRAW, 1, 0);
            InvalidateRect(e, std::ptr::null(), 1);
        }
        self.update_status();
        let msg = format_replaced_count(n);
        self.set_find_status(&msg);
    }

    /// Ctrl+F or Ctrl+H in the editor, or the menu.
    pub(super) fn open_find(&mut self, replace: bool) {
        unsafe {
            if !self.find_dlg.is_null() {
                read_find_dialog(self.find_dlg); // what the user typed there stays
            }
            // Seed with a short single-line selection, like Notepad.
            let (s, e) = self.sel();
            if e > s && e - s < 128 {
                let content = get_edit_text(self.edit());
                let picked = &content[s.min(content.len())..e.min(content.len())];
                if !picked.contains(&10) && !picked.contains(&13) {
                    self.settings.search = String::from_utf16_lossy(picked);
                }
            }
            self.keep_range_on_open();
            self.show_find(replace);
        }
    }

    /// Show the dialog with the text and the choices of the settings.
    fn show_find(&mut self, replace: bool) {
        unsafe {
            let mut at = self.find_pos;
            if !self.find_dlg.is_null() {
                if self.find_is_replace == replace {
                    self.find_note = ""; // it belongs to the search before
                    count_soon(self.find_dlg);
                    let edit = GetDlgItem(self.find_dlg, IDC_FIND_TEXT as i32);
                    dialogs::set_text(edit, &self.settings.search);
                    SetFocus(edit);
                    highlight(edit);
                    return;
                }
                // The other dialog opens where this one is.
                let r = window_rect(self.find_dlg);
                at = at.or(Some((r.left, r.top)));
                self.marks.keep = true;
                DestroyWindow(self.find_dlg);
                self.marks.keep = false;
            }
            self.find_is_replace = replace;
            let tpl = find_template(replace).build();
            self.find_dlg = CreateDialogIndirectParamW(dialogs::hinstance(), tpl.as_ptr().cast(), self.hwnd, Some(find_proc), 0);
            let r = window_rect(self.find_dlg);
            let (x, y) = at.unwrap_or((r.left, r.top));
            let r = RECT { left: x, top: y, right: x + r.right - r.left, bottom: y + r.bottom - r.top };
            move_to(self.find_dlg, on_screen(r, work_area(r)));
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
    // The English layout is the smallest one. Each column grows with its texts.
    let r = dialogs::Ruler::new();
    let label = 54.max(r.text(tr.find_what)).max(if replace { r.text(tr.replace_with) } else { 0 });
    let wide_combo = 62 + (label - 54);
    let left = [tr.find_match_case, tr.find_whole_word, tr.find_wrap_around, tr.find_in_selection].into_iter().map(|t| r.check(t, 100)).max().unwrap_or(100);
    let col2 = 6 + left + 6;
    let (all, up, down) = (r.check(tr.find_all, 30), r.check(tr.find_up, 30), r.check(tr.find_down, 30));
    let normal = r.check(tr.find_mode_normal, 66);
    let extended = r.check(tr.find_mode_extended, 142);
    let regex = r.check(tr.find_mode_regex, 110);
    let dot = r.check(tr.find_dot_newline, 98);
    let row2 = col2 + (all + 2 + up + 2 + down).max(r.text(tr.find_direction));
    // The right edge of everything left of the buttons.
    let edge = 216.max(wide_combo + 152).max(row2).max(6 + normal + 2 + extended).max(6 + regex + 2 + dot);
    let mut captions = vec![(tr.find_next_btn, IDOK as u16), (tr.find_count_btn, IDC_COUNT), (tr.dlg_cancel, IDCANCEL as u16)];
    if replace {
        captions.splice(1..1, [(tr.find_replace_btn, IDC_REPLACE_ONE), (tr.find_replace_all_btn, IDC_REPLACE_ALL)]);
    }
    let button = captions.iter().map(|(text, _)| r.button(text, 66)).max().unwrap_or(66);
    let (width, height) = (edge + 6 + button + 6, if replace { 157 } else { 139 });

    let mut t = Template::new(if replace { tr.replace_title } else { tr.find_title }, 0, width, height);
    t.label(tr.find_what, 6, 9, label, 9);
    t.item(COMBOBOX, "", IDC_FIND_TEXT, combo_style, wide_combo, 7, edge - 2 - wide_combo, 90);
    if replace {
        t.label(tr.replace_with, 6, 27, label, 9);
        t.item(COMBOBOX, "", IDC_REPLACE_TEXT, combo_style, wide_combo, 25, edge - 2 - wide_combo, 90);
    }
    let top = if replace { 46 } else { 28 };
    t.check(tr.find_match_case, IDC_MATCH_CASE, false, true, 6, top, left);
    t.check(tr.find_whole_word, IDC_WHOLE_WORD, false, true, 6, top + 13, left);
    t.check(tr.find_wrap_around, IDC_WRAP_AROUND, false, true, 6, top + 26, left);
    t.check(tr.find_in_selection, IDC_IN_SELECTION, false, true, 6, top + 39, left);

    t.label(tr.find_direction, col2, top, r.text(tr.find_direction), 9);
    t.check(tr.find_all, IDC_ALL, true, true, col2, top + 13, all);
    t.check(tr.find_up, IDC_UP, true, false, col2 + all + 2, top + 13, up);
    t.check(tr.find_down, IDC_DOWN, true, false, col2 + all + 2 + up + 2, top + 13, down);
    let y = top + 55;
    t.label(tr.find_search_mode, 6, y, 100.max(r.text(tr.find_search_mode)), 9);
    t.check(tr.find_mode_normal, IDC_MODE_NORMAL, true, true, 6, y + 12, normal);
    t.check(tr.find_mode_extended, IDC_MODE_EXTENDED, true, false, 6 + normal + 2, y + 12, extended);
    t.check(tr.find_mode_regex, IDC_MODE_REGEX, true, false, 6, y + 26, regex);
    t.check(tr.find_dot_newline, IDC_DOT_NEWLINE, false, true, 6 + regex + 2, y + 26, dot);

    for (i, (text, id)) in captions.into_iter().enumerate() {
        t.button_sized(text, id, i == 0, edge + 6, 6 + i as i16 * 18, button);
    }
    // The line shows the text of the user: a "&" stays, and a long text ends with "...".
    t.item(STATIC, "", IDC_FIND_STATUS, SS_NOPREFIX | SS_ENDELLIPSIS, 6, height - 15, width - 12, 10);
    t
}

unsafe fn read_find_dialog(dlg: HWND) {
    let a = app();
    let checked = |id: u16| IsDlgButtonChecked(dlg, id as i32) == BST_CHECKED;
    a.settings.search = dialogs::get_text(GetDlgItem(dlg, IDC_FIND_TEXT as i32));
    let rep = GetDlgItem(dlg, IDC_REPLACE_TEXT as i32);
    if !rep.is_null() {
        a.settings.replace = dialogs::get_text(rep);
    }
    a.settings.search_direction = read_direction(dlg);
    a.settings.match_case = checked(IDC_MATCH_CASE);
    a.settings.whole_word = checked(IDC_WHOLE_WORD);
    if a.settings.search_direction != text::Direction::All {
        a.settings.wrap_around = checked(IDC_WRAP_AROUND);
    }
    a.in_selection = checked(IDC_IN_SELECTION);
    a.settings.dot_newline = checked(IDC_DOT_NEWLINE);
    a.settings.search_mode = if checked(IDC_MODE_EXTENDED) {
        text::SearchMode::Extended
    } else if checked(IDC_MODE_REGEX) {
        text::SearchMode::Regex
    } else {
        text::SearchMode::Normal
    };
}

unsafe fn read_direction(dlg: HWND) -> text::Direction {
    let checked = |id: u16| IsDlgButtonChecked(dlg, id as i32) == BST_CHECKED;
    if checked(IDC_UP) {
        text::Direction::Up
    } else if checked(IDC_DOWN) {
        text::Direction::Down
    } else {
        text::Direction::All
    }
}

unsafe fn enable_check(dlg: HWND, id: u16, on: bool) {
    // The label stays enabled: Windows draws the text of a disabled label with
    // a white edge, which breaks the letters in dark mode. find_proc grays it.
    EnableWindow(GetDlgItem(dlg, id as i32), on as i32);
    InvalidateRect(GetDlgItem(dlg, (id + LABEL_OFFSET) as i32), std::ptr::null(), 1);
}

unsafe fn update_dot_newline_enabled(dlg: HWND) {
    enable_check(dlg, IDC_DOT_NEWLINE, IsDlgButtonChecked(dlg, IDC_MODE_REGEX as i32) == BST_CHECKED);
}

/// All always wraps, so the box is ticked and gray there. Up and Down show the saved choice.
unsafe fn update_wrap_around(dlg: HWND) {
    let all = read_direction(dlg) == text::Direction::All;
    CheckDlgButton(dlg, IDC_WRAP_AROUND as i32, if all || app().settings.wrap_around { BST_CHECKED } else { BST_UNCHECKED });
    enable_check(dlg, IDC_WRAP_AROUND, !all);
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

/// A key for Find or Replace that the dialog manager does not know. The message loop asks
/// before it. True: the key is done.
pub unsafe fn find_key(dlg: HWND, msg: &MSG) -> bool {
    if msg.message != WM_KEYDOWN {
        return false;
    }
    let down = |vk: u16| GetKeyState(vk as i32) < 0;
    let combo = GetDlgItem(dlg, IDC_FIND_TEXT as i32);
    let vk = msg.wParam as u16;
    if vk == VK_F3 && !down(VK_CONTROL) {
        read_find_dialog(dlg);
        let a = app();
        if a.settings.search.is_empty() {
            SetFocus(combo);
        } else {
            SendMessageW(a.hwnd, WM_COMMAND, if down(VK_SHIFT) { IDM_FIND_PREV } else { IDM_FIND_NEXT } as usize, 0);
        }
        return true;
    }
    // The text of the box goes along, not the selection of the editor: that is often the
    // match of an older search.
    if (vk == b'F' as u16 || vk == b'H' as u16) && down(VK_CONTROL) && !down(VK_SHIFT) && !down(VK_MENU) {
        read_find_dialog(dlg);
        app().show_find(vk == b'H' as u16);
        return true;
    }
    // With its list open, the box itself takes the Enter key.
    if vk == VK_RETURN && down(VK_SHIFT) && !down(VK_CONTROL) && IsChild(combo, msg.hwnd) != 0 && SendMessageW(combo, CB_GETDROPPEDSTATE, 0, 0) == 0 {
        if GetWindowTextLengthW(combo) > 0 {
            SendMessageW(dlg, WM_COMMAND, IDC_FIND_OTHER_WAY as usize, 0);
        }
        return true;
    }
    false
}

pub(super) unsafe extern "system" fn find_proc(dlg: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> isize {
    let _ = (BUTTON, EDIT);
    match msg {
        WM_INITDIALOG => {
            let a = app();
            let s = &a.settings;
            let find_ctrl = GetDlgItem(dlg, IDC_FIND_TEXT as i32);
            populate_combo(find_ctrl, &s.find_history, &s.search);
            let rep = GetDlgItem(dlg, IDC_REPLACE_TEXT as i32);
            if !rep.is_null() {
                populate_combo(rep, &s.replace_history, &s.replace);
            }
            CheckRadioButton(dlg, IDC_ALL as i32, IDC_DOWN as i32, IDC_ALL as i32 + s.search_direction as i32);
            CheckDlgButton(dlg, IDC_MATCH_CASE as i32, if s.match_case { BST_CHECKED } else { BST_UNCHECKED });
            CheckDlgButton(dlg, IDC_WHOLE_WORD as i32, if s.whole_word { BST_CHECKED } else { BST_UNCHECKED });
            update_wrap_around(dlg);
            CheckDlgButton(dlg, IDC_IN_SELECTION as i32, if a.in_selection { BST_CHECKED } else { BST_UNCHECKED });
            CheckDlgButton(dlg, IDC_DOT_NEWLINE as i32, if a.settings.dot_newline { BST_CHECKED } else { BST_UNCHECKED });
            let mode_id = match a.settings.search_mode {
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
            highlight(find_ctrl);
            0 // focus set by hand
        }
        WM_COMMAND => {
            let id = (wparam & 0xFFFF) as u16;
            let code = (wparam >> 16) as u32;
            if dialogs::forward_label_click(dlg, id, code) {
                return 1;
            }
            let searches = id == IDOK as u16 || id == IDC_REPLACE_ONE || id == IDC_REPLACE_ALL || id == IDC_COUNT || id == IDC_FIND_OTHER_WAY;
            if searches && !app().preview().is_null() {
                return 1;
            }
            let options = [IDC_MATCH_CASE, IDC_WHOLE_WORD, IDC_WRAP_AROUND, IDC_IN_SELECTION, IDC_ALL, IDC_UP, IDC_DOWN, IDC_MODE_NORMAL, IDC_MODE_EXTENDED, IDC_MODE_REGEX, IDC_DOT_NEWLINE];
            if id == IDC_FIND_TEXT && matches!(code, CBN_EDITCHANGE | CBN_SELCHANGE) || code == BN_CLICKED && options.contains(&id) {
                app().find_note = "";
                count_soon(dlg);
            }
            match id {
                IDC_FIND_TEXT if code == CBN_EDITCHANGE => enable_find_buttons(dlg),
                IDC_FIND_TEXT if code == CBN_SELCHANGE => {
                    let combo = GetDlgItem(dlg, IDC_FIND_TEXT as i32);
                    let idx = SendMessageW(combo, CB_GETCURSEL, 0, 0);
                    let has = idx >= 0 && SendMessageW(combo, CB_GETLBTEXTLEN, idx as usize, 0) > 0;
                    enable_find_buttons_with(dlg, has);
                }
                IDC_IN_SELECTION => {
                    let a = app();
                    a.in_selection = IsDlgButtonChecked(dlg, IDC_IN_SELECTION as i32) == BST_CHECKED;
                    a.keep_range();
                }
                IDC_ALL | IDC_UP | IDC_DOWN => update_wrap_around(dlg),
                // Kept at the click: All ticks the box itself, and that is not the user's choice.
                IDC_WRAP_AROUND => app().settings.wrap_around = IsDlgButtonChecked(dlg, IDC_WRAP_AROUND as i32) == BST_CHECKED,
                IDC_MODE_NORMAL | IDC_MODE_EXTENDED | IDC_MODE_REGEX => {
                    update_dot_newline_enabled(dlg);
                }
                IDC_COUNT => {
                    read_find_dialog(dlg);
                    let a = app();
                    a.on_pane(a.pane_edit(), |a| a.count_matches());
                }
                x if x == IDOK as u16 || x == IDC_FIND_OTHER_WAY => {
                    read_find_dialog(dlg);
                    let a = app();
                    let down = a.search_down() == (id == IDOK as u16);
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
        // The text or the caret can be another one since the dialog had the focus.
        WM_ACTIVATE => {
            if wparam & 0xFFFF != 0 {
                app().find_note = "";
                count_soon(dlg);
            }
            0
        }
        WM_TIMER if wparam == PLACE_TIMER => {
            app().count_place();
            1
        }
        WM_FIND_CLEAR => {
            app().clear_the_match();
            1
        }
        // The end of a drag by the user, not of a move by the app.
        WM_EXITSIZEMOVE => {
            let r = window_rect(dlg);
            app().find_pos = Some((r.left, r.top));
            1
        }
        WM_FIND_PLACE => {
            app().show_found(*Box::from_raw(lparam as *mut Counted));
            1
        }
        WM_CLOSE => {
            read_find_dialog(dlg);
            DestroyWindow(dlg);
            1
        }
        WM_DESTROY => {
            COUNTING.fetch_add(1, Relaxed);
            KillTimer(dlg, PLACE_TIMER);
            app().find_note = "";
            app().find_dlg = std::ptr::null_mut();
            app().drop_marks();
            0
        }
        WM_CTLCOLORSTATIC
            if [IDC_DOT_NEWLINE, IDC_WRAP_AROUND].iter().any(|&id| {
                GetDlgCtrlID(lparam as HWND) == (id + LABEL_OFFSET) as i32 && IsWindowEnabled(GetDlgItem(dlg, id as i32)) == 0
            }) =>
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

#[cfg(test)]
mod tests {
    use super::{clear_of, on_screen, RECT};

    /// Judge: the rule itself, on many places of the dialog, the match and the screen.
    #[test]
    fn the_dialog_leaves_the_match_free_and_stays_on_the_screen() {
        let mut x = 0x2545_F491_4F6C_DD1Du64;
        let mut n = |lo: i32, hi: i32| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            lo + (x % (hi - lo) as u64) as i32
        };
        let rect = |x: i32, y: i32, w: i32, h: i32| RECT { left: x, top: y, right: x + w, bottom: y + h };
        let apart = |a: RECT, b: RECT| a.left >= b.right || b.left >= a.right || a.top >= b.bottom || b.top >= a.bottom;
        let inside = |a: RECT, b: RECT| a.left >= b.left && a.top >= b.top && a.right <= b.right && a.bottom <= b.bottom;
        for _ in 0..20_000 {
            let work = rect(n(-1920, 1), n(-100, 100), 1280, 700);
            let (w, h) = (n(200, 500), n(150, 300));
            let dlg = rect(n(-3000, 3000), n(-3000, 3000), w, h);
            let (left, top) = on_screen(dlg, work);
            let shown = rect(left, top, w, h);
            assert!(inside(shown, work));
            assert!(!inside(dlg, work) || (left, top) == (dlg.left, dlg.top), "it moved with no need");
            // A line of text always leaves room above or below.
            let hit = rect(work.left + n(0, 1000), work.top + n(0, 660), n(10, 2000), n(15, 40));
            match clear_of(shown, hit, work) {
                None => assert!(apart(shown, hit)),
                Some((x, y)) => {
                    assert!(!apart(shown, hit), "it moved with no need");
                    assert!(inside(rect(x, y, w, h), work) && apart(rect(x, y, w, h), hit), "{x} {y}");
                }
            }
        }
    }

    #[test]
    fn no_text_of_find_or_replace_is_cut_in_any_language() {
        crate::i18n::in_each_language(|lang| {
            for replace in [false, true] {
                crate::dialogs::assert_layout_fits(&super::find_template(replace), "", &format!("{lang:?} replace {replace}"));
            }
        });
    }
}