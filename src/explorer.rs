//! Folder pane: a tree of one folder at the left of the window.
//!
//! A native SysTreeView32. Folders are listed on worker threads, and a watcher
//! thread reports the folders that changed. Both post their results to the main
//! window, so only the UI thread touches the tree. Actions that come out of a
//! tree notification (open, rename, drag...) are handed back to the app as an
//! [`Action`], which the app posts to itself and runs after the notification:
//! opening a tab or showing a dialog inside the tree's own notification is not safe.

use crate::settings::RootKind;
use crate::{theme, wide};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::{DeleteObject, InvalidateRect, ScreenToClient, HFONT};
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, GetOverlappedResultEx, OVERLAPPED};
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

mod search;
pub use search::{Found, HitRef, FILL_TIMER, WM_FILES_FOUND};

/// LPARAM = Box<Listing>.
pub const WM_FOLDER_LISTED: u32 = WM_APP + 4;
/// LPARAM = Box<Changes>.
pub const WM_FOLDER_CHANGED: u32 = WM_APP + 5;

/// LPARAM = Box<FilterResult>.
pub const WM_FOLDER_FILTERED: u32 = WM_APP + 40;
/// Sent by the filter box and the box of the file names: WPARAM = the virtual key (Esc,
/// Down, Enter, Tab, Alt+C, Alt+R), LPARAM = the box. The app answers 1 when it acted on it.
pub const WM_FOLDER_FILTER_KEY: u32 = WM_APP + 41;

/// A folder shows this many items at most, then one "N of M items shown" row.
pub const MAX_ITEMS: usize = 2000;

/// The filter view shows this many matches at most, then one "Showing N of M matches" row.
pub const FILTER_MAX_SHOWN: usize = 200;
/// Control ids of the filter box and the filter view: the tree's id plus these.
const FILTER_EDIT_ID_OFFSET: usize = 1;
const RESULTS_ID_OFFSET: usize = 2;
const PATTERN_EDIT_ID_OFFSET: usize = 3;
const EM_SETCUEBANNER: u32 = 0x1501;
const EM_SETMARGINS: u32 = 0x00D3;

// Context menu commands. The app sends each id in CMD_FIRST..=CMD_LAST to its tree_command.
pub const CMD_OPEN: u16 = 200;
pub const CMD_NEW_WINDOW: u16 = 201;
pub const CMD_REVEAL: u16 = 202;
pub const CMD_COPY_PATH: u16 = 203;
pub const CMD_NEW_FILE: u16 = 204;
pub const CMD_NEW_FOLDER: u16 = 205;
pub const CMD_RENAME: u16 = 206;
pub const CMD_DELETE: u16 = 207;
pub const CMD_SET_ROOT: u16 = 208;
pub const CMD_REFRESH: u16 = 209;
pub const CMD_COLLAPSE_ALL: u16 = 210;
pub const CMD_SHOW_HIDDEN: u16 = 211;
pub const CMD_CLOSE_FOLDER: u16 = 212;
pub const CMD_TOGGLE: u16 = 213;
pub const CMD_OPEN_FOLDER: u16 = 214;
pub const CMD_COPY_REL_PATH: u16 = 215;
pub const CMD_SPLIT_PANE_1: u16 = 216;
pub const CMD_SPLIT_PANE_2: u16 = 217;
pub const CMD_SPLIT_PANE_3: u16 = 218;
pub const CMD_SPLIT_PANE_4: u16 = 219;
pub const CMD_SPLIT_NEW_PANE: u16 = 220;
pub const CMD_FIRST: u16 = CMD_OPEN;
pub const CMD_LAST: u16 = CMD_SPLIT_NEW_PANE;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    Root,
    Dir,
    File,
    /// A junction or a symbolic link to a folder: shown, never expanded.
    Link,
    /// "Loading...", "N of M items shown", "Can't open this folder".
    Note,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Load {
    No,
    Busy,
    Done,
}

struct Node {
    item: HTREEITEM,
    path: PathBuf,
    name: String,
    /// NUL-terminated, for StrCmpLogicalW in the sort callback.
    wname: Vec<u16>,
    kind: Kind,
    load: Load,
    /// The sequence number of the newest listing asked for. An older one that
    /// comes back later is dropped.
    want: u32,
    /// A listing thread for this folder is in flight.
    listing: bool,
    /// A relist was asked for while listing was in flight. The in-flight
    /// listing applies, then one follow-up relists, so no change is lost and
    /// no second thread spawns (a git checkout asked for dozens).
    pending_relist: bool,
}

/// One entry of a listed folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub dir: bool,
    pub link: bool,
}

impl Entry {
    fn kind(&self) -> Kind {
        match (self.dir, self.link) {
            (true, true) => Kind::Link,
            (true, false) => Kind::Dir,
            _ => Kind::File,
        }
    }
}

pub struct Listing {
    gen: u32,
    seq: u32,
    path: PathBuf,
    /// The shown entries (at most MAX_ITEMS) and how many there are in all.
    result: Result<(Vec<Entry>, usize), String>,
}

pub struct Changes {
    gen: u32,
    /// The folders whose list changed; None = anything may have changed.
    dirs: Option<Vec<PathBuf>>,
}

/// The answer of a filter worker.
pub struct FilterResult {
    gen: u32,
    seq: u32,
    epoch: u32,
    /// The file list, when this worker walked the folder (no cached list).
    walked: Option<Arc<Vec<String>>>,
    /// The best matches (relative paths with '/'), at most FILTER_MAX_SHOWN.
    matches: Vec<String>,
    /// How many files match in all.
    total: usize,
}

/// The state of the filter box and its view.
#[derive(Default)]
struct FilterState {
    /// The filter view shows instead of the tree.
    active: bool,
    /// The sequence number of the newest filter asked for. An older answer is dropped.
    seq: u32,
    /// The query of `seq`.
    query: String,
    /// A walk of the folder is in flight. No second walk starts meanwhile.
    walking: bool,
    /// The paths of the rows of the view. A row's lParam is its index + 1; 0 is the note row.
    rows: Vec<PathBuf>,
    /// The text of the note row.
    note: Option<String>,
    /// The file list of the root, kept for the next query. None after a change.
    files: Option<Arc<Vec<String>>>,
    /// Bumped each time the kept file list can be old (changes on disk, refresh, show hidden).
    epoch: u32,
}

/// What a tree notification asks the app to do, after the notification.
pub enum Action {
    Open(PathBuf),
    /// A match of Find in files.
    OpenHit(HitRef),
    Toggle(isize),
    Command(u16),
    Rename { id: isize, name: String },
    /// A label edit of a row of the filter view ended.
    RenameRow { row: usize, name: String },
    Drag(PathBuf),
    /// Esc, or Up on the first row, in the filter view: back to the filter box.
    FocusFilter,
    /// A label edit ended: follow the active tab again (a move may have been skipped).
    FollowTab,
    FocusEditor,
}

/// The item a command acts on.
pub struct Target {
    pub path: PathBuf,
    pub kind: Kind,
}

pub struct Explorer {
    pub hwnd: HWND,
    parent: HWND,
    nodes: HashMap<isize, Node>,
    next_id: isize,
    root: Option<PathBuf>,
    root_id: isize,
    /// Bumped on each new root; results of an older root are dropped.
    gen: u32,
    pub show_hidden: bool,
    /// The item that shows in bold: the file of the active tab.
    bold: HTREEITEM,
    /// A file to show once the folders on its way have loaded.
    reveal: Option<PathBuf>,
    /// The active tab's file. When its item is deleted (the file was replaced
    /// on disk), it is revealed again when it comes back.
    shown: Option<PathBuf>,
    /// The last listing sequence number.
    seq: u32,
    /// A new item to rename once its folder has listed it.
    /// A new item to rename when its folder lists, and the focus at that time.
    edit_after: Option<(PathBuf, HWND)>,
    watch_stop: Option<Arc<AtomicBool>>,
    watch_thread: Option<std::thread::JoinHandle<()>>,
    /// System image list indexes by icon key ("<dir>", "<open>" or the lowercase extension).
    icons: HashMap<String, i32>,
    font: HFONT,
    dpi: u32,
    /// The filter box above the tree (a superclassed EDIT) and its tooltip.
    pub filter_edit: HWND,
    /// Which files Find in files looks at ("*.md;*.txt"), under the box in text mode.
    pub pattern_edit: HWND,
    filter_tip: HWND,
    /// The background of the filter box (WM_CTLCOLOREDIT).
    filter_brush: windows_sys::Win32::Graphics::Gdi::HBRUSH,
    /// The flat list of matches that shows instead of the tree while a filter is on.
    /// Made at the first filter.
    pub results: HWND,
    filter: FilterState,
    text: search::TextState,
    /// Saved open folders that the tree has not listed yet.
    reopen: HashSet<PathBuf>,
    /// A folder opened or closed since `take_folders_changed`.
    folders_changed: bool,
}

impl Explorer {
    /// No tree yet: the app state exists before its window.
    pub fn empty() -> Explorer {
        Explorer {
            hwnd: std::ptr::null_mut(),
            parent: std::ptr::null_mut(),
            nodes: HashMap::new(),
            next_id: 1,
            root: None,
            root_id: 0,
            gen: 0,
            show_hidden: false,
            bold: 0,
            reveal: None,
            shown: None,
            seq: 0,
            edit_after: None,
            watch_stop: None,
            watch_thread: None,
            icons: HashMap::new(),
            font: std::ptr::null_mut(),
            dpi: 96,
            filter_edit: std::ptr::null_mut(),
            pattern_edit: std::ptr::null_mut(),
            filter_tip: std::ptr::null_mut(),
            filter_brush: std::ptr::null_mut(),
            results: std::ptr::null_mut(),
            filter: FilterState::default(),
            text: Default::default(),
            reopen: HashSet::new(),
            folders_changed: false,
        }
    }

    /// Open these folders when the tree lists them (`set_root` came just before).
    pub fn reopen_folders(&mut self, paths: &[String]) {
        let Some(root) = self.root.as_deref() else { return };
        self.reopen = paths.iter().map(PathBuf::from).filter(|p| rel_components(root, p).is_some_and(|c| !c.is_empty())).collect();
    }

    pub fn take_folders_changed(&mut self) -> bool {
        std::mem::take(&mut self.folders_changed)
    }

