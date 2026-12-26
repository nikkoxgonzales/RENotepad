//! View › Auto-complete in the editor: asks `crate::ngram` (plain text, Markdown, Org)
//! or `crate::complete` (code, settings and data files) for the rest of the word after a
//! typed letter, draws it in gray after the caret, and types it on Tab. The gray text
//! is only painted: it is never in the text. The words of the open tabs are read on a
//! worker thread and live in memory only.

use super::*;
use crate::complete::{self, Index, Kept, Lang};
use crate::ngram::{self, Answer};

/// Reads the words of the open tabs a moment after the text changed.
pub(super) const HINT_TIMER: usize = 14;
/// Asks again when the engine was busy at the key press.
pub(super) const HINT_RETRY_TIMER: usize = 15;
/// A worker read the words of one tab: LPARAM = Box<Read>.
pub(super) const WM_WORDS_READ: u32 = WM_APP + 75;
/// UI-test hook (tests/ui/autocomplete.ps1). wparam 0: a global atom with the gray
/// text on screen, or 0 when none shows (the caller deletes the atom). 1: the bytes
/// that the kept words take. 2: 1 when the words of all tabs are read.
pub(super) const WM_HINT_TEST: u32 = WM_APP + 76;

/// The wait before the first read of a tab, and between two reads while typing.
const FIRST_READ_MS: u32 = 30;
const NEXT_READ_MS: u32 = 800;
const RETRY_MS: u32 = 10;
/// These take the place of the space after a word that Tab typed (OMP's
/// SPACE_ABSORBERS). 13: Enter.
const SPACE_ABSORBERS: &str = "-.,;:!?)]}\r";

/// The gray text on screen.
struct Hint {
    edit: HWND,
    /// The caret and the text length that it belongs to.
    at: usize,
    len: usize,
    rest: String,
    /// From `ngram`: Tab types a space after it, and Right takes it too.
    prose: bool,
    /// Where it was drawn last.
    rect: RECT,
}

/// The words of one tab as a worker read them.
pub(super) struct Read {
    tab: u64,
    rev: u64,
    index: Index,
}

/// Out of App, as NAV: editor messages that a method sends while it holds
/// `&mut self` also read and change it.
struct State {
    hint: Option<Hint>,
    /// Esc hid the hint of the word that starts here, in this editor.
    muted: Option<(HWND, usize)>,
    /// Editor, caret and text length of a question that the engine was too busy for.
    waiting: Option<(HWND, usize, usize)>,
    /// The same, right after the space that Tab typed.
    space: Option<(HWND, usize, usize)>,
    /// The word that starts here already had a wrong hint.
    wrong: Option<(HWND, usize)>,
    /// The words of the tabs, the tab typed in last first.
    read: Vec<Read>,
    reading: bool,
    timer: bool,
}

thread_local! {
    static STATE: std::cell::RefCell<State> = const { std::cell::RefCell::new(State { hint: None, muted: None, waiting: None, space: None, wrong: None, read: Vec::new(), reading: false, timer: false }) };
}

fn state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

/// The gray text of editor `e` still belongs to its caret and text.
fn holds(h: &Hint, e: HWND) -> bool {
    h.edit == e && dialogs::edit_sel(e) == (h.at, h.at) && unsafe { GetWindowTextLengthW(e) }.max(0) as usize == h.len
}

pub(super) fn shown(e: HWND) -> bool {
    let h = state(|s| s.hint.take_if(|h| h.edit == e));
    let Some(h) = h else { return false };
    let ok = holds(&h, e);
    state(|s| s.hint = Some(h));
    ok
}

/// Take the gray text of editor `e` off the screen.
pub(super) fn hide(e: HWND) {
    if let Some(h) = state(|s| s.hint.take_if(|h| h.edit == e)) {
        if h.rect.right > h.rect.left {
            unsafe { InvalidateRect(e, &h.rect, 0) };
        }
    }
}

