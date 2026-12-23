//! Find in files in the folder pane: the filter view shows the matches of a text
//! search in place of the names. A row of a file has a positive lParam, the index
//! into the rows that both modes share. A row of a match has a negative one, and
//! the note with the counts, always the first row, has 0. The tree asks for each
//! text when it draws it (LPSTR_TEXTCALLBACK), so 10,000 rows hold no text of
//! their own.

use super::*;
use crate::file_search::{self, Batch, Done, FileHits, Matcher, Query};
use std::collections::VecDeque;

/// LPARAM = Box<Found>.
pub const WM_FILES_FOUND: u32 = WM_APP + 42;
/// More rows wait for the next slice (Explorer::fill_rows).
pub const FILL_TIMER: usize = 17;
/// The rows go in a slice at a time, so a key never waits longer than this.
const SLICE: Duration = Duration::from_millis(8);
const I_IMAGENONE: i32 = -2;

/// An answer of the search threads.
pub struct Found {
    seq: u32,
    batch: Batch,
}

/// A match to open: the search that found it, and where it was.
#[derive(Clone)]
pub struct HitRef {
    pub path: PathBuf,
    pub query: Query,
    pub line: usize,
    /// The number of the match in its file, and how many the file has.
    pub nth: usize,
    pub total: usize,
}

#[derive(Default)]
pub(super) struct TextState {
    /// The box searches the text of the files, not their names.
    pub on: bool,
    /// The newest search asked for. No text: none, or it was stopped.
    query: Query,
    /// The search that the rows came from.
    shown: Query,
    seq: u32,
    stop: Option<Arc<AtomicBool>>,
    /// Clear the rows of the search before when the first answer comes.
    fresh: bool,
    /// The files of the rows, in the order of FilterState::rows.
    files: Vec<FileHits>,
    /// (file, match) of each match row.
    hits: Vec<(u32, u32)>,
    queue: VecDeque<FileHits>,
    /// The file whose matches go in now: its item, the last child, the next match.
    filling: Option<(HTREEITEM, HTREEITEM, usize)>,
    note: HTREEITEM,
    found: (usize, usize),
    done: Option<Done>,
}

fn insert_callback(tv: HWND, parent: HTREEITEM, after: HTREEITEM, image: i32, param: isize) -> HTREEITEM {
    // Open from the start, so its matches show as they come.
    let open = if param > 0 { TVIS_EXPANDED | TVIS_EXPANDEDONCE } else { 0 };
    let mut ins = TVINSERTSTRUCTW { hParent: parent, hInsertAfter: after, ..Default::default() };
    ins.Anonymous.itemex = TVITEMEXW {
        mask: TVIF_TEXT | TVIF_PARAM | TVIF_IMAGE | TVIF_SELECTEDIMAGE | TVIF_STATE,
        pszText: -1isize as *mut u16, // LPSTR_TEXTCALLBACKW
        iImage: image,
        iSelectedImage: image,
        state: open,
        stateMask: open,
        lParam: param,
        ..Default::default()
    };
    unsafe { SendMessageW(tv, TVM_INSERTITEMW, 0, &ins as *const _ as isize) }
}

/// "mod.rs (12)  ·  src\app"
fn file_label(rel: &str, n: usize) -> String {
    let n = crate::app::group(n);
    match rel.rsplit_once('/') {
        Some((dir, name)) => format!("{name} ({n})  \u{00B7}  {}", dir.replace('/', "\\")),
        None => format!("{rel} ({n})"),
    }
}

/// The first row: how much was found, or that nothing was.
fn count_note(found: (usize, usize), done: Option<Done>) -> String {
    let t = crate::i18n::tr();
    let fill = |s: &str, files: usize| s.replace("{matches}", &crate::app::group(found.0)).replace("{files}", &crate::app::group(files));
    match done {
        None if found.0 == 0 => t.explorer_filter_searching.to_string(),
        None => format!("{} {}", t.explorer_filter_searching, fill(t.explorer_text_found, found.1)),
        Some(d) if found.0 == 0 => fill(t.explorer_text_none, d.searched),
        Some(d) => fill(if d.capped { t.explorer_text_capped } else { t.explorer_text_found }, found.1),
    }
}

impl Explorer {
    pub fn text_mode(&self) -> bool {
        self.text.on
    }

    /// The box looks for file names (off) or for text in the files (on).
    pub fn set_text_mode(&mut self, on: bool) {
        if self.text.on != on {
            self.end_filter();
            self.text.on = on;
            self.apply_strings();
        }
    }

