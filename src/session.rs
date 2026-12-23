//! Lightweight session restore and autosave for open tabs and unsaved buffers.
//! Stores a compact manifest (`session.dat`) and per-tab UTF-8 buffer snapshots
//! (`tab_<id>.utf8`) under `%LOCALAPPDATA%\RENotepad\session\` (or an isolated
//! folder when running under `RENOTEPAD_KEY`).
//!
//! Multi-window isolation: each process writes only inside its own
//! `session/p{pid}/` subdirectory, so one window's save/prune/clear can never
//! delete or overwrite another window's recovery buffers. On startup a window
//! adopts (copies into its own subdir, then removes) the sessions of dead
//! sibling processes and the legacy flat `session/session.dat`, but never a
//! live sibling's session.

use crate::encoding::Encoding;
use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Storage::FileSystem::{ReplaceFileW, REPLACEFILE_IGNORE_MERGE_ERRORS};

const HEADER: &str = "RENOTEPAD_SESSION_V1";
const MANIFEST_FILE: &str = "session.dat";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionTab {
    pub id: u64,
    pub path: Option<String>,
    pub modified: bool,
    pub encoding: Encoding,
    pub caret: usize,
    pub sel_end: usize,
    pub first_visible_line: usize,
    pub buffer_file: Option<String>,
    /// The file as the tab last loaded or saved it (time, length): a restored
    /// draft asks before Save when another program changed the file since.
    pub stamp: Option<(SystemTime, u64)>,
    pub view: TabState,
}

/// How a tab shows its text. Columns that an older version does not write or read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TabState {
    /// Percent; None in the session of an older version.
    pub zoom: Option<i32>,
    /// 0-based file lines.
    pub bookmarks: Vec<usize>,
    pub follow_tail: bool,
    /// The formatted preview is open.
    pub preview: bool,
    /// The sheet, sort and column widths of a table (`table_view::saved_view`).
    pub table: String,
}

/// The split view, by the numbers of the tabs in the snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SplitSnap {
    /// "markdown", "same" or a layout name (`SplitLayout::name`).
    pub mode: String,
    pub panes: Vec<usize>,
    pub active_pane: usize,
    /// The handle positions in 1/10000; -1 is the automatic size. The last one is the two-pane ratio.
    pub ratios: Vec<i32>,
}

/// "100-nanosecond ticks since 1970:length", or nothing.
fn stamp_to_str(stamp: Option<(SystemTime, u64)>) -> String {
    stamp
        .and_then(|(t, len)| Some(format!("{}:{len}", t.duration_since(UNIX_EPOCH).ok()?.as_nanos() / 100)))
        .unwrap_or_default()
}

fn stamp_from_str(s: &str) -> Option<(SystemTime, u64)> {
    let (ticks, len) = s.split_once(':')?;
    let ticks: u64 = ticks.parse().ok()?;
    let since = Duration::new(ticks / 10_000_000, (ticks % 10_000_000) as u32 * 100);
    Some((UNIX_EPOCH.checked_add(since)?, len.parse().ok()?))
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SessionSnapshot {
    pub active_tab: usize,
    pub tabs: Vec<SessionTab>,
    pub split: Option<SplitSnap>,
}

/// Default session directory under `%LOCALAPPDATA%\RENotepad\session`,
/// isolated when running under the test registry hook (`RENOTEPAD_KEY`).
/// In portable mode: the folder `session` next to the exe.
pub fn default_session_dir() -> Option<PathBuf> {
    if let Some(dir) = crate::portable::dir() {
        return Some(dir.join("session"));
    }
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
    let leaf = match std::env::var("RENOTEPAD_KEY") {
        Ok(k) if !k.is_empty() => {
            let safe: String = k
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
                .collect();
            format!("session_{safe}")
        }
        _ => "session".to_string(),
    };
    Some(base.join("RENotepad").join(leaf))
}

/// Per-process session subdirectory name for `pid` (`p{pid}`).
pub fn pid_dir_name(pid: u32) -> String {
    format!("p{pid}")
}

/// This process's own session directory under `root` (`root/p{pid}`).
pub fn process_session_dir(root: &Path, pid: u32) -> PathBuf {
    root.join(pid_dir_name(pid))
}

/// The current process's own session directory under `root`.
pub fn own_session_dir(root: &Path) -> PathBuf {
    process_session_dir(root, std::process::id())
}

fn parse_pid_dir_name(name: &str) -> Option<u32> {
    name.strip_prefix('p')?.parse().ok()
}

/// True when `pid` names a running process. The current process always
/// counts as alive (its own session is never an orphan candidate).
fn platform_pid_alive(pid: u32) -> bool {
    if pid == 0 || pid == std::process::id() {
        return pid != 0;
    }
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    // STILL_ACTIVE (259): GetExitCodeProcess returns it for a running process.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return false;
        }
        let mut code: u32 = 0;
        let ok = GetExitCodeProcess(h, &mut code) != 0;
        CloseHandle(h);
        ok && code == 259
    }
}