/// Before editor `e` handles a message: one that moves the view, the caret or the
/// focus hides the gray text first.
pub(super) fn before(e: HWND, msg: u32, wparam: WPARAM) {
    const WM_MOUSEHWHEEL_: u32 = 0x020E;
    let moves = match msg {
        WM_KILLFOCUS | WM_SIZE | WM_SHOWWINDOW | WM_VSCROLL | WM_HSCROLL | WM_MOUSEWHEEL | WM_MOUSEHWHEEL_ | EM_LINESCROLL | EM_SCROLL | EM_SETZOOM | WM_SETFONT | EM_SETREADONLY | WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_CONTEXTMENU | WM_PASTE | WM_IME_STARTCOMPOSITION_ => true,
        // Page Up to Down, and Delete: also when the caret stays where it is.
        WM_KEYDOWN => ((0x21..=0x28).contains(&wparam) && !takes_right(e, wparam)) || wparam == VK_DELETE as usize,
        _ => false,
    };
    if moves {
        state(|s| s.waiting = None);
    }
    if moves && state(|s| s.hint.as_ref().is_some_and(|h| h.edit == e)) {
        hide(e);
        // Off the screen before the control moves its pixels.
        unsafe { UpdateWindow(e) };
    }
}

/// The key `vk` is a plain Right that takes the gray text of editor `e`.
pub(super) fn takes_right(e: HWND, vk: WPARAM) -> bool {
    let up = |k: u16| unsafe { GetKeyState(k as i32) } >= 0;
    vk == VK_RIGHT as usize && up(VK_SHIFT) && up(VK_CONTROL) && up(VK_MENU) && state(|s| s.hint.as_ref().is_some_and(|h| h.edit == e && h.prose))
}

/// After editor `e` handled a message that can change the text or the caret.
pub(super) fn after(e: HWND) {
    if state(|s| s.hint.as_ref().is_some_and(|h| h.edit == e)) && !shown(e) {
        hide(e);
    }
}

/// How much of a line is read for a hint, in UTF-16 units.
const LINE: usize = 400;

/// Only spaces follow `at` on its line.
fn line_ends(t: &[u16], at: usize) -> bool {
    t[at..].iter().find(|&&c| c != 32 && c != 9).is_none_or(|&c| c == 13 || c == 10)
}

impl App {
    /// The tab's words can be offered, and it can show a hint: a text to edit.
    fn hint_lang(&self, d: &Doc) -> Lang {
        let text = matches!(d.kind, DocKind::Text | DocKind::Markdown) && !d.large_mode && !d.image_hex_readonly && !d.binary_readonly && d.gate.is_null() && d.image_view.is_null() && d.table_view.is_null() && d.pdf_view.is_null();
        if text { complete::lang(d.path.as_deref()) } else { Lang::Secret }
    }

    /// The letter `ch` was typed in `e`: the tab's editor or the second pane of the
    /// same tab. Show, keep or drop the gray text.
    pub(super) fn hint_typed(&mut self, e: HWND, ch: u16) {
        if !self.settings.auto_complete || !self.layers() || SUPPRESS.with(|f| f.get()) || self.docs.is_empty() || (e != self.edit() && e != self.split_clone_edit) {
            return;
        }
        let old = state(|s| s.hint.take());
        if self.view_only() || !self.typing_mode() || self.composing == e {
            return;
        }
        let lang = self.hint_lang(self.doc());
        if lang == Lang::Secret {
            return;
        }
        self.hint_read_soon();
        let prose = lang == Lang::Prose;
        let (at, end) = dialogs::edit_sel(e);
        let len = unsafe { GetWindowTextLengthW(e) }.max(0) as usize;
        let Some(c) = char::from_u32(ch as u32).filter(|&c| at == end && (c.is_alphabetic() || prose && "'’".contains(c))) else { return };
        let kept = old.filter(|h| h.edit == e && h.at + 1 == at && h.len + 1 == len);
        let had = kept.is_some();
        // While the user types the word that shows, nothing is asked: it stays.
        let rest = match complete::next_after(kept.map(|h| h.rest), c, if prose { 1 } else { complete::MIN_REST }) {
            Kept::Same(rest) => Some(rest),
            _ if prose => return self.hint_ask_prose(e, at, len),
            Kept::Gone => None,
            Kept::Ask => self.hint_ask(e, at, &lang, had),
        };
        if let Some(rest) = rest {
            self.hint_show(e, at, len, rest, prose);
        }
    }