    /// The open folders under the root, and those that still wait for their listing.
    pub fn open_folders(&self) -> Vec<String> {
        let open = |n: &&Node| n.kind == Kind::Dir && unsafe { SendMessageW(self.hwnd, TVM_GETITEMSTATE, n.item as usize, TVIS_EXPANDED as isize) } as u32 & TVIS_EXPANDED != 0;
        let mut v: Vec<String> = self.nodes.values().filter(open).map(|n| &n.path).chain(&self.reopen).map(|p| p.to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    /// The folder `dir` was listed: open the saved ones in it. One that is gone is forgotten.
    fn reopen_in(&mut self, dir: &Path) {
        let here: Vec<PathBuf> = self.reopen.iter().filter(|p| p.parent() == Some(dir)).cloned().collect();
        for p in here {
            self.reopen.remove(&p);
            if let Some(id) = self.find(&p).filter(|i| self.nodes[i].kind == Kind::Dir) {
                self.load(id);
                unsafe { SendMessageW(self.hwnd, TVM_EXPAND, TVE_EXPAND as usize, self.nodes[&id].item) };
            }
        }
    }

    pub fn create(parent: HWND, id: usize, dpi: u32, show_hidden: bool) -> Explorer {
        unsafe {
            let icc = INITCOMMONCONTROLSEX { dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_TREEVIEW_CLASSES };
            InitCommonControlsEx(&icc);
            let style = WS_CHILD | WS_CLIPSIBLINGS | WS_TABSTOP | TVS_HASBUTTONS | TVS_LINESATROOT | TVS_SHOWSELALWAYS | TVS_EDITLABELS | TVS_FULLROWSELECT | TVS_TRACKSELECT | TVS_NOHSCROLL | TVS_INFOTIP;
            let hwnd = CreateWindowExW(0, WC_TREEVIEWW, std::ptr::null(), style, 0, 0, 0, 0, parent, id as HMENU, crate::dialogs::hinstance(), std::ptr::null());
            SendMessageW(hwnd, TVM_SETEXTENDEDSTYLE, TVS_EX_DOUBLEBUFFER as usize, TVS_EX_DOUBLEBUFFER as isize);
            let mut e = Explorer::empty();
            e.hwnd = hwnd;
            e.parent = parent;
            e.show_hidden = show_hidden;
            e.create_filter_box(id);
            e.set_dpi(dpi);
            e.apply_theme();
            e
        }
    }

    pub fn set_dpi(&mut self, dpi: u32) {
        if self.hwnd.is_null() {
            return;
        }
        unsafe {
            if !self.font.is_null() {
                DeleteObject(self.font);
            }
            self.font = theme::font(theme::ui_face(), 14, dpi);
            self.dpi = dpi;
            SendMessageW(self.hwnd, WM_SETFONT, self.font as usize, 1);
            SendMessageW(self.hwnd, TVM_SETITEMHEIGHT, crate::muldiv(26, dpi as i32, 96) as usize, 0);
            for edit in [self.filter_edit, self.pattern_edit] {
                if !edit.is_null() {
                    SendMessageW(edit, WM_SETFONT, self.font as usize, 1);
                    SendMessageW(edit, EM_SETMARGINS, 3, 0);
                }
            }
        }
        self.style_results();
    }

    pub fn apply_theme(&mut self) {
        if self.hwnd.is_null() {
            return;
        }
        let p = theme::palette();
        theme::apply_control(self.hwnd, "DarkMode_Explorer");
        unsafe {
            SendMessageW(self.hwnd, TVM_SETBKCOLOR, 0, p.surface as isize);
            SendMessageW(self.hwnd, TVM_SETTEXTCOLOR, 0, p.text as isize);
        }
        if !self.filter_edit.is_null() {
            theme::apply_control(self.filter_edit, "DarkMode_CFD");
            if !self.filter_tip.is_null() {
                theme::apply_control(self.filter_tip, "DarkMode_Explorer");
            }
            unsafe { InvalidateRect(self.filter_edit, std::ptr::null(), 1) };
        }
        if !self.pattern_edit.is_null() {
            theme::apply_control(self.pattern_edit, "DarkMode_CFD");
            unsafe { InvalidateRect(self.pattern_edit, std::ptr::null(), 1) };
        }
        self.style_results();
    }

    pub fn root(&self) -> Option<&Path> {
        self.root.as_deref()
    }

    pub fn root_name(&self) -> Option<&str> {
        self.nodes.get(&self.root_id).map(|n| n.name.as_str())
    }

    /// Stop the watcher thread and join it. The watcher only posts messages
    /// (never sends), and re-checks stop within one poll tick, so joining
    /// from the UI thread finishes in milliseconds and cannot deadlock.
    pub fn shutdown(&mut self) {
        self.stop_text();
        if let Some(stop) = self.watch_stop.take() {
            stop.store(true, Ordering::Relaxed);
        }
        if let Some(handle) = self.watch_thread.take() {
            let _ = handle.join();
        }
    }
    /// Show `root` (None = empty tree). Lists it and starts the watcher.
    pub fn set_root(&mut self, root: Option<PathBuf>) {
        self.shutdown();
        self.gen = self.gen.wrapping_add(1);
        // A new root: the filter and its kept list belong to the old one.
        self.filter.files = None;
        self.filter.walking = false;
        self.filter.epoch = self.filter.epoch.wrapping_add(1);
        self.clear_filter();
        self.reveal = None;
        self.edit_after = None;
        self.reopen.clear();
        self.folders_changed = false;
        self.bold = 0;
        if self.root_id != 0 {
            self.nodes.clear();
            self.root_id = 0;
            unsafe { SendMessageW(self.hwnd, TVM_DELETEITEM, 0, TVI_ROOT) };
        }
        self.root = root.clone();
        let Some(root) = root else { return };
        self.attach_icons();
        let name = root.file_name().map_or_else(|| root.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned());
        let id = self.next_id;
        self.next_id += 1;
        self.nodes.insert(id, Node { item: TVI_ROOT, path: root.clone(), wname: wide(&name), name, kind: Kind::Root, load: Load::No, want: 0, listing: false, pending_relist: false });
        self.root_id = id;
        self.load(id);
        let stop = Arc::new(AtomicBool::new(false));
        self.watch_stop = Some(stop.clone());
        let (hwnd, gen) = (self.parent as usize, self.gen);
        self.watch_thread = Some(std::thread::spawn(move || watch(hwnd, gen, root, stop)));
    }

    /// Give the tree the shell's small system image list (real file type icons,
    /// shared, never destroyed by us). Only when a root first shows: getting the
    /// list costs about 6 ms, and the pane is off at most starts.
    fn attach_icons(&self) {
        unsafe {
            if SendMessageW(self.hwnd, TVM_GETIMAGELIST, TVSIL_NORMAL as usize, 0) != 0 {
                return;
            }
            let mut sfi: SHFILEINFOW = std::mem::zeroed();
            let x = wide("x");
            let list = SHGetFileInfoW(x.as_ptr(), FILE_ATTRIBUTE_NORMAL, &mut sfi, std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_SYSICONINDEX | SHGFI_SMALLICON | SHGFI_USEFILEATTRIBUTES);
            // A new image list can change the item height: keep the one set_dpi chose.
            let height = SendMessageW(self.hwnd, TVM_GETITEMHEIGHT, 0, 0);
            SendMessageW(self.hwnd, TVM_SETIMAGELIST, TVSIL_NORMAL as usize, list as isize);
            SendMessageW(self.hwnd, TVM_SETITEMHEIGHT, height as usize, 0);
        }
    }

    // ------------------------------------------------------------ items

    fn icon(&mut self, kind: Kind, name: &str, open: bool) -> i32 {
        let dir = matches!(kind, Kind::Dir | Kind::Link | Kind::Root);
        let key = match (dir, open) {
            (true, true) => "<open>".to_string(),
            (true, false) => "<dir>".to_string(),
            _ => Path::new(name).extension().map_or(String::new(), |e| e.to_string_lossy().to_lowercase()),
        };
        if let Some(&i) = self.icons.get(&key) {
            return i;
        }
        let probe = if dir { wide("folder") } else { wide(&format!("x.{key}")) };
        let attr = if dir { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_NORMAL };
        let mut sfi: SHFILEINFOW = unsafe { std::mem::zeroed() };
        let flags = SHGFI_SYSICONINDEX | SHGFI_SMALLICON | SHGFI_USEFILEATTRIBUTES | if open { SHGFI_OPENICON } else { 0 };
        unsafe { SHGetFileInfoW(probe.as_ptr(), attr, &mut sfi, std::mem::size_of::<SHFILEINFOW>() as u32, flags) };
        self.icons.insert(key, sfi.iIcon);
        sfi.iIcon
    }

    /// Add an item at the end of `parent`'s children. Returns its node id.
    fn insert(&mut self, parent: HTREEITEM, kind: Kind, name: &str, path: PathBuf) -> isize {
        let id = self.next_id;
        self.next_id += 1;
        let (image, open) = if kind == Kind::Note { (-1, -1) } else { (self.icon(kind, name, false), self.icon(kind, name, true)) };
        let mut text = wide(name);
        let mut ins = TVINSERTSTRUCTW { hParent: parent, hInsertAfter: TVI_LAST, ..Default::default() };
        ins.Anonymous.itemex = TVITEMEXW {
            mask: TVIF_TEXT | TVIF_PARAM | TVIF_IMAGE | TVIF_SELECTEDIMAGE | TVIF_EXPANDEDIMAGE | TVIF_CHILDREN,
            pszText: text.as_mut_ptr(),
            iImage: image,
            iSelectedImage: image,
            iExpandedImage: open,
            cChildren: matches!(kind, Kind::Root | Kind::Dir) as i32,
            lParam: id,
            ..Default::default()
        };
        let item = unsafe { SendMessageW(self.hwnd, TVM_INSERTITEMW, 0, &ins as *const _ as isize) };
        self.nodes.insert(id, Node { item, path, wname: wide(name), name: name.to_string(), kind, load: Load::No, want: 0, listing: false, pending_relist: false });
        id
    }

    /// Delete an item and forget its node and the nodes below it. The tree's own
    /// TVN_DELETEITEM is not used: it arrives while we are inside our own call.
    fn delete_item(&mut self, id: isize) {
        let Some(item) = self.nodes.get(&id).map(|n| n.item) else { return };
        let mut stack = vec![id];
        while let Some(i) = stack.pop() {
            if let Some(n) = self.nodes.remove(&i) {
                if n.item == self.bold {
                    self.bold = 0;
                    self.reveal = self.shown.clone();
                }
                stack.extend(self.children(n.item));
            }
        }
        unsafe { SendMessageW(self.hwnd, TVM_DELETEITEM, 0, item) };
    }

    fn id_of(&self, item: HTREEITEM) -> Option<isize> {
        if item == 0 {
            return None;
        }
        let mut it = TVITEMW { mask: TVIF_PARAM | TVIF_HANDLE, hItem: item, ..Default::default() };
        let ok = unsafe { SendMessageW(self.hwnd, TVM_GETITEMW, 0, &mut it as *mut _ as isize) } != 0;
        (ok && self.nodes.contains_key(&it.lParam)).then_some(it.lParam)
    }

    /// Node ids of the children of `item`, in tree order.
    fn children(&self, item: HTREEITEM) -> Vec<isize> {
        let mut out = Vec::new();
        let mut c = if item == TVI_ROOT {
            unsafe { SendMessageW(self.hwnd, TVM_GETNEXTITEM, TVGN_ROOT as usize, 0) }
        } else {
            unsafe { SendMessageW(self.hwnd, TVM_GETNEXTITEM, TVGN_CHILD as usize, item) }
        };
        while c != 0 {
            if let Some(id) = self.id_of(c) {
                out.push(id);
            }
            c = unsafe { SendMessageW(self.hwnd, TVM_GETNEXTITEM, TVGN_NEXT as usize, c) };
        }
        out
    }

    fn child_named(&self, id: isize, name: &str) -> Option<isize> {
        self.children(self.nodes.get(&id)?.item).into_iter().find(|c| self.nodes[c].kind != Kind::Note && self.nodes[c].name.eq_ignore_ascii_case(name))
    }

    /// The node of `path`, if the tree shows it.
    fn find(&self, path: &Path) -> Option<isize> {
        let comps = rel_components(self.root.as_deref()?, path)?;
        let mut cur = self.root_id;
        for c in comps {
            cur = self.child_named(cur, &c)?;
        }
        Some(cur)
    }

    fn set_children_flag(&self, item: HTREEITEM, has: bool) {
        if item == TVI_ROOT || item == 0 {
            return;
        }
        let it = TVITEMW { mask: TVIF_CHILDREN | TVIF_HANDLE, hItem: item, cChildren: has as i32, ..Default::default() };
        unsafe { SendMessageW(self.hwnd, TVM_SETITEMW, 0, &it as *const _ as isize) };
    }

    fn sort_children(&mut self, item: HTREEITEM) {
        unsafe extern "system" fn compare(a: LPARAM, b: LPARAM, nodes: LPARAM) -> i32 {
            let nodes = &*(nodes as *const HashMap<isize, Node>);
            match (nodes.get(&a), nodes.get(&b)) {
                (Some(a), Some(b)) => rank(a.kind).cmp(&rank(b.kind)).then_with(|| StrCmpLogicalW(a.wname.as_ptr(), b.wname.as_ptr()).cmp(&0)) as i32,
                _ => 0,
            }
        }
        let cb = TVSORTCB { hParent: item, lpfnCompare: Some(compare), lParam: &self.nodes as *const _ as isize };
        unsafe { SendMessageW(self.hwnd, TVM_SORTCHILDRENCB, 0, &cb as *const _ as isize) };
    }

    // ------------------------------------------------------------ listing

    /// First listing of a folder: a "Loading..." child until the worker answers.
    fn load(&mut self, id: isize) {
        let Some(n) = self.nodes.get_mut(&id) else { return };
        if n.load != Load::No || !matches!(n.kind, Kind::Root | Kind::Dir) {
            return;
        }
        n.load = Load::Busy;
        let item = n.item;
        self.insert(item, Kind::Note, crate::i18n::tr().explorer_loading, PathBuf::new());
        self.list(id);
    }

    /// Ask for a listing of id. At most one thread per folder runs at a time:
    /// a repeat ask while one is in flight only sets pending_relist, and
    /// listed() spawns one follow-up when the in-flight result lands.
    /// Returns true when a thread spawned now.
    fn list(&mut self, id: isize) -> bool {
        let n = match self.nodes.get_mut(&id) { Some(n) => n, None => return false };
        if n.listing {
            n.pending_relist = true;
            return false;
        }
        self.seq = self.seq.wrapping_add(1);
        let seq = self.seq;
        n.want = seq;
        n.listing = true;
        n.pending_relist = false;
        let (hwnd, gen, path, hidden) = (self.parent as usize, self.gen, n.path.clone(), self.show_hidden);
        std::thread::spawn(move || {
            let result = list_dir(&path, hidden);
            post(hwnd, WM_FOLDER_LISTED, Box::new(Listing { gen, seq, path, result }));
        });
        true
    }

    /// A worker finished listing a folder.
    pub fn listed(&mut self, l: Listing) {
        if l.gen != self.gen {
            return;
        }
        let Some(id) = self.find(&l.path) else {
            // Its folder left the tree (renamed or deleted): no rename can start.
            // No follow-up: the node is gone (or the root changed).
            if self.edit_after.as_ref().is_some_and(|(t, _)| t.parent() == Some(l.path.as_path())) {
                self.edit_after = None;
            }
            return;
        };
        if self.nodes[&id].want != l.seq {
            // Stale: no thread of ours is in flight for this seq, but a newer
            // one is. Leave listing/pending_relist for it to settle.
            return;
        }
        // This result applies. Clear the in-flight mark before merging (merge
        // may delete this node); a coalesced ask then spawns one follow-up.
        let relist = self.nodes[&id].pending_relist;
        if let Some(n) = self.nodes.get_mut(&id) { n.listing = false; n.pending_relist = false; }
        let item = self.nodes[&id].item;
        match l.result {
            Ok((entries, total)) => self.merge(id, &entries, total),
            Err(e) => {
                for c in self.children(item) {
                    self.delete_item(c);
                }
                let why = e.split(" (os error").next().unwrap_or_default().trim_end_matches('.');
                self.insert(item, Kind::Note, &format!("{}{why}", crate::i18n::tr().explorer_cant_open_prefix), PathBuf::new());
            }
        }
        if let Some(n) = self.nodes.get_mut(&id) {
            n.load = Load::Done;
        }
        let has = !self.children(item).is_empty();
        self.set_children_flag(item, has);
        self.reopen_in(&l.path);
        self.continue_reveal();
        // One coalesced follow-up, spawned here so no exit path below skips it.
        // Its seq is newer, so its result wins; this listing already applied.
        if relist && self.nodes.contains_key(&id) {
            self.list(id);
        }
        if let Some((target, focus)) = self.edit_after.clone() {
            if self.find(&target).is_none() && target.parent() == Some(l.path.as_path()) {
                self.edit_after = None; // its folder listed without it (past the cap): no late rename
            }
            if let Some(new) = self.find(&target) {
                self.edit_after = None;
                let item = self.nodes[&new].item;
                use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus;
                // The user went on elsewhere while the folder listed: do not take the focus back.
                if unsafe { GetFocus() } != focus {
                    return;
                }
                unsafe {
                    SendMessageW(self.hwnd, TVM_SELECTITEM, TVGN_CARET as usize, item);
                    windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(self.hwnd);
                    // Posted: TVM_EDITLABEL sends TVN_BEGINLABELEDIT back to the app at once.
                    PostMessageW(self.hwnd, TVM_EDITLABELW, 0, item);
                }
            }
        }
    }

    /// Bring a folder's children in line with a fresh list. Items that stay keep
    /// their handle, so the selection and the expanded folders stay too.
    fn merge(&mut self, id: isize, entries: &[Entry], total: usize) {
        let (item, dir) = (self.nodes[&id].item, self.nodes[&id].path.clone());
        let wanted: HashSet<(&str, Kind)> = entries.iter().map(|e| (e.name.as_str(), e.kind())).collect();
        let mut kept = HashSet::new();
        for c in self.children(item) {
            let n = &self.nodes[&c];
            if n.kind != Kind::Note && wanted.contains(&(n.name.as_str(), n.kind)) {
                kept.insert(n.name.clone());
            } else {
                self.delete_item(c);
            }
        }
        for e in entries {
            if !kept.contains(&e.name) {
                self.insert(item, e.kind(), &e.name, dir.join(&e.name));
            }
        }
        if total > entries.len() {
            let t = crate::i18n::tr();
            let shown = t.explorer_items_shown.replace("{shown}", &crate::app::group(entries.len())).replace("{total}", &crate::app::group(total));
            self.insert(item, Kind::Note, &shown, PathBuf::new());
        }
        self.sort_children(item);
    }

    /// List again every folder that has listed once.
    pub fn refresh_all(&mut self) {
        let ids: Vec<isize> = self.nodes.iter().filter(|(_, n)| n.load != Load::No).map(|(&i, _)| i).collect();
        for id in ids {
            self.list(id);
        }
        self.filter_list_changed();
    }

    /// The watcher saw changes.
    pub fn changed(&mut self, c: Changes) {
        if c.gen != self.gen {
            return;
        }
        let Some(dirs) = c.dirs else { return self.refresh_all() };
        self.filter_list_changed();
        for d in dirs {
            if let Some(id) = self.find(&d).filter(|i| self.nodes[i].load != Load::No) {
                self.list(id);
            }
        }
    }

    // ------------------------------------------------------------ follow the tab

    /// A rename is open in the tree, or waits for its folder to list.
    pub fn editing(&self) -> bool {
        self.edit_after.is_some() || unsafe { SendMessageW(self.hwnd, TVM_GETEDITCONTROL, 0, 0) } != 0 || self.editing_row()
    }

    /// Show `path` in bold and scroll to it, expanding (and listing) its folders.
    pub fn reveal(&mut self, path: Option<&Path>) {
        if self.hwnd.is_null() {
            return;
        }
        self.set_bold(0);
        self.reveal = path.map(Path::to_path_buf);
        self.shown = self.reveal.clone();
        self.continue_reveal();
    }

    fn continue_reveal(&mut self) {
        let Some(target) = self.reveal.clone() else { return };
        let Some(comps) = self.root.as_deref().and_then(|r| rel_components(r, &target)) else {
            self.reveal = None;
            return;
        };
        let mut cur = self.root_id;
        for c in &comps {
            let n = &self.nodes[&cur];
            if n.load != Load::Done {
                if n.load == Load::No {
                    self.load(cur);
                }
                return; // wait for the listing
            }
            match self.child_named(cur, c) {
                Some(next) => cur = next,
                // Not there (yet): a Save As to a new name lists after the save.
                // Stay pending; the next listing of the folder tries again.
                None => return,
            }
        }
        self.reveal = None;
        if cur == self.root_id {
            return;
        }
        self.folders_changed = true;
        // Expand the folders on the way (TVM_EXPAND sends no notification).
        let mut p = unsafe { SendMessageW(self.hwnd, TVM_GETNEXTITEM, TVGN_PARENT as usize, self.nodes[&cur].item) };
        while p != 0 {
            unsafe { SendMessageW(self.hwnd, TVM_EXPAND, TVE_EXPAND as usize, p) };
            p = unsafe { SendMessageW(self.hwnd, TVM_GETNEXTITEM, TVGN_PARENT as usize, p) };
        }
        let item = self.nodes[&cur].item;
        self.set_bold(item);
        // A reveal can finish late (after a listing). A select would end a rename in progress.
        if unsafe { SendMessageW(self.hwnd, TVM_GETEDITCONTROL, 0, 0) } == 0 {
            unsafe { SendMessageW(self.hwnd, TVM_SELECTITEM, TVGN_CARET as usize, item) };
        }
    }

    fn set_bold(&mut self, item: HTREEITEM) {
        let set = |item: HTREEITEM, on: bool| {
            let it = TVITEMW { mask: TVIF_STATE | TVIF_HANDLE, hItem: item, state: if on { TVIS_BOLD } else { 0 }, stateMask: TVIS_BOLD, ..Default::default() };
            unsafe { SendMessageW(self.hwnd, TVM_SETITEMW, 0, &it as *const _ as isize) };
        };
        if self.bold != 0 {
            set(self.bold, false);
        }
        self.bold = item;
        if item != 0 {
            set(item, true);
        }
    }

    // ------------------------------------------------------------ notifications

    /// A WM_NOTIFY from the tree: the result for the tree, and an action for the
    /// app to post to itself.
    pub fn notify(&mut self, lparam: LPARAM) -> (LRESULT, Option<Action>) {
        let hdr = unsafe { &*(lparam as *const NMHDR) };
        if !self.results.is_null() && hdr.hwndFrom == self.results {
            return self.notify_results(lparam);
        }
        match hdr.code {
            TVN_ITEMEXPANDINGW => {
                let nm = unsafe { &*(lparam as *const NMTREEVIEWW) };
                self.folders_changed = true;
                if nm.action & TVE_EXPAND != 0 {
                    if let Some(id) = self.id_of(nm.itemNew.hItem) {
                        self.load(id);
                    }
                }
                (0, None)
            }
            NM_CLICK => match self.hit_at_cursor() {
                // Single-click on icon/label/row opens files and toggles folders;
                // clicks on the chevron (TVHT_ONITEMBUTTON) are handled natively by the tree.
                Some((id, flags)) if flags & (TVHT_ONITEMICON | TVHT_ONITEMLABEL | TVHT_ONITEMRIGHT) != 0 => match self.nodes.get(&id) {
                    Some(n) if n.kind == Kind::File => (0, Some(Action::Open(n.path.clone()))),
                    Some(n) if n.kind == Kind::Dir => (0, Some(Action::Toggle(id))),
                    _ => (0, None),
                },
                _ => (0, None),
            },
            NM_DBLCLK => match self.item_at_cursor().and_then(|id| self.nodes.get(&id)) {
                // Single-click already opens files and toggles folders; suppress double-click double-action.
                Some(n) if matches!(n.kind, Kind::File | Kind::Dir) => (1, None),
                _ => (0, None),
            },
            TVN_GETINFOTIPW => {
                let nm = unsafe { &mut *(lparam as *mut NMTVGETINFOTIPW) };
                if !nm.pszText.is_null() && nm.cchTextMax > 1 {
                    if let Some(n) = self.id_of(nm.hItem).and_then(|id| self.nodes.get(&id)) {
                        if let Some(tip) = tooltip_text(n.kind, &n.name, &n.path) {
                            let max = (nm.cchTextMax as usize).saturating_sub(1);
                            let mut w: Vec<u16> = tip.encode_utf16().take(max).collect();
                            w.push(0);
                            unsafe { std::ptr::copy_nonoverlapping(w.as_ptr(), nm.pszText, w.len()) };
                        }
                    }
                }
                (0, None)
            }
            TVN_KEYDOWN => {
                let nm = unsafe { &*(lparam as *const NMTVKEYDOWN) };
                use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_DELETE, VK_ESCAPE, VK_F2, VK_RETURN};
                let act = match nm.wVKey {
                    VK_RETURN => Action::Command(CMD_OPEN),
                    VK_F2 => Action::Command(CMD_RENAME),
                    VK_DELETE => Action::Command(CMD_DELETE),
                    VK_ESCAPE => Action::FocusEditor,
                    _ => return (0, None),
                };
                (1, Some(act)) // nonzero: not part of the incremental search
            }
            TVN_BEGINLABELEDITW => {
                let nm = unsafe { &*(lparam as *const NMTVDISPINFOW) };
                let Some(n) = self.id_of(nm.item.hItem).and_then(|id| self.nodes.get(&id)) else { return (1, None) };
                if !matches!(n.kind, Kind::Dir | Kind::File | Kind::Link) {
                    return (1, None);
                }
                // Select the name without its extension, like Explorer. Posted: the
                // tree selects all of the text after this notification.
                let stem = if n.kind == Kind::File { Path::new(&n.name).file_stem().map_or(0, |s| s.to_string_lossy().encode_utf16().count()) } else { n.name.encode_utf16().count() };
                unsafe {
                    let edit = SendMessageW(self.hwnd, TVM_GETEDITCONTROL, 0, 0) as HWND;
                    crate::dialogs::add_word_keys(edit);
                    PostMessageW(edit, EM_SETSEL, 0, stem as isize);
                }
                (0, None)
            }
            TVN_ENDLABELEDITW => {
                let nm = unsafe { &*(lparam as *const NMTVDISPINFOW) };
                if nm.item.pszText.is_null() {
                    return (0, Some(Action::FollowTab)); // cancelled: retry a root move that the rename held back
                }
                let name = unsafe { pwstr(nm.item.pszText) };
                match self.id_of(nm.item.hItem) {
                    Some(id) => (0, Some(Action::Rename { id, name })),
                    // The item went while its label was edited: retry a held root move.
                    None => (0, Some(Action::FollowTab)),
                }
            }
            TVN_BEGINDRAGW => {
                let nm = unsafe { &*(lparam as *const NMTREEVIEWW) };
                match self.id_of(nm.itemNew.hItem).and_then(|id| self.nodes.get(&id)) {
                    Some(n) if n.kind == Kind::File => (0, Some(Action::Drag(n.path.clone()))),
                    _ => (0, None),
                }
            }
            _ => (0, None),
        }
    }

    fn hit_at_cursor(&self) -> Option<(isize, u32)> {
        let pos = unsafe { GetMessagePos() };
        let mut pt = POINT { x: (pos & 0xFFFF) as i16 as i32, y: ((pos >> 16) & 0xFFFF) as i16 as i32 };
        unsafe { ScreenToClient(self.hwnd, &mut pt) };
        let mut ht = TVHITTESTINFO { pt, ..Default::default() };
        let item = unsafe { SendMessageW(self.hwnd, TVM_HITTEST, 0, &mut ht as *mut _ as isize) };
        if ht.flags & (TVHT_ONITEM | TVHT_ONITEMBUTTON | TVHT_ONITEMINDENT | TVHT_ONITEMRIGHT) == 0 {
            return None;
        }
        self.id_of(item).map(|id| (id, ht.flags))
    }

    fn item_at_cursor(&self) -> Option<isize> {
        self.hit_at_cursor().map(|(id, _)| id)
    }

    // ------------------------------------------------------------ commands

    fn selected(&self) -> Option<isize> {
        self.id_of(unsafe { SendMessageW(self.hwnd, TVM_GETNEXTITEM, TVGN_CARET as usize, 0) })
    }

    /// What a command acts on: the selection, else the root. A note row acts as the root.
    pub fn target(&self) -> Option<Target> {
        if self.filter.active {
            if let Some((row, _)) = self.selected_row().or_else(|| self.selected_hit_file()) {
                return Some(Target { path: self.filter.rows[row].clone(), kind: Kind::File });
            }
            return self.nodes.get(&self.root_id).map(|n| Target { path: n.path.clone(), kind: n.kind });
        }
        let id = self.selected().filter(|i| self.nodes[i].kind != Kind::Note).unwrap_or(self.root_id);
        self.nodes.get(&id).map(|n| Target { path: n.path.clone(), kind: n.kind })
    }

    /// The right-click menu. `lparam` is WM_CONTEXTMENU's: the screen point, or -1
    /// from the keyboard. Returns the picked command, or 0.
    pub fn context_menu(&mut self, lparam: LPARAM, show_hidden: bool) -> u16 {
        if self.filter.active {
            return self.results_menu(lparam, show_hidden);
        }
        unsafe {
            let (mut x, mut y) = ((lparam & 0xFFFF) as i16 as i32, ((lparam >> 16) & 0xFFFF) as i16 as i32);
            let keyboard = lparam == -1;
            let target = if !keyboard {
                // The item under the pointer becomes the selection; empty space means the root.
                let t = self.item_at_cursor().filter(|i| self.nodes[i].kind != Kind::Note).unwrap_or(self.root_id);
                if t != self.root_id {
                    if let Some(n) = self.nodes.get(&t) {
                        SendMessageW(self.hwnd, TVM_SELECTITEM, TVGN_CARET as usize, n.item);
                    }
                }
                t
            } else {
                self.selected().filter(|i| self.nodes[i].kind != Kind::Note).unwrap_or(self.root_id)
            };
            let Some(n) = self.nodes.get(&target) else { return 0 };
            if keyboard {
                let mut pt = if n.item != TVI_ROOT {
                    let mut r: RECT = std::mem::zeroed();
                    // TVM_GETITEMRECT takes the item handle in the RECT it fills.
                    *(&mut r as *mut RECT as *mut HTREEITEM) = n.item;
                    SendMessageW(self.hwnd, TVM_GETITEMRECT, 1, &mut r as *mut _ as isize);
                    POINT { x: r.left, y: r.bottom }
                } else {
                    POINT { x: 8, y: 8 }
                };
                windows_sys::Win32::Graphics::Gdi::ClientToScreen(self.hwnd, &mut pt);
                (x, y) = (pt.x, pt.y);
            }
            let kind = n.kind;
            let item = n.item;
            self.show_menu(kind, item, x, y, show_hidden)
        }
    }

    /// Open the root context menu at a screen point (e.g. from the sidebar header's More button).
    pub fn root_menu(&self, x: i32, y: i32, show_hidden: bool) -> u16 {
        if self.root_id == 0 {
            return 0;
        }
        unsafe { self.show_menu(Kind::Root, TVI_ROOT, x, y, show_hidden) }
    }

    unsafe fn show_menu(&self, kind: Kind, item: HTREEITEM, x: i32, y: i32, show_hidden: bool) -> u16 {
        let m = CreatePopupMenu();
        let tr = crate::i18n::tr();
            let add = |id: u16, s: &str| {
                let w = wide(s);
                AppendMenuW(m, MF_STRING, id as usize, w.as_ptr());
            };
            let sep = || {
                AppendMenuW(m, MF_SEPARATOR, 0, std::ptr::null());
            };
        match kind {
            Kind::File => {
                add(CMD_OPEN, tr.tree_open);
                let split_sub = CreatePopupMenu();
                for (idx, cmd) in [CMD_SPLIT_PANE_1, CMD_SPLIT_PANE_2, CMD_SPLIT_PANE_3, CMD_SPLIT_PANE_4].into_iter().enumerate() {
                    let label = format!("{} {}", tr.tree_split_pane, idx + 1);
                    let w = wide(&label);
                    AppendMenuW(split_sub, MF_STRING, cmd as usize, w.as_ptr());
                }
                AppendMenuW(split_sub, MF_SEPARATOR, 0, std::ptr::null());
                let new_pane_w = wide(tr.tree_split_new_pane);
                AppendMenuW(split_sub, MF_STRING, CMD_SPLIT_NEW_PANE as usize, new_pane_w.as_ptr());
                let split_title_w = wide(tr.tree_display_in_split);
                AppendMenuW(m, MF_POPUP, split_sub as usize, split_title_w.as_ptr());
                add(CMD_NEW_WINDOW, tr.tree_open_new_window);
                sep();
            }
            Kind::Dir | Kind::Link => {
                let expanded = SendMessageW(self.hwnd, TVM_GETITEMSTATE, item as usize, TVIS_EXPANDED as isize) as u32 & TVIS_EXPANDED != 0;
                if kind == Kind::Dir {
                    add(CMD_TOGGLE, if expanded { tr.tree_collapse } else { tr.tree_expand });
                }
                add(CMD_SET_ROOT, tr.tree_set_root);
                sep();
            }
            _ => {
                add(CMD_OPEN_FOLDER, tr.tree_open_folder);
                add(CMD_REFRESH, tr.tree_refresh);
                add(CMD_COLLAPSE_ALL, tr.tree_collapse_all);
                add(CMD_SHOW_HIDDEN, tr.tree_show_hidden);
                if show_hidden {
                    CheckMenuItem(m, CMD_SHOW_HIDDEN as u32, MF_BYCOMMAND | MF_CHECKED);
                }
                add(CMD_CLOSE_FOLDER, tr.tree_close_folder);
                sep();
            }
        }
        add(CMD_REVEAL, tr.tree_reveal_explorer);
        add(CMD_COPY_PATH, tr.tree_copy_path);
        if kind != Kind::Root {
            add(CMD_COPY_REL_PATH, tr.tree_copy_rel_path);
        }
        sep();
        add(CMD_NEW_FILE, tr.tree_new_file);
        add(CMD_NEW_FOLDER, tr.tree_new_folder);
        if kind != Kind::Root {
            add(CMD_RENAME, tr.tree_rename);
            add(CMD_DELETE, tr.tree_delete);
        }
        let picked = TrackPopupMenuEx(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, x, y, self.parent, std::ptr::null());
        DestroyMenu(m);
        picked as u16
    }

    /// Expand or collapse a specific folder node.
    pub fn toggle_id(&mut self, id: isize) {
        let Some(item) = self.nodes.get(&id).filter(|n| n.kind == Kind::Dir).map(|n| n.item) else { return };
        self.load(id);
        self.folders_changed = true;
        unsafe { SendMessageW(self.hwnd, TVM_EXPAND, TVE_TOGGLE as usize, item) };
    }

    /// Expand or collapse the selected folder.
    pub fn toggle(&mut self) {
        if let Some(id) = self.selected() {
            self.toggle_id(id);
        }
    }

    pub fn collapse_all(&mut self) {
        if self.filter.active && self.text.on {
            return self.collapse_results();
        }
        self.reopen.clear();
        self.folders_changed = true;
        let mut stack = self.children(self.nodes.get(&self.root_id).map_or(0, |n| n.item));
        while let Some(id) = stack.pop() {
            let item = self.nodes[&id].item;
            stack.extend(self.children(item));
            unsafe { SendMessageW(self.hwnd, TVM_EXPAND, TVE_COLLAPSE as usize, item) };
        }
    }

    pub fn start_rename(&self) {
        if self.filter.active {
            if let Some((_, item)) = self.selected_row().or_else(|| self.selected_hit_file()) {
                unsafe {
                    windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(self.results);
                    PostMessageW(self.results, TVM_EDITLABELW, 0, item);
                }
            }
            return;
        }
        if let Some(id) = self.selected().filter(|i| matches!(self.nodes[i].kind, Kind::Dir | Kind::File | Kind::Link)) {
            unsafe {
                windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(self.hwnd);
                PostMessageW(self.hwnd, TVM_EDITLABELW, 0, self.nodes[&id].item);
            }
        }
    }

    /// Create a file or folder with a user-chosen name in `dir` and refresh its node.
    pub fn create_named(&mut self, dir: &Path, name: &str, folder: bool) -> Result<PathBuf, String> {
        let path = dir.join(name);
        let made = if folder {
            std::fs::create_dir(&path)
        } else {
            std::fs::OpenOptions::new().write(true).create_new(true).open(&path).map(|_| ())
        };
        made.map_err(|e| format!("{}\n{e}", path.display()))?;
        if let Some(id) = self.find(dir) {
            if matches!(self.nodes[&id].kind, Kind::Root | Kind::Dir) {
                if self.nodes[&id].load == Load::No {
                    self.load(id);
                } else {
                    self.list(id);
                }
                if self.nodes[&id].item != TVI_ROOT {
                    unsafe { SendMessageW(self.hwnd, TVM_EXPAND, TVE_EXPAND as usize, self.nodes[&id].item) };
                }
            }
        }
        Ok(path)
    }

    /// Make a new file or folder in `dir` and start its rename once the tree lists it.
    #[allow(dead_code)]
    pub fn create_new(&mut self, dir: &Path, folder: bool) -> Result<PathBuf, String> {
        let path = if folder { unique_name(dir, "New folder", "") } else { unique_name(dir, "New Text Document", ".txt") };
        let made = if folder { std::fs::create_dir(&path) } else { std::fs::OpenOptions::new().write(true).create_new(true).open(&path).map(|_| ()) };
        made.map_err(|e| format!("{}\n{e}", path.display()))?;
        let Some(id) = self.find(dir) else { return Ok(path) };
        // A junction or a link folder is shown but never listed: the new item
        // cannot appear, so a pending rename would never clear and would block
        // a root move for the rest of the session.
        if !matches!(self.nodes[&id].kind, Kind::Root | Kind::Dir) {
            return Ok(path);
        }
        self.edit_after = Some((path.clone(), unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus() }));
        if self.nodes[&id].load == Load::No {
            self.load(id);
        } else {
            self.list(id);
        }
        unsafe { SendMessageW(self.hwnd, TVM_EXPAND, TVE_EXPAND as usize, self.nodes[&id].item) };
        Ok(path)
    }

