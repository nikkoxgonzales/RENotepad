//! Taskbar jump list: RENotepad's own AppUserModelID, and bringing over the
//! files pinned to Notepad's jump list and the files in its Recent list.
//!
//! Windows has no public API for pinning. The shell's own AutomaticDestinationList
//! object (undocumented, the one Explorer uses) can read and pin; its layout
//! here was probed on Windows 11 and is the one documented for Windows 10. A
//! changed layout would crash, so importing and pinning run in a child
//! process (`/ImportNotepadPins`, `/ImportNotepadRecent`, `/PinToJumpList file`,
//! `/ToggleJumpListPin file`, `/ListJumpListPins`), never in the editor.

use crate::{settings, wide};
use windows::core::{interface, IUnknown, IUnknown_Vtbl, Interface, BOOL, GUID, HRESULT, HSTRING, PCWSTR};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::Common::IObjectArray;
use windows::Win32::UI::Shell::{DestinationList, ICustomDestinationList, IShellItem, SHCreateItemFromParsingName, KDC_RECENT, SIGDN_DESKTOPABSOLUTEPARSING};
use windows_sys::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindow, PostMessageW, WM_APP};

/// Never change it: the taskbar button, the Start menu shortcut and the jump
/// list (pins included) all hang off this string.
pub const APP_ID: &str = "NikkoGonzales.RENotepad";

/// Notepad's jump lists: the Windows 11 app, then classic Notepad, whose ID is
/// its path with the known folder as a GUID (System32, Windows, SysWOW64).
const NOTEPAD_IDS: [&str; 4] = [
    "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App",
    "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\notepad.exe",
    "{F38BF404-1D43-42F2-9305-67DE0B28FC23}\\notepad.exe",
    "{D65231B0-B2F1-4857-A4CE-A8E7C6EA7D27}\\notepad.exe",
];

/// Posted to the main window when an import or a pin finishes (see run_async).
pub const WM_JUMPLIST_RESULT: u32 = WM_APP + 2;
/// Posted to the main window with the pinned files (see query_pins_async).
/// wParam = the generation it was asked with, lParam = Box<Option<Vec<String>>>.
pub const WM_JUMPLIST_PINS: u32 = WM_APP + 70;

pub fn set_app_id() {
    let id = wide(APP_ID);
    unsafe { windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(id.as_ptr()) };
}


#[interface("E9C5EF8D-FD41-4F72-BA87-EB03BAD5817C")]
unsafe trait IAutomaticDestinationList: IUnknown {
    fn initialize(&self, app_id: PCWSTR, lnk: PCWSTR, unused: PCWSTR) -> HRESULT;
    fn has_list(&self, has: *mut BOOL) -> HRESULT;
    /// kind 0 = pinned, 1 = recent, 2 = frequent.
    fn get_list(&self, kind: i32, max: i32, flags: i32, riid: *const GUID, list: *mut *mut core::ffi::c_void) -> HRESULT;
    fn add_usage_point(&self, item: *mut core::ffi::c_void) -> HRESULT;
    /// index -1 = pin at the end, -2 = unpin.
    fn pin_item(&self, item: *mut core::ffi::c_void, index: i32) -> HRESULT;
    /// S_OK + position when pinned, ERROR_NOT_FOUND otherwise.
    fn is_pinned(&self, item: *mut core::ffi::c_void, index: *mut i32) -> HRESULT;
}

const CLSID_AUTOMATIC_DESTINATION_LIST: GUID = GUID::from_u128(0xF0AE1542_F497_484B_A175_A20DB09144BA);

fn open(app_id: &str) -> windows::core::Result<IAutomaticDestinationList> {
    unsafe {
        let list: IAutomaticDestinationList = CoCreateInstance(&CLSID_AUTOMATIC_DESTINATION_LIST, None, CLSCTX_INPROC_SERVER)?;
        let id = wide(app_id);
        list.initialize(PCWSTR(id.as_ptr()), PCWSTR::null(), PCWSTR::null()).ok()?;
        Ok(list)
    }
}

const PINNED: i32 = 0;
const RECENT: i32 = 1;