    /// Put the gray text `rest` on the screen, when it fits.
    fn hint_show(&mut self, e: HWND, at: usize, len: usize, rest: String, prose: bool) {
        let Some(rect) = self.hint_rect(e, at, &rest) else { return };
        state(|s| s.hint = Some(Hint { edit: e, at, len, rest, prose, rect }));
        // The control drew the letter itself: only the gray text is missing, and a
        // WM_PAINT would draw the whole view again. In `quiet` a paint follows.
        if QUIET.with(|q| q.get()) == 0 {
            unsafe {
                HideCaret(e);
                let dc = GetDC(e);
                self.paint_hint(e, dc);
                ReleaseDC(e, dc);
                ShowCaret(e);
            }
        }
    }

    /// Ask for the word before `at` in a plain text, Markdown or Org tab, and show it.
    /// A key press never waits: a timer asks again when the engine is busy.
    fn hint_ask_prose(&mut self, e: HWND, at: usize, len: usize) {
        let query = with_edit_text(e, |t| {
            let at = at.min(t.len());
            let line = &t[at.saturating_sub(LINE)..at];
            let line = &line[line.iter().rposition(|&c| c == 13 || c == 10).map_or(0, |i| i + 1)..];
            (line_ends(t, at) && !crate::arrows::has_rtl(line)).then(|| ngram::query(t, at)).flatten()
        });
        let start = query.as_ref().map(|(_, word)| (e, at - word.encode_utf16().count()));
        let muted = state(|s| {
            s.waiting = None;
            // Esc hid the hints of one word only: not of a word that starts here again.
            s.muted = s.muted.filter(|_| s.muted == start && query.as_ref().is_some_and(|(_, word)| word.chars().count() > 1));
            s.muted.is_some()
        });
        let Some((before, word)) = query.filter(|_| !muted) else { return };
        match ngram::ask(self.doc().session_id as u32, &before, &word) {
            Answer::Rest(rest) => self.hint_show(e, at, len, rest, true),
            Answer::Nothing => {}
            Answer::Busy => {
                state(|s| s.waiting = Some((e, at, len)));
                unsafe { SetTimer(self.hwnd, HINT_RETRY_TIMER, RETRY_MS, None) };
            }
        }
    }

    /// HINT_RETRY_TIMER: ask again, when the caret is still where the letter was typed.
    pub(super) fn hint_retry(&mut self) {
        unsafe { KillTimer(self.hwnd, HINT_RETRY_TIMER) };
        let Some((e, at, len)) = state(|s| s.waiting.take()) else { return };
        let here = !self.docs.is_empty() && (e == self.edit() || e == self.split_clone_edit);
        if here && self.settings.auto_complete && self.layers() && self.typing_mode() && !self.view_only() && self.composing != e && dialogs::edit_sel(e) == (at, at) && unsafe { GetWindowTextLengthW(e) }.max(0) as usize == len && self.hint_lang(self.doc()) == Lang::Prose {
            self.hint_ask_prose(e, at, len);
        }
    }

    /// The rest of the word before `at` in a code, settings or data file, from the words
    /// read so far.
    fn hint_ask(&self, e: HWND, at: usize, lang: &Lang, had: bool) -> Option<String> {
        let line = with_edit_text(e, |t| {
            let at = at.min(t.len());
            let near = &t[at.saturating_sub(LINE)..at];
            let from = near.iter().rposition(|&c| c == 13 || c == 10).map_or(0, |i| i + 1);
            (line_ends(t, at) && !crate::arrows::has_rtl(&near[from..])).then(|| String::from_utf16_lossy(&near[from..]))
        })?;
        // The first letters of a word: what a word at this place had is over.
        let Some(t) = complete::typed(&line) else {
            state(|s| (s.muted, s.wrong) = (None, None));
            return None;
        };
        let start = Some((e, at - t.word.encode_utf16().count()));
        state(|s| {
            if had {
                s.wrong = start;
            }
            if s.muted == start {
                return None;
            }
            let own = self.doc().session_id;
            let tabs: Vec<(&Index, bool)> = s.read.iter().filter(|r| r.tab == own).map(|r| (&r.index, true))
                .chain(s.read.iter().filter(|r| r.tab != own && self.docs.iter().any(|d| d.session_id == r.tab && self.hint_lang(d) == *lang)).map(|r| (&r.index, false)))
                .collect();
            complete::suggest(&t, &tabs, at, s.wrong == start)
        })
    }