    /// Stop the search that runs. Its rows stay until the next one has an answer.
    pub(super) fn stop_text(&mut self) {
        if let Some(stop) = self.text.stop.take() {
            stop.store(true, Ordering::Relaxed);
        }
        self.text.seq = self.text.seq.wrapping_add(1); // an answer in flight is now stale
        self.text.query = Query::default();
        self.text.queue.clear();
    }

    /// Search the files of the root for q. force: also when these matches show already.
    pub fn start_text(&mut self, q: Query, force: bool, open: HashMap<String, Vec<u16>>) {
        let Some(root) = self.root.clone().filter(|_| !q.text.is_empty()) else { return self.end_filter() };
        if self.filter.active && q == self.text.query && !force {
            return;
        }
        self.stop_text();
        if !self.filter.active {
            self.ensure_results();
            if self.results.is_null() {
                return;
            }
            self.filter.active = true;
            self.sync_views();
        }
        (self.text.found, self.text.done) = ((0, 0), None);
        self.text.query = q.clone();
        let m = match Matcher::new(&q) {
            Ok(m) => m,
            Err(e) => {
                self.clear_rows();
                return self.set_note(crate::text::regex_error(&e));
            }
        };
        self.text.fresh = true;
        self.set_note(count_note((0, 0), None));
        let stop = Arc::new(AtomicBool::new(false));
        self.text.stop = Some(stop.clone());
        let (hwnd, seq, hidden) = (self.parent as usize, self.text.seq, self.show_hidden);
        std::thread::spawn(move || {
            file_search::run(&root, &q, &m, &open, hidden, &stop, &|batch| post(hwnd, WM_FILES_FOUND, Box::new(Found { seq, batch })));
        });
    }

    /// The search threads found more, or they are done.
    pub fn text_found(&mut self, f: Found) {
        if f.seq != self.text.seq || !self.text.on {
            return;
        }
        if std::mem::take(&mut self.text.fresh) {
            self.clear_rows();
            self.text.shown = self.text.query.clone();
        }
        self.text.found.0 += f.batch.files.iter().map(FileHits::len).sum::<usize>();
        self.text.found.1 += f.batch.files.len();
        self.text.queue.extend(f.batch.files);
        if f.batch.done.is_some() {
            self.text.done = f.batch.done;
            self.text.stop = None;
        }
        self.set_note(count_note(self.text.found, self.text.done));
        self.fill_rows();
    }

    /// Put waiting matches into the view, for one slice of time.
    pub fn fill_rows(&mut self) {
        let tv = self.results;
        if tv.is_null() || (self.text.queue.is_empty() && self.text.filling.is_none()) {
            return;
        }
        // WM_SETREDRAW on shows a hidden window, so only a shown one gets it.
        let shown = unsafe { GetWindowLongW(tv, GWL_STYLE) } as u32 & WS_VISIBLE != 0;
        if shown {
            unsafe { SendMessageW(tv, WM_SETREDRAW, 0, 0) };
        }
        let start = Instant::now();
        let mut k = 0usize;
        loop {
            k += 1;
            if k.is_multiple_of(32) && start.elapsed() >= SLICE {
                break;
            }
            if let Some((item, last, n)) = self.text.filling {
                let file = self.text.files.len() - 1;
                if n == self.text.files[file].len() {
                    self.text.filling = None;
                    unsafe {
                        if SendMessageW(tv, TVM_GETITEMSTATE, item as usize, TVIS_EXPANDED as isize) as u32 & TVIS_EXPANDED == 0 {
                            SendMessageW(tv, TVM_EXPAND, TVE_EXPAND as usize, item);
                        }
                    }
                    continue;
                }
                self.text.hits.push((file as u32, n as u32));
                let after = if last == 0 { TVI_LAST } else { last };
                let row = insert_callback(tv, item, after, I_IMAGENONE, -(self.text.hits.len() as isize));
                self.text.filling = Some((item, row, n + 1));
            } else if let Some(f) = self.text.queue.pop_front() {
                let Some(root) = self.root.as_deref() else { break };
                let path = root.join(f.rel.replace('/', "\\"));
                let image = self.icon(Kind::File, f.rel.rsplit('/').next().unwrap_or(&f.rel), false);
                self.filter.rows.push(path);
                self.text.files.push(f);
                let item = insert_callback(tv, TVI_ROOT, TVI_LAST, image, self.filter.rows.len() as isize);
                self.text.filling = Some((item, 0, 0));
            } else {
                break;
            }
        }
        unsafe {
            if shown {
                SendMessageW(tv, WM_SETREDRAW, 1, 0);
                InvalidateRect(tv, std::ptr::null(), 1);
            }
            if self.text.filling.is_some() || !self.text.queue.is_empty() {
                SetTimer(self.parent, FILL_TIMER, 10, None); // the app stops it at each tick
            }
        }
    }