/// The paths in one list (PINNED or RECENT) of `app_id`'s jump list, in order.
fn items(app_id: &str, kind: i32) -> windows::core::Result<Vec<String>> {
    let list = open(app_id)?;
    unsafe {
        let mut has = BOOL(0);
        if list.has_list(&mut has).is_err() || !has.as_bool() {
            return Ok(Vec::new());
        }
        let mut raw = std::ptr::null_mut();
        list.get_list(kind, 1000, 1, &IObjectArray::IID, &mut raw).ok()?;
        let items = IObjectArray::from_raw(raw);
        let mut out = Vec::new();
        for i in 0..items.GetCount()? {
            let Ok(item) = items.GetAt::<IShellItem>(i) else { continue };
            let Ok(name) = item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING) else { continue };
            let path = name.to_string().unwrap_or_default();
            CoTaskMemFree(Some(name.0 as _));
            out.push(path);
        }
        Ok(out)
    }
}

/// What an import or a pin did. It travels as the child process's exit code.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Tally {
    /// Newly pinned to RENotepad.
    pub pinned: u32,
    /// Already pinned here.
    pub already: u32,
    /// Skipped: the file isn't there (moved, deleted, or its drive is offline).
    pub missing: u32,
}

impl Tally {
    /// 10 bits each: pinned, already, missing. The top two bits stay clear.
    pub fn code(&self) -> u32 {
        self.pinned.min(1023) | self.already.min(1023) << 10 | self.missing.min(1023) << 20
    }

    /// None for FAILED and for crash codes (NTSTATUS, high bit set), which
    /// a real result never has.
    pub fn from_code(code: u32) -> Option<Tally> {
        (code & 0xC000_0000 == 0).then_some(Tally { pinned: code & 1023, already: code >> 10 & 1023, missing: code >> 20 & 1023 })
    }
}

pub const FAILED: u32 = u32::MAX;

fn active_app_id() -> String {
    std::env::var("RENOTEPAD_PINS_TO").unwrap_or_else(|_| APP_ID.to_string())
}

fn target() -> windows::core::Result<IAutomaticDestinationList> {
    open(&active_app_id())
}

/// RAII COM STA initializer for any thread calling shell Jump List APIs.
struct ComGuard {
    should_uninit: bool,
}

impl ComGuard {
    fn init() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        // S_OK (0) and S_FALSE (1) both increment the thread's COM init count.
        // RPC_E_CHANGED_MODE means COM is already initialized as MTA on this thread.
        ComGuard { should_uninit: hr.is_ok() }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe { CoUninitialize() };
        }
    }
}

/// Registers the shell's Known Recent category (`KDC_RECENT`) on `app_id`'s
/// taskbar Jump List so Windows displays RENotepad's Recent files (and lets
/// users pin any Recent entry natively from the taskbar).
fn ensure_recent_category(app_id: &str) -> windows::core::Result<()> {
    use std::sync::{Mutex, OnceLock};
    static REGISTERED: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
    let lock = REGISTERED.get_or_init(|| Mutex::new(Vec::new()));
    ensure_recent_once(lock, app_id, |app_id| unsafe {
        let cdl: ICustomDestinationList = CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)?;
        let id = wide(app_id);
        cdl.SetAppID(PCWSTR(id.as_ptr()))?;
        let mut max_slots = 0u32;
        let _removed: IObjectArray = cdl.BeginList(&mut max_slots)?;
        cdl.AppendKnownCategory(KDC_RECENT)?;
        cdl.CommitList()?;
        Ok(())
    })
}

/// Runs registrar for app_id at most once across concurrent callers. The lock
/// is held across the check, the registrar, and recording success, so two
/// threads can never interleave a registration sequence.
fn ensure_recent_once(
    seen: &std::sync::Mutex<Vec<String>>,
    app_id: &str,
    registrar: impl FnOnce(&str) -> windows::core::Result<()>,
) -> windows::core::Result<()> {
    let mut guard = seen.lock().map_err(|_| windows::core::Error::empty())?;
    if guard.iter().any(|s| s.eq_ignore_ascii_case(app_id)) {
        return Ok(());
    }
    registrar(app_id)?;
    guard.push(app_id.to_string());
    Ok(())
}