    /// Where the gray text goes, in client coordinates. None: it does not fit
    /// before the right edge.
    fn hint_rect(&mut self, e: HWND, at: usize, rest: &str) -> Option<RECT> {
        let font = self.syntax_font(e);
        let last = with_edit_text(e, |t| at.checked_sub(1).and_then(|i| t.get(i)).copied())?;
        let rest: Vec<u16> = rest.encode_utf16().collect();
        unsafe {
            // The end of the text has no position: from the letter before the caret.
            let r = SendMessageW(e, EM_POSFROMCHAR, at - 1, 0);
            if r as i32 == -1 {
                return None;
            }
            let (x, y) = ((r & 0xFFFF) as u16 as i16 as i32, ((r >> 16) & 0xFFFF) as u16 as i16 as i32);
            let mut view: RECT = std::mem::zeroed();
            SendMessageW(e, EM_GETRECT, 0, &mut view as *mut RECT as isize);
            let dc = GetDC(e);
            let old = SelectObject(dc, font);
            let mut tm: TEXTMETRICW = std::mem::zeroed();
            GetTextMetricsW(dc, &mut tm);
            let (mut a, mut b) = (SIZE::default(), SIZE::default());
            GetTextExtentPoint32W(dc, &last, 1, &mut a);
            GetTextExtentPoint32W(dc, rest.as_ptr(), rest.len() as i32, &mut b);
            SelectObject(dc, old);
            ReleaseDC(e, dc);
            let left = x + a.cx;
            let r = RECT { left, top: y, right: left + b.cx, bottom: y + tm.tmHeight };
            (left >= view.left && r.right <= view.right && y >= view.top && r.bottom <= view.bottom).then_some(r)
        }
    }

    /// No other layer paints over editor `e`, and nothing waits for a paint.
    pub(super) fn hint_alone(&self, e: HWND) -> bool {
        !self.colors_on() && !self.marks_on(e) && !self.whitespace_for(e) && !self.arrows_for(e) && unsafe { GetUpdateRect(e, std::ptr::null_mut(), 0) } == 0
    }