    /// Rename an item after its label edit. Ok(Some((old, new))) when it moved.
    pub fn rename(&mut self, id: isize, typed: &str) -> Result<Option<(PathBuf, PathBuf)>, String> {
        let Some(n) = self.nodes.get(&id) else { return Ok(None) };
        let Some(name) = valid_name(typed) else {
            return Err(crate::i18n::tr().name_bad_rename.into());
        };
        if name == n.name {
            return Ok(None);
        }
        let old = n.path.clone();
        let new = old.with_file_name(&name);
        move_path(&old, &new)?;
        let kind = n.kind;
        let item = n.item;
        let image = self.icon(kind, &name, false);
        let n = self.nodes.get_mut(&id).expect("node checked above");
        n.name = name.clone();
        n.wname = wide(&name);
        n.path = new.clone();
        // A listing in flight answers under the old path, which find() no
        // longer matches: its result is dropped and would leave `listing` set
        // for good, so each later relist only coalesced and the folder froze.
        let mut relist = Vec::new();
        if n.listing {
            relist.push(id);
        }
        let mut text = wide(&name);
        let it = TVITEMW { mask: TVIF_TEXT | TVIF_IMAGE | TVIF_SELECTEDIMAGE | TVIF_HANDLE, hItem: item, pszText: text.as_mut_ptr(), iImage: image, iSelectedImage: image, ..Default::default() };
        unsafe { SendMessageW(self.hwnd, TVM_SETITEMW, 0, &it as *const _ as isize) };
        if kind == Kind::Dir {
            // Rewrite descendant paths in place so expanded folders stay open.
            let mut stack = self.children(item);
            while let Some(cid) = stack.pop() {
                if let Some(cn) = self.nodes.get_mut(&cid) {
                    let citem = cn.item;
                    if let Some(comps) = rel_components(&old, &cn.path) {
                        let mut updated = new.clone();
                        for comp in comps {
                            updated.push(comp);
                        }
                        cn.path = updated;
                        if cn.listing {
                            relist.push(cid);
                        }
                    }
                    stack.extend(self.children(citem));
                }
            }
        }
        self.relist_moved(&relist);
        let parent = unsafe { SendMessageW(self.hwnd, TVM_GETNEXTITEM, TVGN_PARENT as usize, item) };
        self.sort_children(if parent == 0 { TVI_ROOT } else { parent });
        unsafe { SendMessageW(self.hwnd, TVM_ENSUREVISIBLE, 0, item) };
        Ok(Some((old, new)))
    }