/// True when `pid` is the current process or a running sibling process.
pub fn pid_is_alive(pid: u32) -> bool {
    platform_pid_alive(pid)
}

/// Adopt every orphaned session under `root` into the current process's own
/// subdirectory and return the merged snapshot to restore (None when there
/// is nothing to adopt).
///
/// Candidates, in name order: `p{pid}` subdirectories whose pid is not
/// `current_pid` and not alive per `is_alive`, then the legacy flat
/// `root/session.dat`. Live siblings are never touched. Buffer files are
/// copied with fresh sequential ids (sibling windows reuse tab ids starting
/// at 1, so names would collide), and each candidate is removed only after
/// the merged session is safely written to the own subdirectory. A crash
/// between that write and the removals can duplicate tabs on the next
/// launch (the old directories are still there to adopt), never lose them.
pub fn adopt_orphaned_sessions<F: Fn(u32) -> bool>(root: &Path, current_pid: u32, is_alive: F) -> Option<SessionSnapshot> {
    let mut candidate_dirs: Vec<PathBuf> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(root) {
        let mut named: Vec<(String, PathBuf)> = entries
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let pid = parse_pid_dir_name(&name)?;
                if pid == 0 || pid == current_pid || is_alive(pid) || !e.path().is_dir() {
                    return None;
                }
                Some((name, e.path()))
            })
            .collect();
        named.sort_by(|a, b| a.0.cmp(&b.0));
        candidate_dirs.extend(named.into_iter().map(|(_, p)| p));
    }
    if root.join(MANIFEST_FILE).is_file() {
        candidate_dirs.push(root.to_path_buf());
    }
    let own = process_session_dir(root, current_pid);
    let mut merged_tabs: Vec<SessionTab> = Vec::new();
    let mut buffers: Vec<(String, String)> = Vec::new();
    let mut adopted_dirs: Vec<PathBuf> = Vec::new();
    let mut active_tab = 0usize;
    let mut split = None;
    for cand in &candidate_dirs {
        let Some(snap) = load_snapshot_from(cand) else { continue };
        // Another program can hold a draft for a moment. The whole session waits in its
        // folder then, and a later start adopts it.
        let Some(drafts) = read_drafts(cand, &snap) else { continue };
        let base = merged_tabs.len();
        for (t, draft) in snap.tabs.iter().zip(drafts) {
            let id = (merged_tabs.len() + 1) as u64;
            let buffer_file = match &t.buffer_file {
                Some(_) => {
                    let new_name = buffer_filename(id);
                    if let Some(content) = draft {
                        buffers.push((new_name.clone(), content));
                    }
                    Some(new_name)
                }
                None => None,
            };
            merged_tabs.push(SessionTab { buffer_file, id, ..t.clone() });
        }
        active_tab = base + snap.active_tab.min(snap.tabs.len().saturating_sub(1));
        // The split of the window whose tab becomes active.
        split = snap.split.map(|s| SplitSnap { panes: s.panes.iter().map(|p| p + base).collect(), ..s });
        adopted_dirs.push(cand.clone());
    }
    if merged_tabs.is_empty() {
        return None;
    }
    let merged = SessionSnapshot { active_tab, tabs: merged_tabs, split };
    save_snapshot_to(&own, &merged, &buffers).ok()?;
    for d in &adopted_dirs {
        // The manifest goes first: a folder that stays in part is not adopted again.
        clear_session(d);
        if d.as_path() != root {
            let _ = std::fs::remove_dir_all(d);
        }
    }
    Some(merged)
}