    pub(super) fn clear_rows(&mut self) {
        if !self.results.is_null() {
            let shown = unsafe { GetWindowLongW(self.results, GWL_STYLE) } as u32 & WS_VISIBLE != 0;
            unsafe {
                if shown {
                    SendMessageW(self.results, WM_SETREDRAW, 0, 0);
                }
                SendMessageW(self.results, TVM_DELETEITEM, 0, TVI_ROOT);
                if shown {
                    SendMessageW(self.results, WM_SETREDRAW, 1, 0);
                    InvalidateRect(self.results, std::ptr::null(), 1);
                }
            }
        }
        self.filter.rows.clear();
        self.filter.note = None;
        self.text.files.clear();
        self.text.hits.clear();
        self.text.filling = None;
        self.text.note = 0;
    }

    fn set_note(&mut self, note: String) {
        if self.filter.note.as_ref() == Some(&note) {
            return;
        }
        self.filter.note = Some(note);
        if self.text.note == 0 {
            self.text.note = insert_callback(self.results, TVI_ROOT, TVI_FIRST, I_IMAGENONE, 0);
            return;
        }
        let mut r: RECT = unsafe { std::mem::zeroed() };
        unsafe {
            // TVM_GETITEMRECT takes the item handle in the RECT it fills.
            *(&mut r as *mut RECT as *mut HTREEITEM) = self.text.note;
            if SendMessageW(self.results, TVM_GETITEMRECT, 0, &mut r as *mut _ as isize) != 0 {
                InvalidateRect(self.results, &r, 0);
            }
        }
    }

    fn row_param(&self, item: HTREEITEM) -> Option<isize> {
        let mut it = TVITEMW { mask: TVIF_PARAM | TVIF_HANDLE, hItem: item, ..Default::default() };
        let ok = item != 0 && unsafe { SendMessageW(self.results, TVM_GETITEMW, 0, &mut it as *mut _ as isize) } != 0;
        ok.then_some(it.lParam)
    }

    fn hit_of(&self, param: isize) -> Option<(usize, usize)> {
        let k = usize::try_from(-param).ok()?.checked_sub(1)?;
        self.text.hits.get(k).map(|&(f, n)| (f as usize, n as usize))
    }

    fn hit_ref(&self, (file, nth): (usize, usize)) -> Option<HitRef> {
        let f = self.text.files.get(file)?;
        Some(HitRef { path: self.filter.rows.get(file)?.clone(), query: self.text.shown.clone(), line: f.line(nth), nth, total: f.len() })
    }

    /// The file of the selected match, with the item of its row.
    pub(super) fn selected_hit_file(&self) -> Option<(usize, HTREEITEM)> {
        if !self.text.on || self.results.is_null() {
            return None;
        }
        let item = unsafe { SendMessageW(self.results, TVM_GETNEXTITEM, TVGN_CARET as usize, 0) };
        let (file, _) = self.hit_of(self.row_param(item)?)?;
        Some((file, unsafe { SendMessageW(self.results, TVM_GETNEXTITEM, TVGN_PARENT as usize, item) }))
    }

    /// Enter in the box: the first match of the search that shows.
    pub fn first_hit(&self) -> Option<HitRef> {
        if !self.filter.active || self.text.fresh || self.text.files.is_empty() { None } else { self.hit_ref((0, 0)) }
    }

    /// The search of the box runs or is done: Enter can open its first match.
    pub fn text_current(&self, q: &Query) -> bool {
        self.filter.active && !q.text.is_empty() && self.text.query == *q
    }

    /// The first row under the note.
    pub(super) fn first_result(&self) -> HTREEITEM {
        let first = unsafe { SendMessageW(self.results, TVM_GETNEXTITEM, TVGN_ROOT as usize, 0) };
        let next = if first != 0 && first == self.text.note { unsafe { SendMessageW(self.results, TVM_GETNEXTITEM, TVGN_NEXT as usize, first) } } else { 0 };
        if next != 0 { next } else { first }
    }