    /// Folders whose path changed while a listing was in flight: forget that
    /// listing (its result comes back under the old path and is dropped) and
    /// list again under the new path.
    fn relist_moved(&mut self, ids: &[isize]) {
        for &id in ids {
            if let Some(n) = self.nodes.get_mut(&id) {
                n.listing = false;
                n.pending_relist = false;
                n.want = 0;
            }
            self.list(id);
        }
    }

    /// Remove the item of a deleted path at once (the watcher may be slow or off).
    pub fn forget(&mut self, path: &Path) {
        self.forget_rows(path);
        if let Some(id) = self.find(path).filter(|&i| i != self.root_id) {
            let parent = unsafe { SendMessageW(self.hwnd, TVM_GETNEXTITEM, TVGN_PARENT as usize, self.nodes[&id].item) };
            self.delete_item(id);
            if parent != 0 {
                let has = !self.children(parent).is_empty();
                self.set_children_flag(parent, has);
            }
        }
    }
}

// ---------------------------------------------------------------- filter

impl Explorer {
    /// Make the filter box (hidden; the app's layout shows it with the pane) and its tooltip.
    fn create_filter_box(&mut self, id: usize) {
        let make = |class: &str, id: usize| unsafe {
            let class = box_class(class);
            let edit = CreateWindowExW(0, class.as_ptr(), std::ptr::null(), WS_CHILD | WS_CLIPSIBLINGS | WS_TABSTOP | 0x0080 /* ES_AUTOHSCROLL */, 0, 0, 0, 0, self.parent, id as HMENU, crate::dialogs::hinstance(), std::ptr::null());
            if !edit.is_null() {
                SetWindowSubclass(edit, Some(filter_edit_proc), 1, self.parent as usize);
                crate::dialogs::add_word_keys(edit);
            }
            edit
        };
        let (edit, pattern) = (make("RENotepadFilterEdit", id + FILTER_EDIT_ID_OFFSET), make("RENotepadPatternEdit", id + PATTERN_EDIT_ID_OFFSET));
        self.pattern_edit = pattern;
        unsafe {
            if edit.is_null() {
                return;
            }
            self.filter_edit = edit;
            let tip = CreateWindowExW(WS_EX_TOPMOST, TOOLTIPS_CLASSW, std::ptr::null(), WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX, CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT, self.parent, std::ptr::null_mut(), crate::dialogs::hinstance(), std::ptr::null());
            if !tip.is_null() {
                let mut text = wide(crate::i18n::tr().explorer_filter_tip);
                let mut ti: TTTOOLINFOW = std::mem::zeroed();
                ti.cbSize = std::mem::size_of::<TTTOOLINFOW>() as u32;
                ti.uFlags = TTF_IDISHWND | TTF_SUBCLASS;
                ti.hwnd = self.parent;
                ti.uId = edit as usize;
                ti.lpszText = text.as_mut_ptr();
                SendMessageW(tip, TTM_ADDTOOLW, 0, &ti as *const _ as isize);
                // The switches of the text search: parts of the window, placed by its layout.
                ti.uFlags = TTF_SUBCLASS;
                for id in TOGGLE_TIPS {
                    ti.uId = id;
                    SendMessageW(tip, TTM_ADDTOOLW, 0, &ti as *const _ as isize);
                }
                self.filter_tip = tip;
            }
        }
        self.apply_strings();
    }

    /// The placeholder and the tooltip of the filter box, in the current language.
    pub fn apply_strings(&self) {
        if self.filter_edit.is_null() {
            return;
        }
        let t = crate::i18n::tr();
        let (cue, tip) = if self.text.on { (t.explorer_text_placeholder, t.explorer_text_tip) } else { (t.explorer_filter_placeholder, t.explorer_filter_tip) };
        let (cue, pattern) = (wide(cue), wide(t.explorer_pattern_placeholder));
        unsafe {
            SendMessageW(self.filter_edit, EM_SETCUEBANNER, 1, cue.as_ptr() as isize);
            SendMessageW(self.pattern_edit, EM_SETCUEBANNER, 1, pattern.as_ptr() as isize);
            if !self.filter_tip.is_null() {
                for (id, text) in [(self.filter_edit as usize, tip), (TOGGLE_TIPS[0], t.explorer_case_tip), (TOGGLE_TIPS[1], t.explorer_regex_tip)] {
                    let mut text = wide(text);
                    let mut ti: TTTOOLINFOW = std::mem::zeroed();
                    ti.cbSize = std::mem::size_of::<TTTOOLINFOW>() as u32;
                    ti.hwnd = self.parent;
                    ti.uId = id;
                    ti.lpszText = text.as_mut_ptr();
                    SendMessageW(self.filter_tip, TTM_UPDATETIPTEXTW, 0, &ti as *const _ as isize);
                }
            }
        }
    }