/// The text of each tab's draft in `dir`. A draft whose file is gone is None. None for
/// all of them when a file is there but cannot be read now.
fn read_drafts(dir: &Path, snap: &SessionSnapshot) -> Option<Vec<Option<String>>> {
    let read = |name: &str| match std::fs::read(dir.join(name)) {
        // A damaged letter must not cost the rest of the draft.
        Ok(b) => Some(Some(String::from_utf8_lossy(&b).into_owned())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(None),
        Err(_) => None,
    };
    snap.tabs.iter().map(|t| t.buffer_file.as_deref().map_or(Some(None), read)).collect()
}

/// Clear a leaf session directory and remove the directory itself. Callers
/// pass only their own `p{pid}` subdirectory, never the shared root, so a
/// sibling window's session is never touched.
pub fn remove_session_dir(dir: &Path) {
    clear_session(dir);
    let _ = std::fs::remove_dir_all(dir);
}

pub fn buffer_filename(id: u64) -> String {
    format!("tab_{id}.utf8")
}

fn enc_to_str(e: Encoding) -> &'static str {
    match e {
        Encoding::Ansi => "ansi",
        Encoding::Utf16Le => "utf16le",
        Encoding::Utf16Be => "utf16be",
        Encoding::Utf8 => "utf8",
        Encoding::Utf8Bom => "utf8bom",
    }
}

fn enc_from_str(s: &str) -> Encoding {
    match s {
        "ansi" => Encoding::Ansi,
        "utf16le" => Encoding::Utf16Le,
        "utf16be" => Encoding::Utf16Be,
        "utf8bom" => Encoding::Utf8Bom,
        _ => Encoding::Utf8,
    }
}

pub(crate) fn escape_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\n' => out.push_str("\\n"),
            _ => out.push(c),
        }
    }
    out
}

pub(crate) fn unescape_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('\\') => out.push('\\'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('n') => out.push('\n'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn is_safe_buffer_name(name: &str) -> bool {
    !name.is_empty()
        && name.starts_with("tab_")
        && name.ends_with(".utf8")
        && !name.contains(['/', '\\'])
        && !name.contains("..")
}

fn join<T: ToString>(v: &[T]) -> String {
    v.iter().map(T::to_string).collect::<Vec<_>>().join(",")
}

fn split_list<T: std::str::FromStr>(s: &str) -> Vec<T> {
    s.split(',').filter_map(|x| x.parse().ok()).collect()
}

/// Serialize a snapshot into the compact line-based manifest format.
pub fn serialize_snapshot(snapshot: &SessionSnapshot) -> String {
    let mut out = String::new();
    out.push_str(HEADER);
    out.push('\n');
    out.push_str(&format!("active={}\n", snapshot.active_tab));
    for t in &snapshot.tabs {
        let buf = t.buffer_file.as_deref().unwrap_or("");
        let path = t.path.as_deref().map(escape_field).unwrap_or_default();
        out.push_str(&format!(
            "tab\t{}\t{}\t{}\t{}\t{}\t{}\n",
            t.id,
            enc_to_str(t.encoding),
            if t.modified { 1 } else { 0 },
            t.caret,
            escape_field(buf),
            path
        ));
        if out.ends_with('\n') {
            out.pop();
        }
        let v = &t.view;
        let flags = v.follow_tail as u8 | (v.preview as u8) << 1;
        out.push_str(&format!("\t{}\t{}\t{}\t{}\t{}\t{flags}\t{}\n", t.sel_end, t.first_visible_line, stamp_to_str(t.stamp), v.zoom.unwrap_or(0), join(&v.bookmarks), v.table));
    }
    if let Some(s) = &snapshot.split {
        out.push_str(&format!("split\t{}\t{}\t{}\t{}\n", s.mode, join(&s.panes), s.active_pane, join(&s.ratios)));
    }
    out
}

/// Parse a manifest string back into a SessionSnapshot.
pub fn parse_snapshot(text: &str) -> Option<SessionSnapshot> {
    let mut lines = text.lines();
    if lines.next()?.trim() != HEADER {
        return None;
    }
    let mut active_tab = 0usize;
    let mut tabs = Vec::new();
    let mut split = None;
    for line in lines {
        if let Some(rest) = line.strip_prefix("active=") {
            active_tab = rest.trim().parse().unwrap_or(0);
        } else if let Some(rest) = line.strip_prefix("tab\t") {
            let parts: Vec<&str> = rest.split('\t').collect();
            if parts.len() < 6 {
                continue;
            }
            let Ok(id) = parts[0].parse::<u64>() else { continue };
            let encoding = enc_from_str(parts[1]);
            let modified = parts[2] == "1";
            let caret = parts[3].parse::<usize>().unwrap_or(0);
            let buf_raw = unescape_field(parts[4]);
            let buffer_file = if is_safe_buffer_name(&buf_raw) { Some(buf_raw) } else { None };
            let path_raw = unescape_field(parts[5]);
            let path = if path_raw.is_empty() { None } else { Some(path_raw) };
            let sel_end = parts.get(6).and_then(|s| s.parse::<usize>().ok()).unwrap_or(caret);
            let first_visible_line = parts.get(7).and_then(|s| s.parse::<usize>().ok()).unwrap_or(0);
            let flags = parts.get(11).and_then(|s| s.parse::<u8>().ok()).unwrap_or(0);
            let view = TabState {
                zoom: parts.get(9).and_then(|s| s.parse().ok()).filter(|z| (crate::settings::ZOOM_MIN..=crate::settings::ZOOM_MAX).contains(z)),
                bookmarks: parts.get(10).map(|s| split_list(s)).unwrap_or_default(),
                follow_tail: flags & 1 != 0,
                preview: flags & 2 != 0,
                table: parts.get(12).map(|s| s.to_string()).unwrap_or_default(),
            };
            tabs.push(SessionTab { id, path, modified, encoding, caret, sel_end, first_visible_line, buffer_file, stamp: parts.get(8).and_then(|s| stamp_from_str(s)), view });
        } else if let Some(rest) = line.strip_prefix("split\t") {
            let p: Vec<&str> = rest.split('\t').collect();
            if let [mode, panes, active_pane, ratios] = p[..] {
                split = Some(SplitSnap { mode: mode.into(), panes: split_list(panes), active_pane: active_pane.parse().unwrap_or(0), ratios: split_list(ratios) });
            }
        }
    }
    if tabs.is_empty() {
        return None;
    }
    let active_tab = active_tab.min(tabs.len().saturating_sub(1));
    Some(SessionSnapshot { active_tab, tabs, split })
}

/// Crash-safe atomic write: stage and sync the new bytes beside the target,
/// then swap them in without ever removing the target first. ReplaceFileW
/// (same pattern as app::write_file_with) keeps the old file's attributes
/// and ACLs; a plain rename is used when the target does not exist yet. A
/// failure while staging leaves the old file untouched, and a failed swap
/// returns Err with the old file still in place, so a crash can never destroy
/// the previous manifest or buffer in a remove-then-rename window.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write_atomic_with(path, bytes, |tmp, data| {
        let mut f = std::fs::File::create(tmp)?;
        f.write_all(data)?;
        f.sync_all()
    })
}