    /// Collapse the files, so only their names and counts show.
    pub(super) fn collapse_results(&self) {
        let mut c = unsafe { SendMessageW(self.results, TVM_GETNEXTITEM, TVGN_ROOT as usize, 0) };
        while c != 0 {
            unsafe {
                SendMessageW(self.results, TVM_EXPAND, TVE_COLLAPSE as usize, c);
                c = SendMessageW(self.results, TVM_GETNEXTITEM, TVGN_NEXT as usize, c);
            }
        }
    }

    /// A file of the rows has a new name.
    pub(super) fn rename_result(&mut self, row: usize, rel: String) {
        if let Some(f) = self.text.files.get_mut(row) {
            f.rel = rel;
            unsafe { InvalidateRect(self.results, std::ptr::null(), 1) };
        }
    }

    fn row_text(&self, param: isize) -> String {
        if param > 0 {
            return self.text.files.get(param as usize - 1).map_or(String::new(), |f| file_label(&f.rel, f.len()));
        }
        match self.hit_of(param) {
            Some((f, n)) => self.text.files.get(f).map_or(String::new(), |f| f.label(n).to_string()),
            None => self.filter.note.clone().unwrap_or_default(),
        }
    }

    /// A WM_NOTIFY from the view in text mode, or None: a file row acts as in the name filter.
    pub(super) fn notify_text(&mut self, lparam: LPARAM) -> Option<(LRESULT, Option<Action>)> {
        let copy = |s: &str, to: *mut u16, max: i32| {
            if !to.is_null() && max > 1 {
                let mut w: Vec<u16> = s.encode_utf16().take(max as usize - 1).collect();
                w.push(0);
                unsafe { std::ptr::copy_nonoverlapping(w.as_ptr(), to, w.len()) };
            }
        };
        let hdr = unsafe { &*(lparam as *const NMHDR) };
        match hdr.code {
            TVN_GETDISPINFOW => {
                let nm = unsafe { &*(lparam as *const NMTVDISPINFOW) };
                if nm.item.mask & TVIF_TEXT != 0 {
                    copy(&self.row_text(nm.item.lParam), nm.item.pszText, nm.item.cchTextMax);
                }
                Some((0, None))
            }
            NM_CLICK => {
                let pos = unsafe { GetMessagePos() };
                let mut pt = POINT { x: (pos & 0xFFFF) as i16 as i32, y: ((pos >> 16) & 0xFFFF) as i16 as i32 };
                unsafe { ScreenToClient(self.results, &mut pt) };
                let mut ht = TVHITTESTINFO { pt, ..Default::default() };
                let item = unsafe { SendMessageW(self.results, TVM_HITTEST, 0, &mut ht as *mut _ as isize) };
                let hit = self.hit_of(self.row_param(item)?)?;
                Some((0, self.hit_ref(hit).map(Action::OpenHit)))
            }
            TVN_GETINFOTIPW => {
                let nm = unsafe { &*(lparam as *const NMTVGETINFOTIPW) };
                let param = self.row_param(nm.hItem)?;
                self.hit_of(param)?;
                copy(&self.row_text(param), nm.pszText, nm.cchTextMax);
                Some((0, None))
            }
            TVN_KEYDOWN => {
                use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_DELETE, VK_F2, VK_RETURN, VK_UP};
                let nm = unsafe { &*(lparam as *const NMTVKEYDOWN) };
                let caret = unsafe { SendMessageW(self.results, TVM_GETNEXTITEM, TVGN_CARET as usize, 0) };
                let param = self.row_param(caret).unwrap_or(0);
                match nm.wVKey {
                    // Up on the first file: to the box, not to the note.
                    VK_UP if caret == 0 || caret == self.text.note || caret == self.first_result() => Some((1, Some(Action::FocusFilter))),
                    VK_RETURN if param <= 0 => Some((1, self.hit_of(param).and_then(|h| self.hit_ref(h)).map(Action::OpenHit))),
                    // These change the file, so only the row of the file takes them.
                    VK_DELETE | VK_F2 if param <= 0 => Some((1, None)),
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_row_has_the_counts() {
        let done = |capped| Some(Done { searched: 1200, capped });
        assert_eq!(count_note((0, 0), None), crate::i18n::tr().explorer_filter_searching);
        let note = count_note((1234, 5), done(false));
        assert!(note.contains("1,234") && note.contains('5') && !note.contains('{'), "{note}");
        assert!(count_note((0, 0), done(false)).contains("1,200"));
        assert_ne!(count_note((10_000, 5), done(true)), count_note((10_000, 5), done(false)));
        assert_eq!(file_label("src/app/mod.rs", 12), "mod.rs (12)  \u{00B7}  src\\app");
    }
}