    /// A character typed while the gray text shows (`hint_alone`). `quiet` and a paint
    /// of the whole view cost 1.5 ms. The next letter of the hint only changes its
    /// color: draw that, so the rest of the gray text never leaves the screen. Another
    /// character goes through `quiet`: one paint has the letter and the new gray text.
    pub(super) unsafe fn hint_key(&mut self, e: HWND, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        let old = state(|s| s.hint.as_ref().filter(|h| h.rest.encode_utf16().next() == Some(wparam as u16)).map(|h| h.rect));
        let Some(old) = old else { return quiet(e, WM_CHAR, wparam, lparam) };
        self.note_lines(e);
        let before = view_state(e);
        HideCaret(e);
        QUIET.with(|q| q.set(q.get() + 1));
        SendMessageW(e, WM_SETREDRAW, 0, 0);
        let r = edit_messages(e, WM_CHAR, wparam, lparam);
        SendMessageW(e, WM_SETREDRAW, 1, 0);
        RedrawWindow(e, std::ptr::null(), std::ptr::null_mut(), RDW_VALIDATE | RDW_NOINTERNALPAINT | RDW_NOFRAME | RDW_NOERASE);
        QUIET.with(|q| q.set(q.get() - 1));
        let mid = view_state(e);
        if mid.0 != before.0 {
            // The word went to the next line: only the lines that changed.
            let scrolled = scroll_bits(e, &before, &mid);
            SendMessageW(e, EM_SCROLLCARET, 0, 0);
            if scrolled {
                invalidate_changes(e, &before, &view_state(e), true);
            } else {
                InvalidateRect(e, std::ptr::null(), 0);
            }
        } else {
            let dc = GetDC(e);
            SendMessageW(GetParent(e), WM_CTLCOLOREDIT, dc as usize, e as isize);
            let font = SelectObject(dc, self.syntax_font(e));
            let (c, mut sz) = (wparam as u16, SIZE::default());
            GetTextExtentPoint32W(dc, &c, 1, &mut sz);
            let mut cell = RECT { right: old.left + sz.cx, ..old };
            SetCaretPos(cell.right, cell.top);
            ExtTextOutW(dc, cell.left, cell.top, ETO_OPAQUE | ETO_CLIPPED, &cell, &c, 1, std::ptr::null());
            if shown(e) {
                self.paint_hint(e, dc);
            } else {
                (cell.left, cell.right) = (cell.right, old.right);
                ExtTextOutW(dc, cell.left, cell.top, ETO_OPAQUE, &cell, std::ptr::null(), 0, std::ptr::null());
            }
            SelectObject(dc, font);
            ReleaseDC(e, dc);
        }
        // Their invalidations with redraw off were lost.
        self.update_brackets();
        self.sync_gutter();
        ShowCaret(e);
        UpdateWindow(e);
        r
    }

    /// The gray text over the control's paint in `dc`.
    pub(super) fn paint_hint(&mut self, e: HWND, dc: HDC) {
        if !shown(e) {
            return;
        }
        let Some((at, rest)) = state(|s| s.hint.as_ref().map(|h| (h.at, h.rest.clone()))) else { return };
        let Some(r) = self.hint_rect(e, at, &rest) else { return };
        state(|s| if let Some(h) = &mut s.hint { h.rect = r });
        let font = self.syntax_font(e);
        let w: Vec<u16> = rest.encode_utf16().collect();
        unsafe {
            // The control's own colors for its text, in this theme.
            SendMessageW(GetParent(e), WM_CTLCOLOREDIT, dc as usize, e as isize);
            let gray = if theme::high_contrast() { GetSysColor(COLOR_GRAYTEXT) } else { theme::mix(GetBkColor(dc), GetTextColor(dc), 0.5) };
            SetTextColor(dc, gray);
            let old = SelectObject(dc, font);
            ExtTextOutW(dc, r.left, r.top, ETO_OPAQUE | ETO_CLIPPED, &r, w.as_ptr(), w.len() as u32, std::ptr::null());
            SelectObject(dc, old);
        }
    }

    /// Tab in `e`, or Right: type the gray text, as one undo step. False: none shows. In
    /// plain text, Markdown and Org, Tab also types a space.
    /// As typed characters: with word wrap on, the control wraps the whole text
    /// again for EM_REPLACESEL (see `undo`).
    pub(super) unsafe fn hint_take(&mut self, e: HWND, tab: bool) -> bool {
        if !shown(e) || self.view_only() {
            return false;
        }
        let Some(mut h) = state(|s| s.hint.take()) else { return false };
        let space = tab && h.prose;
        if space {
            h.rest.push(' ');
        }
        self.doc_mut().hist.seal();
        // One change for the history and the other pane, at the end.
        SUPPRESS.with(|f| f.set(true));
        self.split_syncing = true;
        for c in h.rest.encode_utf16() {
            DefSubclassProc(e, WM_CHAR, c as usize, 1);
        }
        self.split_syncing = false;
        SUPPRESS.with(|f| f.set(false));
        if e == self.edit() {
            self.capture(Route::Record);
            self.sync_split_edit(false);
        } else {
            self.sync_split_edit(true); // takes the change too
        }
        self.doc_mut().hist.seal();
        if space {
            state(|s| s.space = Some((e, h.at + h.rest.encode_utf16().count(), h.len + h.rest.encode_utf16().count())));
        }
        self.update_title();
        self.update_status();
        self.update_brackets();
        self.sync_gutter();
        true
    }