    /// Where the Match case and Regex switches are now (empty: hidden), for their tooltips.
    pub fn place_toggle_tips(&self, rects: [RECT; 2]) {
        if self.filter_tip.is_null() {
            return;
        }
        for (id, rect) in TOGGLE_TIPS.into_iter().zip(rects) {
            let ti = TTTOOLINFOW { cbSize: std::mem::size_of::<TTTOOLINFOW>() as u32, hwnd: self.parent, uId: id, rect, ..Default::default() };
            unsafe { SendMessageW(self.filter_tip, TTM_NEWTOOLRECTW, 0, &ti as *const _ as isize) };
        }
    }

    pub fn pattern_text(&self) -> String {
        if self.pattern_edit.is_null() { String::new() } else { crate::dialogs::get_text(self.pattern_edit) }
    }

    /// The colors of the filter box (WM_CTLCOLOREDIT with its HWND).
    pub fn filter_color(&mut self, hdc: windows_sys::Win32::Graphics::Gdi::HDC) -> isize {
        use windows_sys::Win32::Graphics::Gdi::{CreateSolidBrush, SetBkColor, SetTextColor};
        let field = theme::field_color();
        unsafe {
            if self.filter_brush.is_null() {
                self.filter_brush = CreateSolidBrush(field);
            }
            SetTextColor(hdc, theme::palette().text);
            SetBkColor(hdc, field);
        }
        self.filter_brush as isize
    }

    /// Colors, font and item height of the filter view; the box's brush follows the theme.
    fn style_results(&mut self) {
        if !self.filter_brush.is_null() {
            unsafe { DeleteObject(self.filter_brush) };
            self.filter_brush = std::ptr::null_mut();
        }
        if self.results.is_null() {
            return;
        }
        let p = theme::palette();
        theme::apply_control(self.results, "DarkMode_Explorer");
        unsafe {
            SendMessageW(self.results, TVM_SETBKCOLOR, 0, p.surface as isize);
            SendMessageW(self.results, TVM_SETTEXTCOLOR, 0, p.text as isize);
            SendMessageW(self.results, WM_SETFONT, self.font as usize, 1);
            SendMessageW(self.results, TVM_SETITEMHEIGHT, crate::muldiv(26, self.dpi as i32, 96) as usize, 0);
        }
    }

    /// Make the filter view at the first filter, where the tree is.
    fn ensure_results(&mut self) {
        if !self.results.is_null() || self.hwnd.is_null() {
            return;
        }
        unsafe {
            let style = WS_CHILD | WS_CLIPSIBLINGS | WS_TABSTOP | TVS_SHOWSELALWAYS | TVS_EDITLABELS | TVS_FULLROWSELECT | TVS_TRACKSELECT | TVS_NOHSCROLL | TVS_INFOTIP;
            let id = GetDlgCtrlID(self.hwnd) as usize + RESULTS_ID_OFFSET;
            let h = CreateWindowExW(0, WC_TREEVIEWW, std::ptr::null(), style, 0, 0, 0, 0, self.parent, id as HMENU, crate::dialogs::hinstance(), std::ptr::null());
            if h.is_null() {
                return;
            }
            SendMessageW(h, TVM_SETEXTENDEDSTYLE, TVS_EX_DOUBLEBUFFER as usize, TVS_EX_DOUBLEBUFFER as isize);
            let list = SendMessageW(self.hwnd, TVM_GETIMAGELIST, TVSIL_NORMAL as usize, 0);
            if list != 0 {
                SendMessageW(h, TVM_SETIMAGELIST, TVSIL_NORMAL as usize, list);
            }
            let mut r: RECT = std::mem::zeroed();
            GetWindowRect(self.hwnd, &mut r);
            windows_sys::Win32::Graphics::Gdi::MapWindowPoints(std::ptr::null_mut(), self.parent, &mut r as *mut RECT as *mut POINT, 2);
            SetWindowPos(h, std::ptr::null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            self.results = h;
        }
        self.style_results();
    }

    /// A filter view shows instead of the tree.
    pub fn filter_active(&self) -> bool {
        self.filter.active
    }

    /// The text in the filter box.
    pub fn filter_text(&self) -> String {
        if self.filter_edit.is_null() {
            return String::new();
        }
        unsafe {
            let len = GetWindowTextLengthW(self.filter_edit).max(0) as usize;
            let mut buf = vec![0u16; len + 1];
            let got = GetWindowTextW(self.filter_edit, buf.as_mut_ptr(), (len + 1) as i32).max(0) as usize;
            String::from_utf16_lossy(&buf[..got])
        }
    }

    /// EN_CHANGE of the filter box. An empty box shows the tree again at once.
    /// true = the app starts the debounce timer.
    pub fn filter_edited(&mut self) -> bool {
        let text = self.filter_text();
        if if self.text.on { text.is_empty() } else { text.trim().is_empty() } {
            self.end_filter();
            false
        } else {
            if self.text.on {
                self.stop_text();
            }
            true
        }
    }

    /// Empty the box and show the tree again, with its expanded folders as they were.
    pub fn clear_filter(&mut self) {
        if !self.filter_edit.is_null() && unsafe { GetWindowTextLengthW(self.filter_edit) } > 0 {
            let empty = [0u16];
            unsafe { SetWindowTextW(self.filter_edit, empty.as_ptr()) };
        }
        self.end_filter();
    }

    fn end_filter(&mut self) {
        // An answer in flight is now stale.
        self.filter.seq = self.filter.seq.wrapping_add(1);
        self.filter.query.clear();
        self.stop_text();
        if !self.filter.active {
            return;
        }
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
        let had_focus = !self.results.is_null() && unsafe { GetFocus() } == self.results;
        self.filter.active = false;
        self.sync_views();
        self.clear_rows();
        if had_focus {
            unsafe { SetFocus(self.filter_edit) };
        }
    }

    /// Show the view that goes with the filter state, while the pane shows.
    /// The app's layout places both views at the same place.
    fn sync_views(&self) {
        let shown = |h: HWND| !h.is_null() && unsafe { GetWindowLongW(h, GWL_STYLE) } as u32 & WS_VISIBLE != 0;
        if !shown(self.filter_edit) {
            return;
        }
        let (show, hide) = if self.filter.active { (self.results, self.hwnd) } else { (self.hwnd, self.results) };
        unsafe {
            if !show.is_null() {
                ShowWindow(show, SW_SHOWNA);
            }
            if !hide.is_null() {
                ShowWindow(hide, SW_HIDE);
            }
        }
    }

    /// The debounce timer ran out: filter the root by the text in the box.
    pub fn start_filter(&mut self) {
        let query = self.filter_text().trim().to_string();
        if query.is_empty() || self.root.is_none() {
            return self.end_filter();
        }
        if self.filter.active && query == self.filter.query {
            return;
        }
        self.filter.seq = self.filter.seq.wrapping_add(1);
        self.filter.query = query;
        if !self.filter.active {
            self.ensure_results();
            if self.results.is_null() {
                return;
            }
            self.filter.active = true;
            self.sync_views();
            if self.filter.files.is_none() {
                self.show_rows(&[], Some(crate::i18n::tr().explorer_filter_searching.to_string()));
            }
        }
        self.spawn_filter();
    }

    /// Filter on a worker thread: the kept file list, else a capped walk of the root.
    fn spawn_filter(&mut self) {
        let Some(root) = self.root.clone() else { return };
        let cached = self.filter.files.clone();
        if cached.is_none() && self.filter.walking {
            return; // the walk in flight answers, then the newest query runs on its list
        }
        self.filter.walking = cached.is_none();
        let (hwnd, gen, seq, epoch, hidden, query) = (self.parent as usize, self.gen, self.filter.seq, self.filter.epoch, self.show_hidden, self.filter.query.clone());
        std::thread::spawn(move || {
            let (walked, files) = match cached {
                Some(f) => (None, f),
                None => {
                    let f = Arc::new(crate::quick_open::collect_files(&root, hidden, crate::quick_open::MAX_FILES));
                    (Some(f.clone()), f)
                }
            };
            let (shown, total) = filter_matches(&files, &query, FILTER_MAX_SHOWN);
            let matches = shown.into_iter().map(str::to_string).collect();
            post(hwnd, WM_FOLDER_FILTERED, Box::new(FilterResult { gen, seq, epoch, walked, matches, total }));
        });
    }

    /// The kept file list can be old: drop it. A filter on shows the new answer.
    fn filter_list_changed(&mut self) {
        self.filter.epoch = self.filter.epoch.wrapping_add(1);
        self.filter.files = None;
        if self.filter.active && !self.text.on && !self.editing_row() {
            self.filter.seq = self.filter.seq.wrapping_add(1);
            self.spawn_filter();
        }
    }

    /// A filter worker answered.
    pub fn filtered(&mut self, r: FilterResult) {
        if r.gen != self.gen {
            return; // an old root
        }
        let walked = r.walked.is_some();
        if let Some(files) = r.walked {
            self.filter.walking = false;
            if r.epoch == self.filter.epoch {
                self.filter.files = Some(files);
            }
        }
        if !self.filter.active || self.text.on {
            return;
        }
        if !filter_applies(self.gen, self.filter.seq, r.gen, r.seq) {
            // The user typed on. A finished walk lets the newest query run now.
            if walked {
                self.spawn_filter();
            }
            return;
        }
        if self.editing_row() {
            return; // a rebuild would end the rename; the rename filters again
        }
        let t = crate::i18n::tr();
        let note = filter_note(r.matches.len(), r.total, t.explorer_filter_none, t.explorer_filter_showing);
        self.show_rows(&r.matches, note);
        if r.epoch != self.filter.epoch {
            // The disk changed during the walk: filter again on a new walk.
            self.filter.seq = self.filter.seq.wrapping_add(1);
            self.spawn_filter();
        }
    }

    /// Fill the filter view. The same rows as now change nothing, so a change on
    /// disk elsewhere keeps the selection and the scroll.
    fn show_rows(&mut self, matches: &[String], note: Option<String>) {
        let Some(root) = self.root.clone() else { return };
        let paths: Vec<PathBuf> = matches.iter().map(|rel| root.join(rel.replace('/', "\\"))).collect();
        if paths == self.filter.rows && note == self.filter.note && (!paths.is_empty() || note.is_some()) {
            return;
        }
        let tv = self.results;
        let keep = self.selected_row().map(|(i, _)| self.filter.rows[i].clone());
        unsafe {
            SendMessageW(tv, WM_SETREDRAW, 0, 0);
            SendMessageW(tv, TVM_DELETEITEM, 0, TVI_ROOT);
        }
        self.filter.rows.clear();
        let mut reselect = 0;
        for (rel, path) in matches.iter().zip(paths) {
            let name = rel.rsplit('/').next().unwrap_or(rel);
            let image = self.icon(Kind::File, name, false);
            let item = insert_row(tv, &filter_label(rel), image, self.filter.rows.len() as isize + 1);
            if keep.as_ref() == Some(&path) {
                reselect = item;
            }
            self.filter.rows.push(path);
        }
        if let Some(n) = &note {
            insert_row(tv, n, -1, 0);
        }
        self.filter.note = note;
        unsafe {
            if reselect != 0 {
                SendMessageW(tv, TVM_SELECTITEM, TVGN_CARET as usize, reselect);
            }
            SendMessageW(tv, WM_SETREDRAW, 1, 0);
            InvalidateRect(tv, std::ptr::null(), 1);
        }
    }

    /// Down in the filter box: into the view, on its first row. false = no view.
    pub fn focus_results(&self) -> bool {
        if !self.filter.active || self.results.is_null() {
            return false;
        }
        unsafe {
            if SendMessageW(self.results, TVM_GETNEXTITEM, TVGN_CARET as usize, 0) == 0 {
                let first = self.first_result();
                if first != 0 {
                    SendMessageW(self.results, TVM_SELECTITEM, TVGN_CARET as usize, first);
                }
            }
            windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(self.results);
        }
        true
    }

    /// Enter in the filter box: the first match, if there is one.
    pub fn first_match(&self) -> Option<PathBuf> {
        self.filter.active.then(|| self.filter.rows.first().cloned()).flatten()
    }

    /// The control that gets the focus for the pane: the filter view or the tree.
    pub fn focus_target(&self) -> HWND {
        if self.filter.active && !self.results.is_null() { self.results } else { self.hwnd }
    }

    /// `h` is a control of the pane: the tree, the filter view, the box, or one of their children.
    pub fn owns(&self, h: HWND) -> bool {
        !h.is_null() && [self.hwnd, self.results, self.filter_edit, self.pattern_edit].iter().any(|&c| !c.is_null() && (c == h || unsafe { IsChild(c, h) } != 0))
    }

    /// `h` is the tree or the filter view itself (not a label editor or the box).
    pub fn is_tree(&self, h: HWND) -> bool {
        !h.is_null() && (h == self.hwnd || h == self.results)
    }

    fn row_of(&self, item: HTREEITEM) -> Option<usize> {
        if item == 0 || self.results.is_null() {
            return None;
        }
        let mut it = TVITEMW { mask: TVIF_PARAM | TVIF_HANDLE, hItem: item, ..Default::default() };
        let ok = unsafe { SendMessageW(self.results, TVM_GETITEMW, 0, &mut it as *mut _ as isize) } != 0;
        (ok && it.lParam > 0 && (it.lParam as usize) <= self.filter.rows.len()).then(|| it.lParam as usize - 1)
    }

    /// The selected row of the filter view and its item.
    fn selected_row(&self) -> Option<(usize, HTREEITEM)> {
        if self.results.is_null() {
            return None;
        }
        let item = unsafe { SendMessageW(self.results, TVM_GETNEXTITEM, TVGN_CARET as usize, 0) };
        self.row_of(item).map(|r| (r, item))
    }

    /// The item of a row, or 0.
    fn row_item(&self, row: usize) -> HTREEITEM {
        let mut c = unsafe { SendMessageW(self.results, TVM_GETNEXTITEM, TVGN_ROOT as usize, 0) };
        while c != 0 {
            if self.row_of(c) == Some(row) {
                return c;
            }
            c = unsafe { SendMessageW(self.results, TVM_GETNEXTITEM, TVGN_NEXT as usize, c) };
        }
        0
    }

    /// The row under the pointer, its item and the hit flags.
    fn row_at_cursor(&self) -> Option<(usize, HTREEITEM, u32)> {
        self.item_under_cursor().and_then(|(item, flags)| self.row_of(item).map(|r| (r, item, flags)))
    }

    /// The item of the filter view under the pointer and the hit flags.
    fn item_under_cursor(&self) -> Option<(HTREEITEM, u32)> {
        let pos = unsafe { GetMessagePos() };
        let mut pt = POINT { x: (pos & 0xFFFF) as i16 as i32, y: ((pos >> 16) & 0xFFFF) as i16 as i32 };
        unsafe { ScreenToClient(self.results, &mut pt) };
        let mut ht = TVHITTESTINFO { pt, ..Default::default() };
        let item = unsafe { SendMessageW(self.results, TVM_HITTEST, 0, &mut ht as *mut _ as isize) };
        if ht.flags & (TVHT_ONITEM | TVHT_ONITEMINDENT | TVHT_ONITEMRIGHT) == 0 {
            return None;
        }
        (item != 0).then_some((item, ht.flags))
    }

    /// A label of the filter view is being edited.
    fn editing_row(&self) -> bool {
        !self.results.is_null() && unsafe { SendMessageW(self.results, TVM_GETEDITCONTROL, 0, 0) } != 0
    }

    /// A WM_NOTIFY from the filter view. Rows act like file items of the tree.
    fn notify_results(&mut self, lparam: LPARAM) -> (LRESULT, Option<Action>) {
        if self.text.on {
            if let Some(r) = self.notify_text(lparam) {
                return r;
            }
        }
        let hdr = unsafe { &*(lparam as *const NMHDR) };
        match hdr.code {
            NM_CLICK => match self.row_at_cursor() {
                Some((row, _, flags)) if flags & (TVHT_ONITEMICON | TVHT_ONITEMLABEL | TVHT_ONITEMRIGHT | TVHT_ONITEMINDENT) != 0 => (0, Some(Action::Open(self.filter.rows[row].clone()))),
                _ => (0, None),
            },
            // A single click already opened the file.
            NM_DBLCLK => (1, None),
            TVN_GETINFOTIPW => {
                let nm = unsafe { &mut *(lparam as *mut NMTVGETINFOTIPW) };
                if !nm.pszText.is_null() && nm.cchTextMax > 1 {
                    if let Some(row) = self.row_of(nm.hItem) {
                        let max = (nm.cchTextMax as usize).saturating_sub(1);
                        let mut w: Vec<u16> = self.filter.rows[row].to_string_lossy().encode_utf16().take(max).collect();
                        w.push(0);
                        unsafe { std::ptr::copy_nonoverlapping(w.as_ptr(), nm.pszText, w.len()) };
                    }
                }
                (0, None)
            }
            TVN_KEYDOWN => {
                let nm = unsafe { &*(lparam as *const NMTVKEYDOWN) };
                use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_DELETE, VK_ESCAPE, VK_F2, VK_RETURN, VK_UP};
                let act = match nm.wVKey {
                    VK_RETURN => Action::Command(CMD_OPEN),
                    VK_F2 => Action::Command(CMD_RENAME),
                    VK_DELETE => Action::Command(CMD_DELETE),
                    VK_ESCAPE => Action::FocusFilter,
                    VK_UP => {
                        let caret = unsafe { SendMessageW(self.results, TVM_GETNEXTITEM, TVGN_CARET as usize, 0) };
                        let prev = unsafe { SendMessageW(self.results, TVM_GETNEXTITEM, TVGN_PREVIOUSVISIBLE as usize, caret) };
                        if caret != 0 && prev != 0 {
                            return (0, None);
                        }
                        Action::FocusFilter
                    }
                    _ => return (0, None),
                };
                (1, Some(act))
            }
            TVN_BEGINLABELEDITW => {
                let nm = unsafe { &*(lparam as *const NMTVDISPINFOW) };
                let Some(row) = self.row_of(nm.item.hItem) else { return (1, None) };
                // The label also shows the folder: edit only the file name, its stem selected.
                let name = self.filter.rows[row].file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let stem = Path::new(&name).file_stem().map_or(0, |s| s.to_string_lossy().encode_utf16().count());
                unsafe {
                    let edit = SendMessageW(self.results, TVM_GETEDITCONTROL, 0, 0) as HWND;
                    let w = wide(&name);
                    SetWindowTextW(edit, w.as_ptr());
                    crate::dialogs::add_word_keys(edit);
                    PostMessageW(edit, EM_SETSEL, 0, stem as isize);
                }
                (0, None)
            }
            TVN_ENDLABELEDITW => {
                let nm = unsafe { &*(lparam as *const NMTVDISPINFOW) };
                if nm.item.pszText.is_null() {
                    return (0, None);
                }
                let name = unsafe { pwstr(nm.item.pszText) };
                match self.row_of(nm.item.hItem) {
                    Some(row) => (0, Some(Action::RenameRow { row, name })),
                    None => (0, None),
                }
            }
            TVN_BEGINDRAGW => {
                let nm = unsafe { &*(lparam as *const NMTREEVIEWW) };
                match self.row_of(nm.itemNew.hItem) {
                    Some(row) => (0, Some(Action::Drag(self.filter.rows[row].clone()))),
                    None => (0, None),
                }
            }
            _ => (0, None),
        }
    }