/// Pins `path` at the end of `list` unless it's already there or gone.
fn pin_into(list: &IAutomaticDestinationList, path: &str, tally: &mut Tally) -> windows::core::Result<()> {
    if !std::path::Path::new(path).is_file() {
        tally.missing += 1;
        return Ok(());
    }
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
        let mut at = 0;
        if list.is_pinned(item.as_raw(), &mut at).is_ok() {
            tally.already += 1;
        } else {
            list.pin_item(item.as_raw(), -1).ok()?;
            tally.pinned += 1;
        }
    }
    Ok(())
}

/// Pins every file pinned in Notepad's jump lists to RENotepad's, in Notepad's
/// order, at the end of what RENotepad already has. Files that no longer exist
/// are skipped: a pin to them would only open a "can't find" box. Notepad's
/// lists are only read. Test hooks: RENOTEPAD_PINS_FROM / RENOTEPAD_PINS_TO
/// replace the source IDs and the target ID.
pub fn import_notepad_pins() -> windows::core::Result<Tally> {
    let target = target()?;
    let mut tally = Tally::default();
    for path in notepad_items(PINNED) {
        pin_into(&target, &path, &mut tally)?;
    }
    Ok(tally)
}

/// One list of every Notepad's jump list, without duplicates, the Windows 11
/// app's first. Test hook: RENOTEPAD_PINS_FROM replaces the source IDs.
fn notepad_items(kind: i32) -> Vec<String> {
    let from = std::env::var("RENOTEPAD_PINS_FROM").ok();
    let sources: Vec<&str> = match &from {
        Some(f) => f.split(';').collect(),
        None => NOTEPAD_IDS.to_vec(),
    };
    let mut out: Vec<String> = Vec::new();
    for source in sources {
        // A Notepad that was never installed or never used has no list.
        let Ok(list) = items(source, kind) else { continue };
        for path in list {
            if !out.iter().any(|o| o.eq_ignore_ascii_case(&path)) {
                out.push(path);
            }
        }
    }
    out
}

/// Adds the files in Notepad's Recent jump list to File › Recent files, below
/// RENotepad's own (`/ImportNotepadRecent`, run once at the first start). Files
/// that no longer exist are skipped. Returns how many were added. Ceiling: the
/// two Notepads' lists are joined one after the other, not by date.
pub fn import_notepad_recent() -> u32 {
    let found: Vec<String> = notepad_items(RECENT).into_iter().filter(|p| std::path::Path::new(p).is_file()).collect();
    let before = settings::recent();
    let after = settings::merge_recent(&before, &found);
    settings::set_recent(&after);
    (after.len() - before.len().min(after.len())) as u32
}

/// Pins one file to RENotepad's jump list (`/PinToJumpList file`). With
/// "Show recently opened items" off, Windows lists no recent files to pin
/// from, so this is the way in.
pub fn pin_file(path: &str) -> windows::core::Result<Tally> {
    let mut tally = Tally::default();
    pin_into(&target()?, path, &mut tally)?;
    Ok(tally)
}

/// What `/ToggleJumpListPin file` did. It travels as the child process's exit code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinToggle {
    /// It was not pinned. Now it is, at the end of the list.
    Pinned = 1,
    /// It was pinned. Now it is not.
    Unpinned = 2,
    /// The file is not there. Nothing changed.
    Missing = 3,
}

impl PinToggle {
    pub fn code(self) -> u32 {
        self as u32
    }

    /// None for FAILED, crash codes and any other code.
    pub fn from_code(code: u32) -> Option<PinToggle> {
        match code {
            1 => Some(PinToggle::Pinned),
            2 => Some(PinToggle::Unpinned),
            3 => Some(PinToggle::Missing),
            _ => None,
        }
    }
}

/// Pins `path` when it is not pinned, and unpins it when it is
/// (`/ToggleJumpListPin file`).
pub fn toggle_pin(path: &str) -> windows::core::Result<PinToggle> {
    toggle_in(&target()?, path)
}

fn toggle_in(list: &IAutomaticDestinationList, path: &str) -> windows::core::Result<PinToggle> {
    if !std::path::Path::new(path).is_file() {
        return Ok(PinToggle::Missing);
    }
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
        let mut at = 0;
        if list.is_pinned(item.as_raw(), &mut at).is_ok() {
            list.pin_item(item.as_raw(), -2).ok()?;
            Ok(PinToggle::Unpinned)
        } else {
            list.pin_item(item.as_raw(), -1).ok()?;
            Ok(PinToggle::Pinned)
        }
    }
}