    /// The character `ch` comes right after the space that Tab typed. True: it is a space
    /// too, and nothing is typed. A sign of SPACE_ABSORBERS takes the place of the space.
    pub(super) unsafe fn hint_settle(&mut self, e: HWND, ch: WPARAM) -> bool {
        let Some((edit, at, len)) = state(|s| s.space.take()) else { return false };
        if edit != e || dialogs::edit_sel(e) != (at, at) || GetWindowTextLengthW(e).max(0) as usize != len || !self.typing_mode() || self.view_only() {
            return false;
        }
        if ch == 32 {
            return true;
        }
        if char::from_u32(ch as u32).is_some_and(|c| SPACE_ABSORBERS.contains(c)) {
            // The change that the character makes has this one in it.
            SUPPRESS.with(|f| f.set(true));
            let syncing = std::mem::replace(&mut self.split_syncing, true);
            DefSubclassProc(e, WM_CHAR, 8, 1);
            self.split_syncing = syncing;
            SUPPRESS.with(|f| f.set(false));
        }
        false
    }

    /// Esc in `e`: no gray text until the next word. False: none shows.
    pub(super) fn hint_mute(&mut self, e: HWND) -> bool {
        if !shown(e) {
            return false;
        }
        let at = dialogs::edit_sel(e).0;
        let letters = with_edit_text(e, |t| {
            let at = at.min(t.len());
            if state(|s| s.hint.as_ref().is_some_and(|h| h.prose)) {
                return ngram::query(t, at).map(|(_, word)| word.encode_utf16().count());
            }
            complete::typed(&String::from_utf16_lossy(&t[at.saturating_sub(64)..at])).map(|t| t.word.encode_utf16().count())
        });
        if let Some(n) = letters {
            state(|s| s.muted = Some((e, at - n)));
        }
        // `after` takes it off the screen: a paint asked for in `quiet` is lost.
        state(|s| s.hint.iter_mut().for_each(|h| h.at = usize::MAX));
        true
    }

    /// View › Auto-complete, and its button.
    pub(super) fn toggle_auto_complete(&mut self) {
        self.settings.auto_complete = !self.settings.auto_complete;
        if !self.settings.auto_complete {
            let e = state(|s| {
                s.read = Vec::new();
                s.hint.as_ref().map(|h| h.edit)
            });
            if let Some(e) = e {
                hide(e);
            }
            ngram::turn_off();
        }
        self.invalidate_chrome();
    }

    // ------------------------------------------------------------ the words of the tabs

    /// The tabs to read for a hint in the active tab: itself first, then the tabs
    /// with the same language, the one typed in last first.
    fn hint_tabs(&self) -> Vec<&Doc> {
        let lang = self.hint_lang(self.doc());
        if lang == Lang::Secret {
            return Vec::new();
        }
        let own = self.doc().session_id;
        let place = |d: &Doc| if d.session_id == own { 0 } else { state(|s| s.read.iter().position(|r| r.tab == d.session_id).map_or(usize::MAX, |i| i + 1)) };
        let mut tabs: Vec<&Doc> = self.docs.iter().filter(|d| self.hint_lang(d) == lang).collect();
        tabs.sort_by_key(|d| place(d));
        tabs.truncate(complete::MAX_TABS);
        tabs
    }

    /// The first tab whose words are not read, or are of an older text.
    fn hint_stale(&self) -> Option<&Doc> {
        self.hint_tabs().into_iter().find(|d| state(|s| !s.read.iter().any(|r| r.tab == d.session_id && r.rev == d.rev)))
    }

    /// Never on the key press itself: a timer copies the text.
    fn hint_read_soon(&self) {
        let own = self.doc().session_id;
        let wait = state(|s| {
            if s.timer || s.reading {
                return None;
            }
            // The tab typed in moves to the front.
            let known = s.read.iter().position(|r| r.tab == own);
            if let Some(i) = known {
                s.read[..=i].rotate_right(1);
            }
            s.timer = true;
            Some(if known.is_some() { NEXT_READ_MS } else { FIRST_READ_MS })
        });
        if let Some(ms) = wait {
            unsafe { SetTimer(self.hwnd, HINT_TIMER, ms, None) };
        }
    }