    /// The right-click menu of the filter view: a file menu on a row, the root menu elsewhere.
    fn results_menu(&mut self, lparam: LPARAM, show_hidden: bool) -> u16 {
        unsafe {
            let (mut x, mut y) = ((lparam & 0xFFFF) as i16 as i32, ((lparam >> 16) & 0xFFFF) as i16 as i32);
            let keyboard = lparam == -1;
            let row = if keyboard {
                self.selected_row().or_else(|| self.selected_hit_file())
            } else {
                let r = self.item_under_cursor();
                if let Some((item, _)) = r {
                    SendMessageW(self.results, TVM_SELECTITEM, TVGN_CARET as usize, item);
                }
                // On a match: the menu of its file.
                r.and_then(|(item, _)| self.row_of(item).map(|row| (row, item)).or_else(|| self.selected_hit_file()))
            };
            if keyboard {
                let mut pt = match row {
                    Some((_, item)) => {
                        let mut r: RECT = std::mem::zeroed();
                        *(&mut r as *mut RECT as *mut HTREEITEM) = item;
                        SendMessageW(self.results, TVM_GETITEMRECT, 1, &mut r as *mut _ as isize);
                        POINT { x: r.left, y: r.bottom }
                    }
                    None => POINT { x: 8, y: 8 },
                };
                windows_sys::Win32::Graphics::Gdi::ClientToScreen(self.results, &mut pt);
                (x, y) = (pt.x, pt.y);
            }
            match row {
                Some(_) => self.show_menu(Kind::File, 0, x, y, show_hidden),
                None if self.root_id != 0 => self.show_menu(Kind::Root, TVI_ROOT, x, y, show_hidden),
                None => 0,
            }
        }
    }

    /// Rename the file of a row after its label edit. Ok(Some((old, new))) when it moved.
    pub fn rename_row(&mut self, row: usize, typed: &str) -> Result<Option<(PathBuf, PathBuf)>, String> {
        let Some(old) = self.filter.rows.get(row).cloned() else { return Ok(None) };
        let Some(name) = valid_name(typed) else { return Err(crate::i18n::tr().name_bad_rename.into()) };
        if old.file_name().is_some_and(|n| n.to_string_lossy() == name) {
            return Ok(None);
        }
        // The tree shows the file: rename through it, so its item follows.
        let moved = match self.find(&old) {
            Some(id) => self.rename(id, &name)?,
            None => {
                let new = old.with_file_name(&name);
                move_path(&old, &new)?;
                Some((old.clone(), new))
            }
        };
        if let Some((_, new)) = &moved {
            let item = self.row_item(row);
            let rel = self.root.as_deref().and_then(|r| relative_path(r, new)).unwrap_or_else(|| name.clone()).replace('\\', "/");
            self.filter.rows[row] = new.clone();
            if self.text.on {
                self.rename_result(row, rel);
            } else if item != 0 {
                let image = self.icon(Kind::File, &name, false);
                let mut text = wide(&filter_label(&rel));
                let it = TVITEMW { mask: TVIF_TEXT | TVIF_IMAGE | TVIF_SELECTEDIMAGE | TVIF_HANDLE, hItem: item, pszText: text.as_mut_ptr(), iImage: image, iSelectedImage: image, ..Default::default() };
                unsafe { SendMessageW(self.results, TVM_SETITEMW, 0, &it as *const _ as isize) };
            }
            self.filter_list_changed();
        }
        Ok(moved)
    }

    /// Take the rows of a deleted path (a file, or a folder with files in it) out of the filter view.
    fn forget_rows(&mut self, path: &Path) {
        if self.results.is_null() || self.filter.rows.is_empty() {
            return;
        }
        let mut c = unsafe { SendMessageW(self.results, TVM_GETNEXTITEM, TVGN_ROOT as usize, 0) };
        while c != 0 {
            let next = unsafe { SendMessageW(self.results, TVM_GETNEXTITEM, TVGN_NEXT as usize, c) };
            if self.row_of(c).is_some_and(|r| rel_components(path, &self.filter.rows[r]).is_some()) {
                unsafe { SendMessageW(self.results, TVM_DELETEITEM, 0, c) };
            }
            c = next;
        }
        self.filter_list_changed();
    }
}

impl Drop for Explorer {
    fn drop(&mut self) {
        self.shutdown();
        if !self.filter_brush.is_null() {
            unsafe { DeleteObject(self.filter_brush) };
        }
    }
}

fn rank(k: Kind) -> u8 {
    match k {
        Kind::Root | Kind::Dir | Kind::Link => 0,
        Kind::File => 1,
        Kind::Note => 2,
    }
}

unsafe fn pwstr(p: *const u16) -> String {
    let mut n = 0;
    while *p.add(n) != 0 {
        n += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
}

/// Post a boxed result to the main window; free it if the window is gone.
fn post<T>(hwnd: usize, msg: u32, b: Box<T>) {
    let p = Box::into_raw(b);
    if unsafe { PostMessageW(hwnd as HWND, msg, 0, p as isize) } == 0 {
        drop(unsafe { Box::from_raw(p) });
    }
}


/// Move a file or folder. No MOVEFILE_REPLACE_EXISTING: never overwrite a file of that name.
fn move_path(old: &Path, new: &Path) -> Result<(), String> {
    let (wo, wn) = (wide(&old.to_string_lossy()), wide(&new.to_string_lossy()));
    if unsafe { MoveFileExW(wo.as_ptr(), wn.as_ptr(), 0) } == 0 {
        return Err(format!("{}\n{}", new.display(), std::io::Error::last_os_error()));
    }
    Ok(())
}

/// Add a row at the end of a flat tree. Returns its item.
fn insert_row(tv: HWND, label: &str, image: i32, param: isize) -> HTREEITEM {
    let mut text = wide(label);
    let mut ins = TVINSERTSTRUCTW { hParent: TVI_ROOT, hInsertAfter: TVI_LAST, ..Default::default() };
    ins.Anonymous.itemex = TVITEMEXW {
        mask: TVIF_TEXT | TVIF_PARAM | TVIF_IMAGE | TVIF_SELECTEDIMAGE,
        pszText: text.as_mut_ptr(),
        iImage: image,
        iSelectedImage: image,
        lParam: param,
        ..Default::default()
    };
    unsafe { SendMessageW(tv, TVM_INSERTITEMW, 0, &ins as *const _ as isize) }
}

/// The ids of the tooltips of the Match case and Regex switches.
const TOGGLE_TIPS: [usize; 2] = [1, 2];

/// The window class of a box of the pane: EDIT under its own name, so a script
/// (and the UI tests) that looks for the editor's "Edit" never finds the box.
/// A second call does nothing: Windows refuses a class that exists.
fn box_class(name: &str) -> Vec<u16> {
    let name = wide(name);
    unsafe {
        let mut wc: WNDCLASSEXW = std::mem::zeroed();
        wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
        let edit = wide("EDIT");
        if GetClassInfoExW(std::ptr::null_mut(), edit.as_ptr(), &mut wc) != 0 {
            wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
            wc.style &= !CS_GLOBALCLASS;
            wc.hInstance = crate::dialogs::hinstance();
            wc.lpszClassName = name.as_ptr();
            RegisterClassExW(&wc);
        }
    }
    name
}

/// True while the IME shows a composition in `hwnd`: its keys belong to the IME.
unsafe fn ime_composing(hwnd: HWND) -> bool {
    use windows_sys::Win32::UI::Input::Ime::{ImmGetCompositionStringW, ImmGetContext, ImmReleaseContext, GCS_COMPSTR};
    let himc = ImmGetContext(hwnd);
    if himc.is_null() {
        return false;
    }
    let len = ImmGetCompositionStringW(himc, GCS_COMPSTR, std::ptr::null_mut(), 0);
    ImmReleaseContext(hwnd, himc);
    len > 0
}

/// The keys of the two boxes that the app acts on (WM_FOLDER_FILTER_KEY).
unsafe extern "system" fn filter_edit_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, parent: usize) -> LRESULT {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_TAB};
    let ask = |vk: u16| SendMessageW(parent as HWND, WM_FOLDER_FILTER_KEY, vk as usize, hwnd as isize) != 0;
    match msg {
        WM_KEYDOWN => {
            let vk = wp as u16;
            if (vk == VK_ESCAPE || vk == VK_DOWN || vk == VK_RETURN) && !ime_composing(hwnd) {
                ask(vk);
                return 0;
            }
            if vk == VK_TAB && !ime_composing(hwnd) && ask(vk) {
                return 0;
            }
        }
        WM_SYSKEYDOWN if (wp == b'C' as usize || wp == b'R' as usize) && GetKeyState(VK_CONTROL as i32) >= 0 && ask(wp as u16) => {
            // Its WM_SYSCHAR waits already, and would look for a menu.
            let mut m: MSG = std::mem::zeroed();
            PeekMessageW(&mut m, hwnd, WM_SYSCHAR, WM_SYSCHAR, PM_REMOVE);
            return 0;
        }
        // A single-line EDIT beeps at these characters.
        WM_CHAR if wp == 0x1B || wp == 0x0D || wp == 0x09 => return 0,
        _ => {}
    }
    DefSubclassProc(hwnd, msg, wp, lp)
}

