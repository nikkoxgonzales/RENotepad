//! Portable mode (issue #111): a file `portable.ini` next to the exe holds the
//! settings and the recent files, and a folder `session` next to it the session.
//! `settings::Key` reads and writes the file through `Ini`; nothing else does.
//!
//! One line is one value, `name=value`, UTF-8. A line that this version does not
//! know stays as it is. Several windows write the file: each change reads it,
//! changes its own values and swaps the file, under a named mutex.

use crate::session::{escape_field, unescape_field};
use crate::wide;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};

pub const FILE: &str = "portable.ini";

/// The text of the file when the folder takes no writes: the settings of this run.
static MEMORY: Mutex<Option<String>> = Mutex::new(None);

/// The folder of the exe when portable mode is on, decided once at the first
/// call. RENOTEPAD_KEY (the UI tests) wins over the file.
pub fn dir() -> Option<&'static Path> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| {
        if crate::settings::is_test_mode() {
            return None;
        }
        let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
        if !dir.join(FILE).is_file() {
            return None;
        }
        if !can_write(&dir) {
            keep_in_memory(read(&dir.join(FILE)).unwrap_or_default());
        }
        Some(dir)
    })
    .as_deref()
}

pub fn on() -> bool {
    dir().is_some()
}

/// The settings do not reach the disk.
pub fn memory_only() -> bool {
    MEMORY.lock().is_ok_and(|m| m.is_some())
}

/// 0 for the installed app, else the number of this portable folder. Windows
/// with another number never get files from this one (`ipc`).
pub fn id() -> usize {
    dir().map_or(0, |d| hash(d) as u32 as usize | 1)
}

/// FNV-1a of the path, in lower case as NTFS compares it.
fn hash(p: &Path) -> u64 {
    p.to_string_lossy().to_lowercase().bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}