    /// HINT_TIMER: hand the text of one tab to a worker. One at a time, so that
    /// only one copy exists.
    pub(super) fn hint_read(&mut self) {
        unsafe { KillTimer(self.hwnd, HINT_TIMER) };
        state(|s| s.timer = false);
        if !self.settings.auto_complete || self.docs.is_empty() || state(|s| s.reading) {
            return;
        }
        let Some(d) = self.hint_stale() else { return };
        let t = &d.shadow;
        // Around the caret of this tab, or the end of another.
        let own = d.session_id == self.doc().session_id;
        let typing_at = if unsafe { GetFocus() } == self.split_clone_edit && !self.split_clone_edit.is_null() { self.split_clone_edit } else { self.edit() };
        let caret = own.then(|| dialogs::edit_sel(typing_at).0);
        let (room, middle) = caret.map_or((complete::OTHER_TEXT, t.len()), |c| (complete::OWN_TEXT, c));
        let mut from = middle.saturating_sub(room / 2).min(t.len().saturating_sub(room));
        let to = t.len().min(from + room);
        if from > 0 {
            // Not from inside a line, nor the line after it: the name of a secret can be
            // on the part that is not read.
            from = t[from..to].iter().enumerate().filter(|(_, &c)| c == 10 || c == 13).nth(3).map_or(to, |(i, _)| from + i + 1);
        }
        let text = t[from..to].to_vec();
        let caret = caret.filter(|&c| c >= from);
        let (tab, rev, lang, hwnd) = (d.session_id, d.rev, self.hint_lang(d), self.hwnd as usize);
        state(|s| s.reading = true);
        ngram::turn_on();
        std::thread::spawn(move || {
            if lang == Lang::Prose {
                ngram::read_tab(tab as u32, &text, caret.map(|c| c - from));
            }
            let index = Index::build(&text, from, caret, &lang);
            drop(text);
            let p = Box::into_raw(Box::new(Read { tab, rev, index }));
            unsafe {
                if PostMessageW(hwnd as HWND, WM_WORDS_READ, 0, p as isize) == 0 {
                    drop(Box::from_raw(p));
                }
            }
        });
    }

    /// WM_WORDS_READ: keep the words, and read the next tab.
    pub(super) fn hint_words(&mut self, read: Box<Read>) {
        let open: Vec<u64> = self.docs.iter().map(|d| d.session_id).collect();
        let on = self.settings.auto_complete;
        state(|s| {
            s.reading = false;
            s.read.retain(|r| open.contains(&r.tab));
            if on && open.contains(&read.tab) {
                match s.read.iter_mut().find(|r| r.tab == read.tab) {
                    Some(r) => *r = *read,
                    None => s.read.push(*read),
                }
                s.read.truncate(complete::MAX_TABS);
            }
        });
        // The active tab changed again while its user types: not at once.
        match self.hint_stale().map(|d| d.session_id == self.doc().session_id) {
            Some(false) if on => self.hint_read(),
            Some(true) if on => self.hint_read_soon(),
            _ => {}
        }
    }

    pub(super) fn test_hint(&self, what: usize) -> isize {
        match what {
            0 => {
                let e = state(|s| s.hint.as_ref().map(|h| h.edit));
                if !e.is_some_and(shown) {
                    return 0;
                }
                let w = wide(&state(|s| s.hint.as_ref().map(|h| h.rest.clone())).unwrap_or_default());
                unsafe { windows_sys::Win32::System::DataExchange::GlobalAddAtomW(w.as_ptr()) as isize }
            }
            1 => (ngram::bytes() + state(|s| s.read.iter().map(|r| r.index.bytes()).sum::<usize>())) as isize,
            _ => (!state(|s| s.reading || s.timer) && self.hint_stale().is_none()) as isize,
        }
    }
}