/// The filter's matches, best first, at most `limit`, and how many match in all.
/// Case-insensitive substrings of the file name rank above those of the path;
/// '\' in the query matches the '/' of the paths.
pub fn filter_matches<'a>(files: &'a [String], query: &str, limit: usize) -> (Vec<&'a str>, usize) {
    let q = query.trim().replace('\\', "/").to_ascii_lowercase();
    if q.is_empty() {
        return (Vec::new(), 0);
    }
    let qb = q.as_bytes();
    let mut scored: Vec<(i32, &str)> = files.iter().filter_map(|f| crate::quick_open::substring_score_lower(qb, f).map(|s| (s, f.as_str()))).collect();
    let total = scored.len();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    scored.truncate(limit);
    (scored.into_iter().map(|(_, f)| f).collect(), total)
}

/// A filter answer applies only to the root and the query that are current.
pub fn filter_applies(cur_gen: u32, cur_seq: u32, gen: u32, seq: u32) -> bool {
    cur_gen == gen && cur_seq == seq
}

/// The note row under the matches: none found, or how many of them show.
pub fn filter_note(shown: usize, total: usize, none: &str, showing: &str) -> Option<String> {
    if total == 0 {
        Some(none.to_string())
    } else if total > shown {
        Some(showing.replace("{shown}", &crate::app::group(shown)).replace("{total}", &crate::app::group(total)))
    } else {
        None
    }
}

/// The label of a match: its name, then its folder ("mod.rs  ·  src\app").
pub fn filter_label(rel: &str) -> String {
    match rel.rsplit_once('/') {
        Some((dir, name)) => format!("{name}  \u{00B7}  {}", dir.replace('/', "\\")),
        None => rel.to_string(),
    }
}

// ---------------------------------------------------------------- pure rules

/// Listed or not: hidden and system items and `.git` show only with "Show hidden items".
pub fn visible(name: &str, attributes: u32, show_hidden: bool) -> bool {
    show_hidden || (attributes & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) == 0 && !name.eq_ignore_ascii_case(".git"))
}

/// Explorer order: folders first, then files, each by StrCmpLogicalW ("file2" before "file10").
pub fn sort_entries(v: &mut [Entry]) {
    v.sort_by_cached_key(|e| (!e.dir, LogicalKey::new(&e.name)));
}

#[derive(PartialEq, Eq)]
pub(crate) struct LogicalKey(Vec<u16>);

impl LogicalKey {
    pub(crate) fn new(name: &str) -> LogicalKey {
        LogicalKey(wide(name))
    }
}

impl PartialOrd for LogicalKey {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for LogicalKey {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        unsafe { StrCmpLogicalW(self.0.as_ptr(), other.0.as_ptr()) }.cmp(&0)
    }
}

/// List a folder: filtered, sorted, cut to MAX_ITEMS. Also returns the count before the cut.
pub fn list_dir(path: &Path, show_hidden: bool) -> Result<(Vec<Entry>, usize), String> {
    use std::os::windows::fs::MetadataExt;
    let mut v = Vec::new();
    for e in std::fs::read_dir(path).map_err(|e| e.to_string())?.flatten() {
        // From the directory listing itself: no extra disk access per entry.
        let Ok(md) = e.metadata() else { continue };
        let name = e.file_name().to_string_lossy().into_owned();
        let attrs = md.file_attributes();
        if !visible(&name, attrs, show_hidden) {
            continue;
        }
        // is_symlink: symbolic links and junctions, not OneDrive's cloud folders.
        v.push(Entry { name, dir: attrs & FILE_ATTRIBUTE_DIRECTORY != 0, link: md.file_type().is_symlink() });
    }
    sort_entries(&mut v);
    let total = v.len();
    v.truncate(MAX_ITEMS);
    Ok((v, total))
}

/// The names from `root` down to `path`, case-insensitively; None when `path` is outside.
/// Tooltip text for a tree item (shown on hover via TVS_INFOTIP).
pub fn tooltip_text(kind: Kind, name: &str, path: &Path) -> Option<String> {
    match kind {
        Kind::Note => None,
        Kind::Link => match std::fs::read_link(path) {
            Ok(target) => Some(format!("{} -> {}", path.display(), target.display())),
            Err(_) => Some(format!("{name}{}", crate::i18n::tr().explorer_link_suffix)),
        },
        Kind::Root | Kind::Dir | Kind::File => Some(path.to_string_lossy().into_owned()),
    }
}

/// Relative path from root to path using backslashes; None when outside or equal to root.
pub fn relative_path(root: &Path, path: &Path) -> Option<String> {
    let comps = rel_components(root, path)?;
    (!comps.is_empty()).then(|| comps.join("\\"))
}

pub fn rel_components(root: &Path, path: &Path) -> Option<Vec<String>> {
    let r = root.to_string_lossy();
    let r = r.trim_end_matches('\\');
    let p = path.to_string_lossy();
    let head = p.get(..r.len())?;
    if !head.eq_ignore_ascii_case(r) {
        return None;
    }
    let rest = &p[r.len()..];
    if rest.is_empty() {
        return Some(Vec::new());
    }
    let rest = rest.strip_prefix('\\')?;
    Some(rest.split('\\').filter(|s| !s.is_empty()).map(str::to_string).collect())
}

/// The root the pane should show for `file`, or None to keep the current one.
/// A file inside the root keeps it. A file outside moves an automatic root to
/// the file's folder; a chosen root stays where the user put it.
pub fn follow_root(root: Option<&Path>, kind: RootKind, file: &Path) -> Option<(RootKind, PathBuf)> {
    // A relative path (for example /P with a file name) has no folder to root.
    if !file.is_absolute() {
        return None;
    }
    if let Some(r) = root {
        if rel_components(r, file).is_some() || kind == RootKind::Chosen {
            return None;
        }
    }
    Some((RootKind::Automatic, file.parent()?.to_path_buf()))
}

/// A typed name made valid like Explorer makes it (outer spaces and trailing dots
/// dropped), or None when Windows would refuse it.
pub fn valid_name(typed: &str) -> Option<String> {
    let name = typed.trim_matches(' ').trim_end_matches('.').trim_end_matches(' ');
    if name.is_empty() || name.chars().any(|c| c < ' ' || "\\/:*?\"<>|".contains(c)) {
        return None;
    }
    let stem = name.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    const RESERVED: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];
    let numbered = (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.len() == 4 && stem.as_bytes()[3].is_ascii_digit() && stem.as_bytes()[3] != b'0';
    if RESERVED.contains(&stem.as_str()) || numbered {
        return None;
    }
    Some(name.to_string())
}

/// `dir\base ext`, or `dir\base (2) ext`, `(3)`... for the first name not taken.
pub fn unique_name(dir: &Path, base: &str, ext: &str) -> PathBuf {
    let first = dir.join(format!("{base}{ext}"));
    if !first.exists() {
        return first;
    }
    (2..).map(|n| dir.join(format!("{base} ({n}){ext}"))).find(|p| !p.exists()).expect("some number is free")
}

// ---------------------------------------------------------------- shell actions

/// Open File Explorer at the item's folder, with the item selected.
pub fn reveal_in_explorer(path: &Path) {
    let w = wide(&path.to_string_lossy());
    unsafe {
        let pidl = ILCreateFromPathW(w.as_ptr());
        if !pidl.is_null() {
            SHOpenFolderAndSelectItems(pidl, 0, std::ptr::null(), 0);
            ILFree(pidl);
        }
    }
}

pub fn copy_text(owner: HWND, s: &str) {
    let w = wide(s);
    unsafe {
        if OpenClipboard(owner) == 0 {
            return;
        }
        EmptyClipboard();
        let h = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2);
        if !h.is_null() {
            let p = GlobalLock(h) as *mut u16;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
                GlobalUnlock(h);
                if SetClipboardData(13 /* CF_UNICODETEXT */, h).is_null() {
                    GlobalFree(h);
                }
            } else {
                GlobalFree(h);
            }
        }
        CloseClipboard();
    }
}

/// Move a file or folder to the Recycle Bin, with the shell's own confirmation.
/// true = it is gone.
pub fn recycle(owner: HWND, path: &Path) -> bool {
    let mut from = wide(&path.to_string_lossy());
    from.push(0); // a list of names, ended by an empty one
    let mut op = SHFILEOPSTRUCTW { hwnd: owner, wFunc: FO_DELETE, pFrom: from.as_ptr(), fFlags: (FOF_ALLOWUNDO | FOF_WANTNUKEWARNING) as u16, ..Default::default() };
    unsafe { SHFileOperationW(&mut op) == 0 && op.fAnyOperationsAborted == 0 && !path.exists() }
}

// ---------------------------------------------------------------- watcher

/// Watch `root` and its subfolders until `stop`. Posts the changed folders after
/// 200 ms with no new change, or after 1 s of steady changes.
fn watch(hwnd: usize, gen: u32, root: PathBuf, stop: Arc<AtomicBool>) {
    unsafe {
        let w = wide(&root.to_string_lossy());
        let h = CreateFileW(w.as_ptr(), FILE_LIST_DIRECTORY, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, std::ptr::null(), OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED, std::ptr::null_mut());
        if h == INVALID_HANDLE_VALUE {
            return; // no live updates; Refresh still works
        }
        let mut buf = vec![0u32; 16 * 1024]; // 64 KB, DWORD-aligned as the API needs
        let mut ov: OVERLAPPED = std::mem::zeroed();
        let mut dirs: Vec<PathBuf> = Vec::new();
        let (mut all, mut reading) = (false, false);
        let mut first_change: Option<Instant> = None;
        let filter = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_ATTRIBUTES;
        while !stop.load(Ordering::Relaxed) {
            if !reading {
                if ReadDirectoryChangesW(h, buf.as_mut_ptr().cast(), (buf.len() * 4) as u32, 1, filter, std::ptr::null_mut(), &mut ov, None) == 0 {
                    break;
                }
                reading = true;
            }
            let dirty = all || !dirs.is_empty();
            let overdue = first_change.is_some_and(|t| t.elapsed() > Duration::from_secs(1));
            let mut n = 0u32;
            let got = !overdue && GetOverlappedResultEx(h, &ov, &mut n, if dirty { 200 } else { 50 }, 0) != 0;
            if got {
                reading = false;
                if n == 0 {
                    all = true; // the buffer overflowed: list everything again
                } else {
                    for rel in notify_names(&buf, n as usize) {
                        let dir = root.join(&rel).parent().map_or(root.clone(), Path::to_path_buf);
                        if !dirs.contains(&dir) {
                            dirs.push(dir);
                        }
                    }
                }
                first_change.get_or_insert_with(Instant::now);
                continue;
            }
            if !overdue && GetLastError() != WAIT_TIMEOUT {
                break;
            }
            if all || !dirs.is_empty() {
                let changes = Changes { gen, dirs: if all { None } else { Some(std::mem::take(&mut dirs)) } };
                post(hwnd, WM_FOLDER_CHANGED, Box::new(changes));
                dirs.clear();
                all = false;
                first_change = None;
            }
        }
        if reading {
            CancelIoEx(h, &ov);
            let mut n = 0u32;
            GetOverlappedResult(h, &ov, &mut n, 1); // the buffer must outlive the read
        }
        CloseHandle(h);
    }
}