/// Writes the paths pinned to RENotepad's jump list, one for each line
/// (`/ListJumpListPins`). Returns the exit code: 0, or FAILED.
pub fn write_pinned(out: &mut impl std::io::Write) -> u32 {
    let Ok(paths) = items(&active_app_id(), PINNED) else { return FAILED };
    for p in paths {
        if writeln!(out, "{p}").is_err() {
            return FAILED;
        }
    }
    if out.flush().is_err() { FAILED } else { 0 }
}

/// The key of a path in the editor's set of pinned files. The shell and the
/// editor can write one path in different forms: no `\\?\` prefix,
/// backslashes only, lowercase.
pub fn pin_key(path: &str) -> String {
    let p = path.strip_prefix(r"\\?\").unwrap_or(path);
    p.replace('/', "\\").to_lowercase()
}

/// Puts the outcome of a toggle of `path` into the set of pinned keys.
pub fn apply_toggle(pinned: &mut std::collections::HashSet<String>, path: &str, outcome: Option<PinToggle>) {
    match outcome {
        Some(PinToggle::Pinned) => {
            pinned.insert(pin_key(path));
        }
        Some(PinToggle::Unpinned) => {
            pinned.remove(&pin_key(path));
        }
        Some(PinToggle::Missing) | None => {}
    }
}

/// The status bar text for a toggle. `was_pinned` is what the editor
/// showed before the click: it selects the failure text.
pub fn toggle_message(tr: &crate::i18n::Strings, was_pinned: bool, outcome: Option<PinToggle>) -> &'static str {
    match outcome {
        Some(PinToggle::Pinned) => tr.msg_pin_done,
        Some(PinToggle::Unpinned) => tr.msg_unpin_done,
        Some(PinToggle::Missing) => tr.msg_pin_save_first,
        None if was_pinned => tr.msg_unpin_failed,
        None => tr.msg_pin_failed,
    }
}

/// The set of pinned keys from the lines that `/ListJumpListPins` wrote.
pub fn parse_pinned(text: &str) -> std::collections::HashSet<String> {
    text.lines().map(str::trim).filter(|l| !l.is_empty()).map(pin_key).collect()
}

/// What a WM_JUMPLIST_RESULT is about (its wParam).
pub const IMPORT: usize = 0;
pub const PIN: usize = 1;
pub const IMPORT_RECENT: usize = 2;
/// lParam is a PinToggle code.
pub const TOGGLE: usize = 3;

/// Runs `RENotepad.exe /ListJumpListPins` and posts WM_JUMPLIST_PINS with
/// the pinned keys, or None when the child failed. It always posts, so the
/// caller can clear its "query running" flag.
pub fn query_pins_async(hwnd: HWND, generation: usize) {
    let target = hwnd as usize;
    std::thread::spawn(move || {
        let keys = run_child_output(&["/ListJumpListPins".to_string()]).map(|t| parse_pinned(&t));
        let ptr = Box::into_raw(Box::new(keys));
        if unsafe { PostMessageW(target as HWND, WM_JUMPLIST_PINS, generation as WPARAM, ptr as LPARAM) } == 0 {
            drop(unsafe { Box::from_raw(ptr) }); // the window is gone
        }
    });
}

/// Runs `RENotepad.exe <args>` and posts WM_JUMPLIST_RESULT (wParam = `what`,
/// lParam = exit code, FAILED if it crashed, hung or couldn't start).
pub fn run_async(hwnd: HWND, what: usize, args: Vec<String>) {
    let target = hwnd as usize;
    std::thread::spawn(move || {
        let code = run_child(&args).unwrap_or(FAILED);
        unsafe {
            if IsWindow(target as HWND) != 0 {
                PostMessageW(target as HWND, WM_JUMPLIST_RESULT, what as WPARAM, code as LPARAM);
            }
        }
    });
}

fn run_child(args: &[String]) -> Option<u32> {
    let mut child = std::process::Command::new(std::env::current_exe().ok()?).args(args).spawn().ok()?;
    wait_child(&mut child)
}