fn write_atomic_with<F>(path: &Path, bytes: &[u8], stage: F) -> std::io::Result<()>
where
    F: FnOnce(&Path, &[u8]) -> std::io::Result<()>,
{
    let tmp = path.with_extension("tmp");
    if let Err(e) = stage(&tmp, bytes) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    if !path.exists() {
        return std::fs::rename(&tmp, path);
    }
    let target = crate::wide(&path.to_string_lossy());
    let staged = crate::wide(&tmp.to_string_lossy());
    let null = std::ptr::null();
    if unsafe { ReplaceFileW(target.as_ptr(), staged.as_ptr(), std::ptr::null(), REPLACEFILE_IGNORE_MERGE_ERRORS, null, null) } != 0 {
        return Ok(());
    }
    let err = std::io::Error::last_os_error();
    // A file system with no ReplaceFile (a USB stick, a share): a rename swaps too.
    if std::fs::rename(&tmp, path).is_ok() {
        return Ok(());
    }
    let _ = std::fs::remove_file(&tmp);
    Err(err)
}

/// Save the session manifest and only the dirty buffer snapshots into `dir`,
/// pruning any stale `tab_*.utf8` files no longer referenced by `snapshot`.
pub fn save_snapshot_to(
    dir: &Path,
    snapshot: &SessionSnapshot,
    dirty_buffers: &[(String, String)],
) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    for (name, content) in dirty_buffers {
        if is_safe_buffer_name(name) {
            write_atomic(&dir.join(name), content.as_bytes())?;
        }
    }
    let manifest = serialize_snapshot(snapshot);
    write_atomic(&dir.join(MANIFEST_FILE), manifest.as_bytes())?;

    let keep: HashSet<&str> = snapshot
        .tabs
        .iter()
        .filter_map(|t| t.buffer_file.as_deref())
        .collect();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let fname = entry.file_name();
            let s = fname.to_string_lossy();
            if is_safe_buffer_name(&s) && !keep.contains(s.as_ref()) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    Ok(())
}