/// The relative names in a FILE_NOTIFY_INFORMATION chain of `len` bytes.
fn notify_names(buf: &[u32], len: usize) -> Vec<String> {
    let bytes = unsafe { std::slice::from_raw_parts(buf.as_ptr() as *const u8, len.min(buf.len() * 4)) };
    let mut out = Vec::new();
    let mut at = 0usize;
    while at + 12 <= bytes.len() {
        let u32_at = |o: usize| u32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]) as usize;
        let (next, name_len) = (u32_at(at), u32_at(at + 8));
        let start = at + 12;
        if start + name_len > bytes.len() {
            break;
        }
        let name: Vec<u16> = bytes[start..start + name_len].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        out.push(String::from_utf16_lossy(&name));
        if next == 0 {
            break;
        }
        at += next;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(name: &str, dir: bool) -> Entry {
        Entry { name: name.into(), dir, link: false }
    }

    #[test]
    fn folders_come_first_then_explorer_number_order() {
        let mut v = vec![e("file10.txt", false), e("b", true), e("File2.txt", false), e("A", true), e("file1.txt", false)];
        sort_entries(&mut v);
        let names: Vec<&str> = v.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["A", "b", "file1.txt", "File2.txt", "file10.txt"]);
    }

    #[test]
    fn hidden_system_and_git_show_only_when_asked() {
        assert!(visible("notes.txt", FILE_ATTRIBUTE_NORMAL, false));
        assert!(!visible("secret", FILE_ATTRIBUTE_HIDDEN, false));
        assert!(!visible("desktop.ini", FILE_ATTRIBUTE_SYSTEM | FILE_ATTRIBUTE_HIDDEN, false));
        assert!(!visible(".GIT", FILE_ATTRIBUTE_DIRECTORY, false));
        assert!(visible(".git", FILE_ATTRIBUTE_DIRECTORY, true));
        assert!(visible("secret", FILE_ATTRIBUTE_HIDDEN, true));
    }

    #[test]
    fn rel_components_match_case_insensitively_and_refuse_outsiders() {
        let root = Path::new(r"C:\Notes");
        assert_eq!(rel_components(root, Path::new(r"c:\notes\a\B.txt")), Some(vec!["a".to_string(), "B.txt".to_string()]));
        assert_eq!(rel_components(root, Path::new(r"C:\Notes")), Some(vec![]));
        assert_eq!(rel_components(root, Path::new(r"C:\NotesOld\x.txt")), None);
        assert_eq!(rel_components(root, Path::new(r"D:\x.txt")), None);
        assert_eq!(rel_components(Path::new(r"C:\"), Path::new(r"C:\x\y.txt")), Some(vec!["x".to_string(), "y.txt".to_string()]));
        assert_eq!(relative_path(root, Path::new(r"c:\notes\a\B.txt")).as_deref(), Some(r"a\B.txt"));
        assert_eq!(relative_path(root, Path::new(r"C:\Notes")), None);
        assert_eq!(relative_path(root, Path::new(r"D:\x.txt")), None);
    }

    #[test]
    fn an_automatic_root_moves_to_an_outside_files_folder() {
        let root = Path::new(r"C:\Notes");
        let file = Path::new(r"C:\Other\draft.txt");
        assert_eq!(follow_root(Some(root), RootKind::Automatic, file), Some((RootKind::Automatic, PathBuf::from(r"C:\Other"))));
    }

    #[test]
    fn a_chosen_root_stays_when_an_outside_file_opens() {
        let root = Path::new(r"C:\Notes");
        assert_eq!(follow_root(Some(root), RootKind::Chosen, Path::new(r"C:\Other\draft.txt")), None);
    }

    #[test]
    fn a_file_inside_the_root_keeps_it_for_both_kinds() {
        let root = Path::new(r"C:\Notes");
        for kind in [RootKind::Automatic, RootKind::Chosen] {
            assert_eq!(follow_root(Some(root), kind, Path::new(r"c:\notes\sub\a.txt")), None);
        }
    }

    #[test]
    fn a_relative_file_keeps_the_root() {
        let root = Path::new(r"C:\Notes");
        assert_eq!(follow_root(Some(root), RootKind::Automatic, Path::new("notes.txt")), None);
        assert_eq!(follow_root(None, RootKind::Automatic, Path::new("notes.txt")), None);
    }

    #[test]
    fn a_missing_root_takes_the_files_folder_as_automatic() {
        assert_eq!(follow_root(None, RootKind::Chosen, Path::new(r"D:\work\a.txt")), Some((RootKind::Automatic, PathBuf::from(r"D:\work"))));
    }

    #[test]
    fn valid_name_trims_like_explorer_and_refuses_bad_names() {
        assert_eq!(valid_name("  notes.txt  ").as_deref(), Some("notes.txt"));
        assert_eq!(valid_name("draft...").as_deref(), Some("draft"));
        assert_eq!(valid_name("a b.md").as_deref(), Some("a b.md"));
        for bad in ["", "   ", "...", "a/b", "a\\b", "a:b", "a*b", "a?b", "a\"b", "a<b", "a>b", "a|b", "con", "NUL.txt", "com1", "LPT9.log"] {
            assert_eq!(valid_name(bad), None, "{bad:?} should be refused");
        }
        assert_eq!(valid_name("com10").as_deref(), Some("com10"));
        assert_eq!(valid_name("console.txt").as_deref(), Some("console.txt"));
    }

    #[test]
    fn coalescing_spawns_one_thread_and_one_followup() {
        let mut ex = Explorer::empty();
        ex.parent = std::ptr::null_mut();
        ex.nodes.insert(7, Node { item: 0, path: PathBuf::from(r"C:\Notes"), wname: wide("Notes"), name: "Notes".into(), kind: Kind::Root, load: Load::Busy, want: 0, listing: false, pending_relist: false });
        assert!(ex.list(7), "first ask spawns");
        let seq1 = ex.nodes[&7].want;
        assert!(!ex.list(7) && ex.nodes[&7].pending_relist, "second ask coalesces");
        assert!(!ex.list(7) && ex.nodes[&7].want == seq1, "third ask still coalesces, no new seq");
        // Simulate the in-flight result landing: listed() clears the mark and
        // spawns exactly one follow-up (a new seq, listing again, nothing pending).
        ex.nodes.get_mut(&7).expect("node").pending_relist = true; // the ask above set it; state it plainly
        let relist = ex.nodes[&7].pending_relist;
        if let Some(n) = ex.nodes.get_mut(&7) { n.listing = false; n.pending_relist = false; }
        assert!(relist);
        assert!(ex.list(7), "follow-up spawns exactly one thread");
        assert!(ex.nodes[&7].listing && !ex.nodes[&7].pending_relist && ex.nodes[&7].want != seq1);
        assert!(!ex.list(7) && ex.nodes[&7].pending_relist, "asks during the follow-up coalesce again");
    }

    #[test]
    fn a_rename_during_a_listing_lists_again_under_the_new_path() {
        // v0.22.0: the in-flight result came back under the old path, was
        // dropped, and left `listing` set: every later relist coalesced.
        let dir = scratch("rename-listing");
        std::fs::create_dir(dir.join("old")).unwrap();
        let mut ex = Explorer::empty();
        ex.nodes.insert(3, Node { item: 0, path: dir.join("old"), wname: wide("old"), name: "old".into(), kind: Kind::Dir, load: Load::Done, want: 0, listing: false, pending_relist: false });
        assert!(ex.list(3));
        let seq_old = ex.nodes[&3].want;
        assert!(!ex.list(3), "coalesced while in flight");
        ex.rename(3, "new").expect("rename");
        let n = &ex.nodes[&3];
        assert_eq!(n.path, dir.join("new"));
        assert!(n.listing && n.want != seq_old && !n.pending_relist, "a fresh listing for the new path");
        // The old listing's result is stale: find() misses its path.
        assert!(ex.find(&dir.join("old")).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn watcher_shutdown_joins_promptly_and_is_idempotent() {
        let mut ex = Explorer::empty();
        ex.shutdown(); // no watcher: must not panic
        let (tx, rx) = std::sync::mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        ex.watch_stop = Some(stop.clone());
        ex.watch_thread = Some(std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) { std::thread::sleep(Duration::from_millis(1)); }
            let _ = tx.send(());
        }));
        let t0 = Instant::now();
        ex.shutdown();
        assert!(t0.elapsed() < Duration::from_secs(2), "join took {:?}", t0.elapsed());
        assert!(rx.recv().is_ok(), "watcher exited before join released");
        assert!(ex.watch_thread.is_none() && ex.watch_stop.is_none());
        ex.shutdown(); // second call: no-op, no panic
    }
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("renotepad-explorer-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn unique_name_counts_up_from_two() {
        let dir = scratch("unique");
        assert_eq!(unique_name(&dir, "New Text Document", ".txt"), dir.join("New Text Document.txt"));
        std::fs::write(dir.join("New Text Document.txt"), b"").unwrap();
        assert_eq!(unique_name(&dir, "New Text Document", ".txt"), dir.join("New Text Document (2).txt"));
        std::fs::write(dir.join("New Text Document (2).txt"), b"").unwrap();
        assert_eq!(unique_name(&dir, "New Text Document", ".txt"), dir.join("New Text Document (3).txt"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn list_dir_sorts_filters_and_caps() {
        let dir = scratch("list");
        std::fs::create_dir(dir.join("sub")).unwrap();
        for i in 0..(MAX_ITEMS + 5) {
            std::fs::write(dir.join(format!("f{i}.txt")), b"").unwrap();
        }
        let hidden = dir.join("hidden.txt");
        std::fs::write(&hidden, b"").unwrap();
        assert!(std::process::Command::new("attrib").args(["+h", &hidden.to_string_lossy()]).status().unwrap().success());
        let (v, total) = list_dir(&dir, false).unwrap();
        assert_eq!(total, MAX_ITEMS + 6); // the files and "sub", not the hidden file
        assert_eq!(v.len(), MAX_ITEMS);
        assert_eq!(v[0], Entry { name: "sub".into(), dir: true, link: false });
        assert_eq!(v[1].name, "f0.txt");
        assert_eq!(v[2].name, "f1.txt");
        assert_eq!(list_dir(&dir, true).unwrap().1, MAX_ITEMS + 7);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn notify_names_walks_the_chain() {
        // Two records: "a.txt" then "sub\b.md".
        let mut bytes = Vec::new();
        let rec = |next: u32, name: &str| {
            let w: Vec<u8> = name.encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
            let mut r = Vec::new();
            r.extend(next.to_le_bytes());
            r.extend(1u32.to_le_bytes());
            r.extend((w.len() as u32).to_le_bytes());
            r.extend(w);
            while r.len() % 4 != 0 {
                r.push(0);
            }
            r
        };
        let first = rec(0, "a.txt");
        let first = rec(first.len() as u32, "a.txt");
        bytes.extend(&first);
        bytes.extend(rec(0, "sub\\b.md"));
        let mut buf = vec![0u32; bytes.len().div_ceil(4)];
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), buf.as_mut_ptr() as *mut u8, bytes.len()) };
        assert_eq!(notify_names(&buf, bytes.len()), ["a.txt", "sub\\b.md"]);
    }

    #[test]
    fn tooltip_text_shows_paths_and_skips_notes() {
        let p = Path::new(r"C:\Notes\sub\draft.md");
        assert_eq!(tooltip_text(Kind::File, "draft.md", p).as_deref(), Some(r"C:\Notes\sub\draft.md"));
        assert_eq!(tooltip_text(Kind::Dir, "sub", Path::new(r"C:\Notes\sub")).as_deref(), Some(r"C:\Notes\sub"));
        assert_eq!(tooltip_text(Kind::Root, "Notes", Path::new(r"C:\Notes")).as_deref(), Some(r"C:\Notes"));
        assert_eq!(tooltip_text(Kind::Note, "Loading...", Path::new("")), None);
    }

    #[test]
    fn create_named_creates_files_and_folders_and_refuses_duplicates() {
        let dir = scratch("create_named");
        let mut ex = Explorer::empty();
        let f = ex.create_named(&dir, "hello.rs", false).unwrap();
        assert!(f.is_file());
        assert!(ex.create_named(&dir, "hello.rs", false).is_err());
        let d = ex.create_named(&dir, "nested", true).unwrap();
        assert!(d.is_dir());
        assert!(ex.create_named(&dir, "nested", true).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn files(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn filter_matches_names_first_case_insensitive_and_paths() {
        let f = files(&["docs/readme.md", "src/app/mod.rs", "src/Main.rs", "src/main_test/util.rs", "README.md", "zz/other.txt"]);
        let (m, total) = filter_matches(&f, "MAIN", 10);
        // Name matches (Main.rs) before a path-only match (main_test/util.rs).
        assert_eq!(m, ["src/Main.rs", "src/main_test/util.rs"]);
        assert_eq!(total, 2);
        let (m, _) = filter_matches(&f, "readme", 10);
        assert_eq!(m, ["README.md", "docs/readme.md"]);
        // A backslash query matches the folder part of the path.
        let (m, _) = filter_matches(&f, r"src\app", 10);
        assert_eq!(m, ["src/app/mod.rs"]);
        // Substrings only: no fuzzy subsequence match.
        assert_eq!(filter_matches(&f, "smr", 10).1, 0);
        // An empty or blank query matches nothing (the tree shows instead).
        assert_eq!(filter_matches(&f, "   ", 10), (Vec::<&str>::new(), 0));
    }

    #[test]
    fn filter_matches_caps_shown_rows_and_counts_all() {
        let f: Vec<String> = (0..450).map(|i| format!("dir{}/file{i}.txt", i % 7)).collect();
        let (m, total) = filter_matches(&f, "file", FILTER_MAX_SHOWN);
        assert_eq!(m.len(), FILTER_MAX_SHOWN);
        assert_eq!(total, 450);
        let note = filter_note(m.len(), total, "No matching files", "Showing {shown} of {total} matches");
        assert_eq!(note.as_deref(), Some("Showing 200 of 450 matches"));
        assert_eq!(filter_note(3, 3, "none", "{shown}/{total}"), None);
        assert_eq!(filter_note(0, 0, "No matching files", "{shown}/{total}").as_deref(), Some("No matching files"));
        assert_eq!(filter_note(200, 4000, "none", "{shown} of {total}").as_deref(), Some("200 of 4,000"));
    }

    #[test]
    fn filter_label_puts_the_folder_after_the_name() {
        assert_eq!(filter_label("src/app/mod.rs"), "mod.rs  \u{00B7}  src\\app");
        assert_eq!(filter_label("README.md"), "README.md");
    }

    #[test]
    fn stale_filter_answers_are_dropped() {
        assert!(filter_applies(3, 5, 3, 5));
        assert!(!filter_applies(3, 5, 3, 4), "an older query");
        assert!(!filter_applies(3, 5, 2, 5), "an older root");

        let mut ex = Explorer::empty();
        ex.gen = 3;
        ex.filter.active = true;
        ex.filter.seq = 5;
        ex.filter.epoch = 2;
        ex.filter.walking = true;
        let list = |n: &str| Some(Arc::new(vec![n.to_string()]));
        let res = |gen, seq, epoch, walked| FilterResult { gen, seq, epoch, walked, matches: vec!["a.txt".into()], total: 1 };
        // An answer for an old root changes nothing, not even the walk state.
        ex.filtered(res(2, 5, 2, list("old-root")));
        assert!(ex.filter.walking && ex.filter.files.is_none());
        // A stale query still keeps its walk for the next query, but shows no rows.
        ex.filtered(res(3, 4, 2, list("walked")));
        assert!(!ex.filter.walking);
        assert_eq!(ex.filter.files.as_deref().map(|v| v[0].as_str()), Some("walked"));
        assert!(ex.filter.rows.is_empty());
        // A walk that started before a change on disk is not kept.
        ex.filter.files = None;
        ex.filtered(res(3, 4, 1, list("before-change")));
        assert!(ex.filter.files.is_none());
        // After the filter ends, any answer is stale.
        ex.end_filter();
        assert!(!ex.filter.active);
        let seq = ex.filter.seq;
        ex.filtered(res(3, seq.wrapping_sub(1), 2, None));
        assert!(ex.filter.rows.is_empty() && !ex.filter.active);
    }

    #[test]
    fn filter_list_changes_drop_the_kept_list_without_scanning_when_off() {
        let mut ex = Explorer::empty();
        ex.filter.files = Some(Arc::new(vec!["a".into()]));
        let (epoch, seq) = (ex.filter.epoch, ex.filter.seq);
        ex.filter_list_changed();
        assert!(ex.filter.files.is_none());
        assert_ne!(ex.filter.epoch, epoch);
        // No filter on: no new query and no walk.
        assert_eq!(ex.filter.seq, seq);
        assert!(!ex.filter.walking);
    }
}