/// The child's stdout when it exits with 0 in time.
fn run_child_output(args: &[String]) -> Option<String> {
    use std::io::Read;
    use std::process::Stdio;
    let mut child = std::process::Command::new(std::env::current_exe().ok()?)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut pipe = child.stdout.take()?;
    // Read on another thread: a full pipe would block the child.
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        pipe.read_to_string(&mut s).ok().map(|_| s)
    });
    let code = wait_child(&mut child);
    let text = reader.join().ok().flatten();
    (code == Some(0)).then_some(text).flatten()
}

/// Waits up to 30 s for the child, then kills it. None when it hung or crashed.
fn wait_child(child: &mut std::process::Child) -> Option<u32> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        if let Some(status) = child.try_wait().ok()? {
            return status.code().map(|c| c as u32);
        }
        if std::time::Instant::now() > deadline {
            let _ = child.kill();
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}


/// Adds path to RENotepad taskbar Jump List Recent category using
/// ICustomDestinationList (KDC_RECENT), IAutomaticDestinationList::add_usage_point,
/// and SHAddToRecentDocs(SHARD_APPIDINFOLINK). Safe to call on any thread.
pub fn add_recent(path: &str) {
    if !std::path::Path::new(path).is_file() {
        return;
    }
    // In test mode (RENOTEPAD_KEY set), never pollute the real user's Jump List
    // unless RENOTEPAD_PINS_TO explicitly targets a throwaway test AppID.
    if settings::is_test_mode() && std::env::var("RENOTEPAD_PINS_TO").is_err() {
        return;
    }
    let _com = ComGuard::init();
    let app_id = active_app_id();
    let _ = ensure_recent_category(&app_id);
    let _ = add_usage_point(&app_id, path);
    if add_recent_link(&app_id, path).is_err() && app_id == APP_ID {
        let p = wide(path);
        unsafe {
            windows_sys::Win32::UI::Shell::SHAddToRecentDocs(
                windows_sys::Win32::UI::Shell::SHARD_PATHW as u32,
                p.as_ptr().cast(),
            );
        }
    }
}

/// Seeds existing historical recent files into the Jump List Recent category
/// in reverse order so the most-recently-opened file appears at the top.
pub fn seed_recent(paths: &[String]) {
    if settings::is_test_mode() && std::env::var("RENOTEPAD_PINS_TO").is_err() {
        return;
    }
    let _com = ComGuard::init();
    let app_id = active_app_id();
    let _ = ensure_recent_category(&app_id);
    for path in paths.iter().rev() {
        if std::path::Path::new(path).is_file() {
            let _ = add_usage_point(&app_id, path);
            let _ = add_recent_link(&app_id, path);
        }
    }
}

fn add_usage_point(app_id: &str, path: &str) -> windows::core::Result<()> {
    let list = open(app_id)?;
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
        list.add_usage_point(item.as_raw()).ok()?;
    }
    Ok(())
}