/// Load the saved session snapshot from `dir`.
pub fn load_snapshot_from(dir: &Path) -> Option<SessionSnapshot> {
    let text = std::fs::read_to_string(dir.join(MANIFEST_FILE)).ok()?;
    parse_snapshot(&text)
}

/// Read a single tab's recovery buffer from `dir`.
pub fn read_buffer(dir: &Path, filename: &str) -> Option<String> {
    if !is_safe_buffer_name(filename) {
        return None;
    }
    std::fs::read_to_string(dir.join(filename)).ok()
}

/// Remove a single tab's recovery buffer (when saved or closed normally).
pub fn cleanup_buffer(dir: &Path, filename: &str) {
    if is_safe_buffer_name(filename) {
        let _ = std::fs::remove_file(dir.join(filename));
    }
}

/// Remove the session manifest and all recovery buffer files from `dir`.
pub fn clear_session(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(MANIFEST_FILE));
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let fname = entry.file_name();
            let s = fname.to_string_lossy();
            if is_safe_buffer_name(&s) || s.ends_with(".tmp") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "renotepad_session_test_{name}_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_stamp_survives_the_manifest_and_an_old_manifest_has_none() {
        let stamp = Some((UNIX_EPOCH + Duration::new(1_700_000_000, 123_456_700), 42u64));
        assert_eq!(stamp_from_str(&stamp_to_str(stamp)), stamp);
        assert_eq!(stamp_from_str(&stamp_to_str(None)), None);
        let old = format!("{HEADER}\nactive=0\ntab\t1\tutf8\t1\t0\ttab_1.utf8\tC:\\\\a.txt\t0\t0\n");
        assert_eq!(parse_snapshot(&old).unwrap().tabs[0].stamp, None);
    }

    #[test]
    fn serialize_and_parse_roundtrip() {
        let snap = SessionSnapshot { split: None,
            active_tab: 1,
            tabs: vec![
                SessionTab {
                    id: 1,
                    path: Some(r"C:\notes\todo list.txt".into()),
                    modified: false,
                    encoding: Encoding::Utf8,
                    caret: 42,
                    sel_end: 50,
                    first_visible_line: 12,
                    buffer_file: None, stamp: None, view: TabState::default(),
                },
                SessionTab {
                    id: 2,
                    path: Some(r"D:\docs\draft.md".into()),
                    modified: true,
                    encoding: Encoding::Utf8Bom,
                    caret: 128,
                    sel_end: 128,
                    first_visible_line: 30,
                    buffer_file: Some(buffer_filename(2)), stamp: None, view: TabState::default(),
                },
                SessionTab {
                    id: 3,
                    path: None,
                    modified: true,
                    encoding: Encoding::Utf16Le,
                    caret: 5,
                    sel_end: 9,
                    first_visible_line: 0,
                    buffer_file: Some(buffer_filename(3)), stamp: None, view: TabState::default(),
                },
            ],
        };
        let encoded = serialize_snapshot(&snap);
        let decoded = parse_snapshot(&encoded).expect("valid snapshot");
        assert_eq!(decoded, snap);
    }

    /// The view state and the split come back, an adoption moves the pane
    /// numbers with the tabs, and a line of an older version has neither.
    #[test]
    fn tab_state_and_split_roundtrip() {
        let line = "tab\t1\tutf8\t0\t4\t\tC:\\a.md\t4\t0\t";
        let old = parse_snapshot(&format!("{HEADER}\nactive=0\n{line}\n")).unwrap();
        assert_eq!((old.tabs[0].view.clone(), old.split.clone()), (TabState::default(), None));
        let mut snap = old;
        snap.tabs[0].view = TabState { zoom: Some(150), bookmarks: vec![0, 7], follow_tail: true, preview: true, table: "1;-2;0=90".into() };
        snap.tabs.push(SessionTab { id: 2, view: TabState::default(), ..snap.tabs[0].clone() });
        snap.split = Some(SplitSnap { mode: "rows".into(), panes: vec![1, 0], active_pane: 1, ratios: vec![-1, 4200, -1, -1, 5000] });
        assert_eq!(parse_snapshot(&serialize_snapshot(&snap)), Some(snap.clone()));

        let root = temp_dir("adopt_split");
        let one = SessionSnapshot { split: None, active_tab: 0, tabs: vec![snap.tabs[0].clone()] };
        save_snapshot_to(&process_session_dir(&root, 43001), &one, &[]).unwrap();
        save_snapshot_to(&process_session_dir(&root, 43002), &snap, &[]).unwrap();
        let merged = adopt_orphaned_sessions(&root, 43099, |_| false).unwrap();
        assert_eq!(merged.split.unwrap().panes, vec![2, 1]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn parse_rejects_bad_header_or_empty() {
        assert_eq!(parse_snapshot(""), None);
        assert_eq!(parse_snapshot("WRONG\nactive=0\n"), None);
        assert_eq!(parse_snapshot("RENOTEPAD_SESSION_V1\nactive=0\n"), None);
    }

    #[test]
    fn save_restore_prune_and_cleanup() {
        let dir = temp_dir("roundtrip");
        let snap1 = SessionSnapshot { split: None,
            active_tab: 1,
            tabs: vec![
                SessionTab {
                    id: 1,
                    path: None,
                    modified: true,
                    encoding: Encoding::Utf8,
                    caret: 5,
                    sel_end: 5,
                    first_visible_line: 0,
                    buffer_file: Some(buffer_filename(1)), stamp: None, view: TabState::default(),
                },
                SessionTab {
                    id: 2,
                    path: Some(r"C:\work\a.txt".into()),
                    modified: true,
                    encoding: Encoding::Ansi,
                    caret: 10,
                    sel_end: 14,
                    first_visible_line: 3,
                    buffer_file: Some(buffer_filename(2)), stamp: None, view: TabState::default(),
                },
            ],
        };
        save_snapshot_to(
            &dir,
            &snap1,
            &[
                (buffer_filename(1), "unsaved note 1".into()),
                (buffer_filename(2), "modified file 2".into()),
            ],
        )
        .unwrap();

        let loaded = load_snapshot_from(&dir).expect("snapshot exists");
        assert_eq!(loaded, snap1);
        assert_eq!(read_buffer(&dir, &buffer_filename(1)).as_deref(), Some("unsaved note 1"));
        assert_eq!(read_buffer(&dir, &buffer_filename(2)).as_deref(), Some("modified file 2"));

        // Saving/closing tab 1 prunes tab_1.utf8 while keeping tab_2.utf8.
        let snap2 = SessionSnapshot { split: None,
            active_tab: 0,
            tabs: vec![SessionTab {
                id: 2,
                path: Some(r"C:\work\a.txt".into()),
                modified: true,
                encoding: Encoding::Ansi,
                caret: 10,
                sel_end: 14,
                first_visible_line: 3,
                buffer_file: Some(buffer_filename(2)), stamp: None, view: TabState::default(),
            }],
        };
        save_snapshot_to(&dir, &snap2, &[]).unwrap();
        assert!(!dir.join(buffer_filename(1)).exists());
        assert!(dir.join(buffer_filename(2)).exists());

        cleanup_buffer(&dir, &buffer_filename(2));
        assert!(!dir.join(buffer_filename(2)).exists());

        clear_session(&dir);
        assert!(load_snapshot_from(&dir).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Real multi-window regression at the session layer: two windows write
    /// to their own `p{pid}` subdirs under one root; pruning (save) and
    /// clearing one window must never touch the other's buffers.
    #[test]
    fn sibling_windows_never_touch_each_other_buffers() {
        let root = temp_dir("multiwindow_isolation");
        let a = process_session_dir(&root, 41001);
        let b = process_session_dir(&root, 41002);
        let snap_a = SessionSnapshot { split: None,
            active_tab: 0,
            tabs: vec![SessionTab {
                id: 1,
                path: None,
                modified: true,
                encoding: Encoding::Utf8,
                caret: 3,
                sel_end: 3,
                first_visible_line: 0,
                buffer_file: Some(buffer_filename(1)), stamp: None, view: TabState::default(),
            }],
        };
        let snap_b = SessionSnapshot { split: None,
            active_tab: 0,
            tabs: vec![SessionTab {
                id: 1,
                path: None,
                modified: true,
                encoding: Encoding::Utf8,
                caret: 3,
                sel_end: 3,
                first_visible_line: 0,
                buffer_file: Some(buffer_filename(1)), stamp: None, view: TabState::default(),
            }],
        };
        save_snapshot_to(&a, &snap_a, &[(buffer_filename(1), "window A draft".into())]).unwrap();
        save_snapshot_to(&b, &snap_b, &[(buffer_filename(1), "window B draft".into())]).unwrap();

        // Window A saves a state that no longer references its buffer: the
        // prune must remove only A's file, leaving B's manifest and buffer.
        let snap_a2 = SessionSnapshot { split: None,
            active_tab: 0,
            tabs: vec![SessionTab { id: 1, path: Some(r"C:\\work\\a.txt".into()), modified: false, encoding: Encoding::Utf8, caret: 0, sel_end: 0, first_visible_line: 0, buffer_file: None, stamp: None, view: TabState::default() }],
        };
        save_snapshot_to(&a, &snap_a2, &[]).unwrap();
        assert!(!a.join(buffer_filename(1)).exists(), "A's own buffer pruned");
        assert_eq!(load_snapshot_from(&b), Some(snap_b.clone()));
        assert_eq!(read_buffer(&b, &buffer_filename(1)).as_deref(), Some("window B draft"));

        // Window A closes cleanly: only its own subdirectory goes away.
        remove_session_dir(&a);
        assert!(!a.exists(), "A's subdir removed on clean close");
        assert_eq!(load_snapshot_from(&b), Some(snap_b));
        assert_eq!(read_buffer(&b, &buffer_filename(1)).as_deref(), Some("window B draft"));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Adoption: a dead sibling's session and the legacy flat session are
    /// merged into the adopter's own subdir with fresh ids; a live sibling
    /// is never adopted or removed. Uses a fake liveness predicate.
    #[test]
    fn adopt_merges_dead_and_legacy_but_never_live() {
        let root = temp_dir("adopt_orphans");
        // Dead sibling p42001: two tabs (one dirty buffer, one clean file).
        let dead = process_session_dir(&root, 42001);
        let dead_snap = SessionSnapshot { split: None,
            active_tab: 1,
            tabs: vec![
                SessionTab { id: 1, path: None, modified: true, encoding: Encoding::Utf8, caret: 4, sel_end: 4, first_visible_line: 0, buffer_file: Some(buffer_filename(1)), stamp: None, view: TabState::default() },
                SessionTab { id: 2, path: Some(r"C:\\work\\dead.txt".into()), modified: false, encoding: Encoding::Ansi, caret: 1, sel_end: 1, first_visible_line: 0, buffer_file: None, stamp: None, view: TabState::default() },
            ],
        };
        save_snapshot_to(&dead, &dead_snap, &[(buffer_filename(1), "dead window draft".into())]).unwrap();
        // Live sibling p42002.
        let live = process_session_dir(&root, 42002);
        let live_snap = SessionSnapshot { split: None,
            active_tab: 0,
            tabs: vec![SessionTab { id: 1, path: None, modified: true, encoding: Encoding::Utf8, caret: 0, sel_end: 0, first_visible_line: 0, buffer_file: Some(buffer_filename(1)), stamp: None, view: TabState::default() }],
        };
        save_snapshot_to(&live, &live_snap, &[(buffer_filename(1), "live window draft".into())]).unwrap();
        // Legacy flat session at the root.
        let legacy_snap = SessionSnapshot { split: None,
            active_tab: 0,
            tabs: vec![SessionTab { id: 1, path: None, modified: true, encoding: Encoding::Utf8, caret: 0, sel_end: 0, first_visible_line: 0, buffer_file: Some(buffer_filename(1)), stamp: None, view: TabState::default() }],
        };
        save_snapshot_to(&root, &legacy_snap, &[(buffer_filename(1), "legacy draft".into())]).unwrap();

        let merged = adopt_orphaned_sessions(&root, 42099, |pid| pid == 42002).expect("adopts dead + legacy");
        assert_eq!(merged.tabs.len(), 3);
        assert_eq!(merged.tabs.iter().map(|t| t.id).collect::<Vec<_>>(), vec![1, 2, 3], "fresh sequential ids");
        assert_eq!(merged.active_tab, 2, "active tab of the last adopted candidate");
        let own = process_session_dir(&root, 42099);
        assert_eq!(load_snapshot_from(&own), Some(merged.clone()));
        assert_eq!(read_buffer(&own, &buffer_filename(1)).as_deref(), Some("dead window draft"));
        assert_eq!(read_buffer(&own, &buffer_filename(3)).as_deref(), Some("legacy draft"));
        assert!(!dead.exists(), "adopted dead dir removed");
        assert!(!root.join(MANIFEST_FILE).exists(), "legacy manifest removed once flushed");
        assert!(!root.join(buffer_filename(1)).exists(), "legacy buffer removed once flushed");
        // The live sibling is untouched.
        assert_eq!(load_snapshot_from(&live), Some(live_snap));
        assert_eq!(read_buffer(&live, &buffer_filename(1)).as_deref(), Some("live window draft"));
        // A second adoption finds nothing new.
        assert_eq!(adopt_orphaned_sessions(&root, 42099, |pid| pid == 42002), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_path_traversal_buffer_names() {
        let dir = temp_dir("traversal");
        assert_eq!(read_buffer(&dir, "../secret.txt"), None);
        assert_eq!(read_buffer(&dir, r"..\secret.txt"), None);
        assert_eq!(read_buffer(&dir, "not_a_tab.txt"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn default_dir_encoding_escaping_and_clear_session_boundaries() {
        let def = default_session_dir().expect("LOCALAPPDATA or USERPROFILE set");
        assert_eq!(def.file_name().and_then(|s| s.to_str()), Some("session"));
        assert_eq!(
            def.parent().and_then(|p| p.file_name()).and_then(|s| s.to_str()),
            Some("RENotepad")
        );

        let dir = temp_dir("escape_and_clear");
        let special_path = "C:\\work\\tab\tline\r\nname.txt".to_string();
        let snap = SessionSnapshot { split: None,
            active_tab: 0,
            tabs: vec![
                SessionTab {
                    id: 1,
                    path: Some(special_path.clone()),
                    modified: true,
                    encoding: Encoding::Utf16Be,
                    caret: 7,
                    sel_end: 7,
                    first_visible_line: 0,
                    buffer_file: Some(buffer_filename(1)), stamp: None, view: TabState::default(),
                },
                SessionTab {
                    id: 2,
                    path: Some(r"C:workle.txt".into()),
                    modified: false,
                    encoding: Encoding::Utf16Le,
                    caret: 0,
                    sel_end: 0,
                    first_visible_line: 0,
                    buffer_file: None, stamp: None, view: TabState::default(),
                },
                SessionTab {
                    id: 3,
                    path: Some(r"C:work\bom.txt".into()),
                    modified: false,
                    encoding: Encoding::Utf8Bom,
                    caret: 2,
                    sel_end: 2,
                    first_visible_line: 0,
                    buffer_file: None, stamp: None, view: TabState::default(),
                },
            ],
        };
        save_snapshot_to(&dir, &snap, &[(buffer_filename(1), "be text".into())]).unwrap();
        let loaded = load_snapshot_from(&dir).expect("snapshot exists");
        assert_eq!(loaded, snap);

        // clear_session removes safe buffer files and .tmp files, while preserving unrelated files.
        std::fs::write(dir.join("session.dat.tmp"), b"stale").unwrap();
        std::fs::write(dir.join("keep.txt"), b"keep").unwrap();
        clear_session(&dir);
        assert!(!dir.join(buffer_filename(1)).exists());
        assert!(!dir.join("session.dat.tmp").exists());
        assert!(dir.join("keep.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_atomic_creates_new_file() {
        let dir = temp_dir("atomic_new");
        let target = dir.join("session.dat");
        write_atomic(&target, b"fresh manifest").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"fresh manifest");
        assert!(!dir.join("session.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_atomic_replaces_existing_file() {
        let dir = temp_dir("atomic_replace");
        let target = dir.join("session.dat");
        std::fs::write(&target, b"old manifest content").unwrap();
        write_atomic(&target, b"new").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"new");
        assert!(!dir.join("session.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_atomic_preserves_old_content_on_write_failure() {
        let dir = temp_dir("atomic_fail");
        let target = dir.join("session.dat");
        std::fs::write(&target, b"precious old manifest").unwrap();
        let full = std::io::Error::new(std::io::ErrorKind::StorageFull, "disk full");
        let r = write_atomic_with(&target, b"new", |_, _| Err(full));
        assert!(r.is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"precious old manifest");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parse_legacy_v1_six_column_snapshot_defaults_selection_and_scroll() {
        let legacy = "RENOTEPAD_SESSION_V1\nactive=0\ntab\t1\tutf8\t0\t42\t\tC:\\work\\old.txt\n";
        let snap = parse_snapshot(legacy).expect("legacy v1 snapshot parses");
        assert_eq!(snap.tabs.len(), 1);
        assert_eq!(snap.tabs[0].caret, 42);
        assert_eq!(snap.tabs[0].sel_end, 42);
        assert_eq!(snap.tabs[0].first_visible_line, 0);
        assert_eq!(snap.tabs[0].path.as_deref(), Some(r"C:\work\old.txt"));
    }
}
