//! Lightweight session restore and autosave for open tabs and unsaved buffers.
//! Stores a compact manifest (`session.dat`) and per-tab UTF-8 buffer snapshots
//! (`tab_<id>.utf8`) under `%LOCALAPPDATA%\RENotepad\session\` (or an isolated
//! folder when running under `RENOTEPAD_KEY`).

use crate::encoding::Encoding;
use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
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
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SessionSnapshot {
    pub active_tab: usize,
    pub tabs: Vec<SessionTab>,
}

/// Default session directory under `%LOCALAPPDATA%\RENotepad\session`,
/// isolated when running under the test registry hook (`RENOTEPAD_KEY`).
pub fn default_session_dir() -> Option<PathBuf> {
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

fn escape_field(s: &str) -> String {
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

fn unescape_field(s: &str) -> String {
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
        out.push_str(&format!("\t{}\t{}\n", t.sel_end, t.first_visible_line));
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
            tabs.push(SessionTab { id, path, modified, encoding, caret, sel_end, first_visible_line, buffer_file });
        }
    }
    if tabs.is_empty() {
        return None;
    }
    let active_tab = active_tab.min(tabs.len().saturating_sub(1));
    Some(SessionSnapshot { active_tab, tabs })
}

/// Crash-safe atomic write: stage and sync the new bytes beside the target,
/// then swap them in without ever removing the target first. ReplaceFileW
/// (same pattern as app::write_file_with) keeps the old file's attributes
/// and ACLs; a plain rename is used when the target does not exist yet. A
/// failure while staging leaves the old file untouched, and a failed swap
/// returns Err with the old file still in place, so a crash can never destroy
/// the previous manifest or buffer in a remove-then-rename window.
fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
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
    fn serialize_and_parse_roundtrip() {
        let snap = SessionSnapshot {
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
                    buffer_file: None,
                },
                SessionTab {
                    id: 2,
                    path: Some(r"D:\docs\draft.md".into()),
                    modified: true,
                    encoding: Encoding::Utf8Bom,
                    caret: 128,
                    sel_end: 128,
                    first_visible_line: 30,
                    buffer_file: Some(buffer_filename(2)),
                },
                SessionTab {
                    id: 3,
                    path: None,
                    modified: true,
                    encoding: Encoding::Utf16Le,
                    caret: 5,
                    sel_end: 9,
                    first_visible_line: 0,
                    buffer_file: Some(buffer_filename(3)),
                },
            ],
        };
        let encoded = serialize_snapshot(&snap);
        let decoded = parse_snapshot(&encoded).expect("valid snapshot");
        assert_eq!(decoded, snap);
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
        let snap1 = SessionSnapshot {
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
                    buffer_file: Some(buffer_filename(1)),
                },
                SessionTab {
                    id: 2,
                    path: Some(r"C:\work\a.txt".into()),
                    modified: true,
                    encoding: Encoding::Ansi,
                    caret: 10,
                    sel_end: 14,
                    first_visible_line: 3,
                    buffer_file: Some(buffer_filename(2)),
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
        let snap2 = SessionSnapshot {
            active_tab: 0,
            tabs: vec![SessionTab {
                id: 2,
                path: Some(r"C:\work\a.txt".into()),
                modified: true,
                encoding: Encoding::Ansi,
                caret: 10,
                sel_end: 14,
                first_visible_line: 3,
                buffer_file: Some(buffer_filename(2)),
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
        let snap = SessionSnapshot {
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
                    buffer_file: Some(buffer_filename(1)),
                },
                SessionTab {
                    id: 2,
                    path: Some(r"C:workle.txt".into()),
                    modified: false,
                    encoding: Encoding::Utf16Le,
                    caret: 0,
                    sel_end: 0,
                    first_visible_line: 0,
                    buffer_file: None,
                },
                SessionTab {
                    id: 3,
                    path: Some(r"C:work\bom.txt".into()),
                    modified: false,
                    encoding: Encoding::Utf8Bom,
                    caret: 2,
                    sel_end: 2,
                    first_visible_line: 0,
                    buffer_file: None,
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