fn can_write(dir: &Path) -> bool {
    if std::fs::metadata(dir.join(FILE)).is_ok_and(|m| m.permissions().readonly()) {
        return false;
    }
    let probe = dir.join(format!("{FILE}.{}.tmp", std::process::id()));
    let ok = std::fs::write(&probe, b"").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

fn keep_in_memory(text: String) {
    if let Ok(mut m) = MEMORY.lock() {
        *m = Some(text);
    }
}

/// The file as text: any encoding that Notepad or a shell gives it. A file that
/// went away is an empty one; another error is no file to change.
fn read(path: &Path) -> Option<String> {
    match std::fs::read(path) {
        Ok(b) => Some(String::from_utf16_lossy(&crate::encoding::decode(&b, crate::encoding::detect(&b)))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(String::new()),
        Err(_) => None,
    }
}

/// The named mutex of one file, held until the drop.
struct Lock(HANDLE);

impl Lock {
    fn take(path: &Path) -> Lock {
        let name = wide(&format!("RENotepad.portable.{:016x}", hash(path)));
        unsafe {
            let h = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
            if !h.is_null() {
                // Ceiling: a window that hangs with the lock does not hold this one for ever.
                WaitForSingleObject(h, 3000);
            }
            Lock(h)
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                ReleaseMutex(self.0);
                CloseHandle(self.0);
            }
        }
    }
}

/// The open file: its lines and the lock. The drop writes the changes, all in one swap.
pub struct Ini {
    path: PathBuf,
    lines: RefCell<Vec<String>>,
    before: String,
    write: bool,
    memory: bool,
    _lock: Option<Lock>,
}

impl Ini {
    pub fn open(path: &Path, write: bool) -> Option<Ini> {
        let kept = MEMORY.lock().ok().and_then(|m| m.clone());
        let memory = kept.is_some();
        // A read waits for the swap of another window too, else it can see no file.
        let lock = (!memory).then(|| Lock::take(path));
        let text = match kept {
            Some(t) => t,
            None => read(path)?,
        };
        Some(Ini { path: path.to_path_buf(), lines: RefCell::new(text.lines().map(str::to_string).collect()), before: text, write, memory, _lock: lock })
    }

    pub fn get(&self, name: &str) -> Option<String> {
        self.lines.borrow().iter().find_map(|l| l.split_once('=').filter(|(k, _)| k.trim() == name).map(|(_, v)| v.to_string()))
    }

    pub fn set(&self, name: &str, value: &str) {
        let line = format!("{name}={value}");
        let mut lines = self.lines.borrow_mut();
        match lines.iter_mut().find(|l| l.split_once('=').is_some_and(|(k, _)| k.trim() == name)) {
            Some(l) => *l = line,
            None => lines.push(line),
        }
    }

    pub fn text(&self, name: &str) -> Option<String> {
        self.get(name).map(|v| unescape_field(&v))
    }

    pub fn set_text(&self, name: &str, v: &str) {
        self.set(name, &escape_field(v));
    }

    /// A list is one value: its items, escaped, with a tab between them.
    pub fn list(&self, name: &str) -> Vec<String> {
        self.get(name).unwrap_or_default().split('\t').filter(|s| !s.is_empty()).map(unescape_field).collect()
    }

    pub fn set_list(&self, name: &str, v: &[String]) {
        self.set(name, &v.iter().map(|s| escape_field(s)).collect::<Vec<_>>().join("\t"));
    }
}

impl Drop for Ini {
    fn drop(&mut self) {
        if !self.write {
            return;
        }
        let mut text = self.lines.borrow().join("\r\n");
        if !text.is_empty() {
            text.push_str("\r\n");
        }
        if self.memory {
            keep_in_memory(text);
        } else if text != self.before && crate::session::write_atomic(&self.path, text.as_bytes()).is_err() {
            keep_in_memory(text); // the stick went read-only: go on with what we have
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("renotepad_ini_{name}_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        d.join(FILE)
    }

    #[test]
    fn any_text_comes_back_and_unknown_lines_stay() {
        let p = temp("text");
        std::fs::write(&p, "; my notes\r\n[x]\r\nfuture=1\r\niZoom=90").unwrap();
        let odd = " a=b\\t\t\"x\"\r\n\u{65E5}\u{1F600}; ";
        let files = vec![r"C:\new\tab.txt".to_string(), "D:\\\u{4E2D}=\\a b.md".to_string()];
        {
            let k = Ini::open(&p, true).unwrap();
            k.set_text("searchString", odd);
            k.set_list("RecentFiles", &files);
            k.set("iZoom", "150");
        }
        let k = Ini::open(&p, false).unwrap();
        assert_eq!(k.text("searchString").as_deref(), Some(odd));
        assert_eq!(k.list("RecentFiles"), files);
        assert_eq!(k.get("iZoom").as_deref(), Some("150"));
        assert_eq!(k.get("none"), None);
        drop(k);
        let raw = std::fs::read_to_string(&p).unwrap();
        assert!(raw.starts_with("; my notes\r\n[x]\r\nfuture=1\r\niZoom=150\r\n"), "{raw}");
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }

    #[test]
    fn an_empty_or_utf16_file_works_and_a_read_writes_nothing() {
        let p = temp("empty");
        std::fs::write(&p, b"").unwrap();
        assert_eq!(Ini::open(&p, false).unwrap().get("iZoom"), None);
        assert_eq!(std::fs::read(&p).unwrap(), b"");
        let utf16: Vec<u8> = [0xFFu8, 0xFE].into_iter().chain("fWrap=1\r\n".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        std::fs::write(&p, utf16).unwrap();
        assert_eq!(Ini::open(&p, false).unwrap().get("fWrap").as_deref(), Some("1"));
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }

    /// Windows that write at the same time lose no value of each other.
    #[test]
    fn parallel_writers_keep_all_values() {
        let p = temp("parallel");
        std::fs::write(&p, b"").unwrap();
        std::thread::scope(|s| {
            for t in 0..4 {
                let p = &p;
                s.spawn(move || (0..10).for_each(|i| Ini::open(p, true).unwrap().set(&format!("v{t}_{i}"), "1")));
            }
        });
        let k = Ini::open(&p, false).unwrap();
        assert!((0..4).all(|t| (0..10).all(|i| k.get(&format!("v{t}_{i}")).is_some())));
        drop(k);
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }
}