fn add_recent_link(app_id_str: &str, path: &str) -> windows::core::Result<()> {
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
    use windows::Win32::UI::Shell::{IShellLinkW, SHAddToRecentDocs, SHARD_APPIDINFOLINK, ShellLink};

    let exe = std::env::current_exe().map_err(|_| windows::core::Error::empty())?;
    let title = std::path::Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string());
    let args = format!("\"{path}\"");

    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(exe.as_os_str()))?;
        link.SetArguments(&HSTRING::from(&args))?;
        link.SetDescription(&HSTRING::from(path))?;
        let _ = link.SetIconLocation(&HSTRING::from(exe.as_os_str()), 0);

        let pkey_title = PROPERTYKEY {
            fmtid: GUID::from_u128(0xF29F85E0_4FF9_1068_AB91_08002B27B3D9),
            pid: 2,
        };
        let store: IPropertyStore = link.cast()?;
        let prop = PROPVARIANT::from(title.as_str());
        store.SetValue(&pkey_title, &prop)?;
        store.Commit()?;

        #[repr(C)]
        struct ShardAppIdInfoLinkW {
            psl: *mut core::ffi::c_void,
            psz_app_id: PCWSTR,
        }
        let app_id = wide(app_id_str);
        let info = ShardAppIdInfoLinkW {
            psl: link.as_raw(),
            psz_app_id: PCWSTR(app_id.as_ptr()),
        };
        SHAddToRecentDocs(SHARD_APPIDINFOLINK.0 as u32, Some((&info as *const ShardAppIdInfoLinkW).cast()));
        drop(link);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads only. Run on a PC that used Notepad:
    /// `cargo test notepad_recent -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn notepad_recent_lists_paths() {
        unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED).ok().unwrap() };
        let list = notepad_items(RECENT);
        println!("{} recent: {list:#?}", list.len());
        assert!(list.iter().all(|p| p.contains('\\')));
    }

    #[test]
    fn exit_code_round_trips() {
        for t in [
            Tally::default(),
            Tally { pinned: 4, already: 0, missing: 0 },
            Tally { pinned: 2, already: 3, missing: 4 },
            Tally { pinned: 1023, already: 1023, missing: 1023 },
        ] {
            assert_eq!(Tally::from_code(t.code()), Some(t));
        }
        assert_eq!(Tally::from_code(FAILED), None);
        assert_eq!(Tally::from_code(0xC000_0005), None); // access violation
    }

    #[test]
    fn toggle_code_round_trips() {
        for t in [PinToggle::Pinned, PinToggle::Unpinned, PinToggle::Missing] {
            assert_eq!(PinToggle::from_code(t.code()), Some(t));
        }
        assert_eq!(PinToggle::from_code(0), None);
        assert_eq!(PinToggle::from_code(FAILED), None);
        assert_eq!(PinToggle::from_code(0xC000_0005), None);
    }

    #[test]
    fn pin_key_normalizes_case_slashes_and_long_prefix() {
        let k = pin_key(r"C:\Notes\Todo.TXT");
        assert_eq!(k, r"c:\notes\todo.txt");
        assert_eq!(pin_key("C:/Notes/Todo.txt"), k);
        assert_eq!(pin_key(r"\\?\C:\NOTES\todo.txt"), k);
        assert_eq!(pin_key(r"D:\Ünïcode\Ä.md"), r"d:\ünïcode\ä.md");
    }

    #[test]
    fn apply_toggle_inserts_and_removes_by_key() {
        let mut set = std::collections::HashSet::new();
        apply_toggle(&mut set, r"C:\A\File.txt", Some(PinToggle::Pinned));
        assert!(set.contains(r"c:\a\file.txt"));
        // Same file, other spelling: still one entry.
        apply_toggle(&mut set, "c:/a/FILE.txt", Some(PinToggle::Pinned));
        assert_eq!(set.len(), 1);
        // Missing and failed leave the set alone.
        apply_toggle(&mut set, r"C:\A\File.txt", Some(PinToggle::Missing));
        apply_toggle(&mut set, r"C:\A\File.txt", None);
        assert_eq!(set.len(), 1);
        apply_toggle(&mut set, r"C:\a\file.TXT", Some(PinToggle::Unpinned));
        assert!(set.is_empty());
    }

    #[test]
    fn toggle_message_follows_the_outcome() {
        let tr = crate::i18n::strings_for(crate::i18n::Lang::En);
        assert_eq!(toggle_message(tr, false, Some(PinToggle::Pinned)), tr.msg_pin_done);
        assert_eq!(toggle_message(tr, true, Some(PinToggle::Unpinned)), tr.msg_unpin_done);
        assert_eq!(toggle_message(tr, false, Some(PinToggle::Missing)), tr.msg_pin_save_first);
        assert_eq!(toggle_message(tr, false, None), tr.msg_pin_failed);
        assert_eq!(toggle_message(tr, true, None), tr.msg_unpin_failed);
    }

    #[test]
    fn parse_pinned_reads_one_path_per_line() {
        let set = parse_pinned("C:\\A\\One.txt\r\n\r\nC:/B/two.md\n");
        assert_eq!(set.len(), 2);
        assert!(set.contains(r"c:\a\one.txt") && set.contains(r"c:\b\two.md"));
        assert!(parse_pinned("").is_empty());
    }

    #[test]
    fn concurrent_ensure_recent_once_registers_single_entry() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::{Arc, Mutex};
        let seen = Arc::new(Mutex::new(Vec::new()));
        let calls = Arc::new(AtomicUsize::new(0));
        let mut threads = Vec::new();
        for _ in 0..8 {
            let seen = Arc::clone(&seen);
            let calls = Arc::clone(&calls);
            threads.push(std::thread::spawn(move || {
                ensure_recent_once(&seen, "Test.AppID", |_| {
                    calls.fetch_add(1, Ordering::SeqCst);
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    Ok(())
                })
            }));
        }
        for t in threads {
            assert!(t.join().unwrap().is_ok());
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1, "registrar must run once under concurrency");
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn ensure_recent_once_retries_after_registrar_failure() {
        use std::sync::Mutex;
        let seen = Mutex::new(Vec::new());
        assert!(ensure_recent_once(&seen, "Test.AppID", |_| Err(windows::core::Error::empty())).is_err());
        assert!(seen.lock().unwrap().is_empty(), "a failed registration must not be recorded");
        assert!(ensure_recent_once(&seen, "Test.AppID", |_| Ok(())).is_ok());
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn add_recent_and_pin_historical_item_with_test_app_id() {
        let stamp = format!("{}_{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis());
        let test_id = format!("RENotepad.UnitTest.JL.{stamp}");
        let dir = std::env::temp_dir().join(format!("renotepad-jl-unit-{stamp}"));
        let _ = std::fs::create_dir_all(&dir);
        let f1 = dir.join("history_one.txt");
        let f2 = dir.join("history_two.txt");
        std::fs::write(&f1, "one").unwrap();
        std::fs::write(&f2, "two").unwrap();
        let p1 = f1.to_string_lossy().into_owned();
        let p2 = f2.to_string_lossy().into_owned();

        let _com = ComGuard::init();
        assert!(ensure_recent_category(&test_id).is_ok());
        assert!(add_usage_point(&test_id, &p1).is_ok());
        assert!(add_usage_point(&test_id, &p2).is_ok());

        let recent = items(&test_id, RECENT).unwrap_or_default();
        let norm = |p: &str| {
            std::fs::canonicalize(p)
                .map(|c| c.to_string_lossy().into_owned())
                .unwrap_or_else(|_| p.to_string())
        };
        let n1 = norm(&p1);
        let n2 = norm(&p2);
        assert!(recent.iter().any(|r| norm(r).eq_ignore_ascii_case(&n1)), "expected {n1} in recent: {recent:?}");
        assert!(recent.iter().any(|r| norm(r).eq_ignore_ascii_case(&n2)), "expected {n2} in recent: {recent:?}");

        // Pin a historical item into PINNED.
        let list = open(&test_id).unwrap();
        let mut tally = Tally::default();
        pin_into(&list, &p1, &mut tally).unwrap();
        assert_eq!(tally.pinned, 1);
        let pinned = items(&test_id, PINNED).unwrap_or_default();
        assert!(pinned.iter().any(|r| norm(r).eq_ignore_ascii_case(&n1)), "expected {n1} in pinned: {pinned:?}");

        // Toggle: pinned -> unpinned -> pinned again; a missing file -> Missing.
        assert_eq!(toggle_in(&list, &p1).unwrap(), PinToggle::Unpinned);
        let pinned = items(&test_id, PINNED).unwrap_or_default();
        assert!(!pinned.iter().any(|r| norm(r).eq_ignore_ascii_case(&n1)), "expected {n1} unpinned: {pinned:?}");
        assert_eq!(toggle_in(&list, &p2).unwrap(), PinToggle::Pinned);
        assert_eq!(toggle_in(&list, &p2).unwrap(), PinToggle::Unpinned);
        let gone = dir.join("gone.txt").to_string_lossy().into_owned();
        assert_eq!(toggle_in(&list, &gone).unwrap(), PinToggle::Missing);
        assert!(items(&test_id, PINNED).unwrap_or_default().is_empty(), "the test list must end empty");

        // Cleanup test AutomaticDestinations file.
        if let Ok(appdata) = std::env::var("APPDATA") {
            let mut c = u64::MAX;
            for u in test_id.to_uppercase().encode_utf16() {
                for b in u.to_le_bytes() {
                    c ^= b as u64;
                    for _ in 0..8 {
                        c = if (c & 1) != 0 { (c >> 1) ^ 0x92C6_4265_D321_39A4 } else { c >> 1 };
                    }
                }
            }
            let ad = std::path::PathBuf::from(appdata)
                .join(r"Microsoft\Windows\Recent\AutomaticDestinations")
                .join(format!("{c:x}.automaticDestinations-ms"));
            let _ = std::fs::remove_file(ad);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
