//! Setup: RENotepad.exe installs and uninstalls itself, so the release's
//! `RENotepad-<version>-setup.exe` is a plain copy of the editor exe (#101).
//! No Inno Setup, no embedded payload, no PE overlay and no shell child
//! process: files with std::fs, the registry with Reg*W, shortcuts with
//! IShellLinkW + IPropertyStore + IPersistFile.
//!
//! Setup runs when the exe's file name contains "-setup" (also a browser's
//! "...-setup (1).exe") or the command line has /Setup or /Install. Uninstall
//! runs with /Uninstall. Keys, values, flags and exit codes are the ones of the
//! Inno Setup script that this replaces, so update.rs, winget and Windows
//! Settings see the same install.
//!
//! Exit codes: 0 done, 1 failed, 2 cancelled (also a declined UAC prompt).
//!
//! Test hooks: RENOTEPAD_SETUP_ROOT puts every registry write under
//! HKCU\<root>\User or HKCU\<root>\Machine. RENOTEPAD_SETUP_LINKS puts the
//! shortcuts under <dir>\Programs and <dir>\Desktop. RENOTEPAD_SETUP_GHOST=1
//! shows the Setup dialog see-through and inactive, for PrintWindow.
//! RENOTEPAD_KEY (settings.rs) moves the theme, language and pins marker.

use crate::{dialogs, i18n, jumplist, settings, theme, wide};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_CANCELLED, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{DrawTextW, GetDC, MapWindowPoints, ReleaseDC, SelectObject, DT_CALCRECT, DT_EDITCONTROL, DT_NOPREFIX, DT_WORDBREAK, HFONT};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FileDispositionInfo, FileDispositionInfoEx, FileRenameInfo, MoveFileExW, SetFileInformationByHandle, DELETE, FILE_RENAME_INFO,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, MOVEFILE_DELAY_UNTIL_REBOOT, OPEN_EXISTING, SYNCHRONIZE,
};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteKeyW, RegDeleteTreeW, RegDeleteValueW, RegEnumValueW, RegGetValueW, RegOpenKeyExW, RegQueryInfoKeyW,
    RegSetValueExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
    RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows_sys::Win32::UI::Shell::{ShellExecuteW, SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const EXE: &str = "RENotepad.exe";
const APP_NAME: &str = "RENotepad";
const PUBLISHER: &str = "Nikko Gonzales";
const URL: &str = "https://github.com/nikkoxgonzales/RENotepad";
/// Inno Setup's AppId + "_is1": update.rs, install.ps1 and winget read this key.
pub const UNINSTALL_KEY: &str = r"Microsoft\Windows\CurrentVersion\Uninstall\{9562D408-3BDB-4707-8F3C-5AD893972561}_is1";
const PROG_ID: &str = "RENotepad.txt";
const CAP_KEY: &str = r"Nikko Gonzales\RENotepad\Capabilities";
const DESCRIPTION: &str = "Windows 10's Notepad, reverse-engineered and rebuilt in Rust, with the Windows 11 look.";
const LICENSE: &str = include_str!("../LICENSE");
/// Files an Inno Setup install left in the app folder.
const INNO_FILES: [&str; 3] = ["unins000.exe", "unins000.dat", "unins000.msg"];
/// Internal: the elevated copy does the machine part only.
const ELEVATED_FLAG: &str = "/ELEVATEDCHILD";

pub const EXIT_OK: i32 = 0;
pub const EXIT_FAILED: i32 = 1;
pub const EXIT_CANCELLED: i32 = 2;

// ---------------------------------------------------------------- command line

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Install,
    Uninstall,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    CurrentUser,
    AllUsers,
}

/// What the command line asks for. `exe` is the path of this exe; `args`
/// excludes it.
pub fn action(exe: &str, args: &[String]) -> Option<Action> {
    let has = |flag: &str| args.iter().any(|a| a.eq_ignore_ascii_case(flag));
    if has("/Uninstall") {
        return Some(Action::Uninstall);
    }
    if has("/Setup") || has("/Install") {
        return Some(Action::Install);
    }
    let name = exe.rsplit(['\\', '/']).next().unwrap_or(exe).to_ascii_lowercase();
    (name.ends_with(".exe") && name.contains("-setup")).then_some(Action::Install)
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Options {
    pub silent: bool,
    pub very_silent: bool,
    pub suppress_msgboxes: bool,
    pub scope: Option<Scope>,
    pub dir: Option<String>,
    /// /TASKS: exactly these, the rest off.
    pub tasks: Option<Vec<String>>,
    /// /MERGETASKS: on top of the defaults ("!name" turns one off).
    pub merge: Vec<String>,
    pub elevated_child: bool,
}

impl Options {
    pub fn interactive(&self) -> bool {
        !(self.silent || self.very_silent)
    }
}

fn task_list(v: &str) -> Vec<String> {
    v.trim()
        .trim_matches('"')
        .split(',')
        .filter_map(|t| {
            let t = t.trim().to_ascii_lowercase();
            let (neg, name) = match t.strip_prefix('!') {
                Some(n) => (true, n.trim_start_matches('*').to_string()),
                None => (false, t.trim_start_matches('*').to_string()),
            };
            (!name.is_empty()).then(|| if neg { format!("!{name}") } else { name })
        })
        .collect()
}

/// Inno Setup's flags. Unknown ones (/NORESTART, /SP-, /CLOSEAPPLICATIONS,
/// /LOG...) are accepted and ignored.
pub fn parse(args: &[String]) -> Options {
    let mut o = Options::default();
    for a in args {
        let (key, val) = match a.find('=') {
            Some(i) => (&a[..i], Some(&a[i + 1..])),
            None => (a.as_str(), None),
        };
        match (key.to_ascii_uppercase().as_str(), val) {
            ("/SILENT", None) => o.silent = true,
            ("/VERYSILENT", None) => o.very_silent = true,
            ("/SUPPRESSMSGBOXES", None) => o.suppress_msgboxes = true,
            ("/CURRENTUSER", None) => o.scope = Some(Scope::CurrentUser),
            ("/ALLUSERS", None) => o.scope = Some(Scope::AllUsers),
            ("/DIR", Some(v)) => {
                let v = v.trim().trim_matches('"').trim();
                if !v.is_empty() {
                    o.dir = Some(v.to_string());
                }
            }
            ("/TASKS", Some(v)) => o.tasks = Some(task_list(v)),
            ("/MERGETASKS", Some(v)) => o.merge.extend(task_list(v)),
            (k, None) if k == ELEVATED_FLAG => o.elevated_child = true,
            _ => {}
        }
    }
    o
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Tasks {
    pub desktop_icon: bool,
    pub import_pins: bool,
    pub edit_with: bool,
}

/// /TASKS replaces the defaults, /MERGETASKS changes them.
pub fn resolve_tasks(defaults: Tasks, tasks: Option<&[String]>, merge: &[String]) -> Tasks {
    let mut t = if tasks.is_some() { Tasks::default() } else { defaults };
    for name in tasks.unwrap_or(&[]).iter().chain(merge) {
        let (on, n) = match name.strip_prefix('!') {
            Some(n) => (false, n),
            None => (true, name.as_str()),
        };
        match n {
            "desktopicon" => t.desktop_icon = on,
            "importpins" => t.import_pins = on,
            "editwith" => t.edit_with = on,
            _ => {}
        }
    }
    t
}

/// The tasks remembered in the uninstall key (importpins never is: the marker decides).
fn task_string(t: &Tasks) -> String {
    let mut v = Vec::new();
    if t.desktop_icon {
        v.push("desktopicon");
    }
    if t.edit_with {
        v.push("editwith");
    }
    v.join(",")
}

/// One argument quoted for CommandLineToArgvW / the CRT.
pub fn quote_arg(a: &str) -> String {
    if !a.is_empty() && !a.contains([' ', '\t', '"']) {
        return a.to_string();
    }
    let mut out = String::from('"');
    let mut slashes = 0;
    for c in a.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(slashes * 2 + 1));
                out.push('"');
                slashes = 0;
            }
            _ => {
                out.push_str(&"\\".repeat(slashes));
                slashes = 0;
                out.push(c);
            }
        }
    }
    out.push_str(&"\\".repeat(slashes * 2));
    out.push('"');
    out
}

/// Lowercase, no \\?\ prefix, no trailing backslash: for comparing folders.
fn norm(p: &Path) -> String {
    let s = p.to_string_lossy();
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
    s.replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

/// Entry point from main.rs. None: run the editor.
pub fn dispatch() -> Option<i32> {
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    let exe = std::env::current_exe().ok()?;
    match action(&exe.to_string_lossy(), &args)? {
        Action::Install => Some(run_install(&args)),
        Action::Uninstall => Some(run_uninstall(&args)),
    }
}

// ---------------------------------------------------------------- registry

fn wbytes(s: &str) -> Vec<u8> {
    wide(s).iter().flat_map(|c| c.to_le_bytes()).collect()
}

fn reg_set(root: HKEY, key: &str, name: &str, kind: u32, data: &[u8]) -> Result<(), String> {
    unsafe {
        let k = wide(key);
        let mut h: HKEY = std::ptr::null_mut();
        let rc = RegCreateKeyExW(root, k.as_ptr(), 0, std::ptr::null(), REG_OPTION_NON_VOLATILE, KEY_WRITE, std::ptr::null(), &mut h, std::ptr::null_mut());
        if rc != 0 {
            return Err(format!("{key} (error {rc})"));
        }
        let n = wide(name);
        let rc = RegSetValueExW(h, n.as_ptr(), 0, kind, data.as_ptr(), data.len() as u32);
        RegCloseKey(h);
        if rc != 0 {
            return Err(format!("{key}\\{name} (error {rc})"));
        }
    }
    Ok(())
}

fn set_sz(root: HKEY, key: &str, name: &str, v: &str) -> Result<(), String> {
    reg_set(root, key, name, REG_SZ, &wbytes(v))
}

fn set_dword(root: HKEY, key: &str, name: &str, v: u32) -> Result<(), String> {
    reg_set(root, key, name, REG_DWORD, &v.to_le_bytes())
}

fn get_sz(root: HKEY, key: &str, name: &str) -> Option<String> {
    unsafe {
        let (k, n) = (wide(key), wide(name));
        let mut bytes = 0u32;
        if RegGetValueW(root, k.as_ptr(), n.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), std::ptr::null_mut(), &mut bytes) != 0 {
            return None;
        }
        let mut buf = vec![0u16; (bytes as usize).div_ceil(2) + 1];
        if RegGetValueW(root, k.as_ptr(), n.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut bytes) != 0 {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..len]))
    }
}

fn get_dword(root: HKEY, key: &str, name: &str) -> Option<u32> {
    unsafe {
        let (k, n) = (wide(key), wide(name));
        let mut v = 0u32;
        let mut bytes = 4u32;
        (RegGetValueW(root, k.as_ptr(), n.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), (&mut v as *mut u32).cast(), &mut bytes) == 0).then_some(v)
    }
}

fn delete_tree(root: HKEY, key: &str) {
    let k = wide(key);
    unsafe {
        RegDeleteTreeW(root, k.as_ptr());
        RegDeleteKeyW(root, k.as_ptr());
    }
}

fn delete_value(root: HKEY, key: &str, name: &str) {
    unsafe {
        let k = wide(key);
        let mut h: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(root, k.as_ptr(), 0, KEY_WRITE, &mut h) == 0 {
            let n = wide(name);
            RegDeleteValueW(h, n.as_ptr());
            RegCloseKey(h);
        }
    }
}

fn open_read(root: HKEY, key: &str) -> Option<HKEY> {
    let k = wide(key);
    let mut h: HKEY = std::ptr::null_mut();
    (unsafe { RegOpenKeyExW(root, k.as_ptr(), 0, KEY_READ, &mut h) } == 0).then_some(h)
}

#[cfg(test)]
fn key_exists(root: HKEY, key: &str) -> bool {
    open_read(root, key).map(|h| unsafe { RegCloseKey(h) }).is_some()
}

/// Inno Setup's uninsdeletekeyifempty: only a key with no subkeys and no values goes.
fn delete_if_empty(root: HKEY, key: &str) {
    let Some(h) = open_read(root, key) else { return };
    let (mut subkeys, mut values) = (0u32, 0u32);
    let rc = unsafe {
        RegQueryInfoKeyW(
            h,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
            &mut subkeys,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut values,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    unsafe { RegCloseKey(h) };
    if rc == 0 && subkeys == 0 && values == 0 {
        let k = wide(key);
        unsafe { RegDeleteKeyW(root, k.as_ptr()) };
    }
}

fn value_names(root: HKEY, key: &str) -> Vec<String> {
    let mut out = Vec::new();
    let Some(h) = open_read(root, key) else { return out };
    let mut buf = vec![0u16; 512];
    for i in 0.. {
        let mut len = buf.len() as u32;
        let rc = unsafe {
            RegEnumValueW(h, i, buf.as_mut_ptr(), &mut len, std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut())
        };
        if rc != 0 {
            break;
        }
        out.push(String::from_utf16_lossy(&buf[..len as usize]));
    }
    unsafe { RegCloseKey(h) };
    out
}

/// Where one scope's registry entries go.
struct Reg {
    root: HKEY,
    /// "Software", or the test root.
    prefix: String,
}

impl Reg {
    fn new(scope: Scope) -> Reg {
        match std::env::var("RENOTEPAD_SETUP_ROOT") {
            Ok(r) if !r.trim().is_empty() => {
                let leaf = if scope == Scope::AllUsers { "Machine" } else { "User" };
                Reg { root: HKEY_CURRENT_USER, prefix: format!(r"{}\{leaf}", r.trim()) }
            }
            _ => Reg { root: if scope == Scope::AllUsers { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER }, prefix: "Software".into() },
        }
    }

    fn key(&self, rel: &str) -> String {
        format!(r"{}\{rel}", self.prefix)
    }

    fn sz(&self, rel: &str, name: &str, v: &str) -> Result<(), String> {
        set_sz(self.root, &self.key(rel), name, v)
    }

    /// The folder of an existing install of this scope.
    fn install_location(&self) -> Option<PathBuf> {
        let loc = get_sz(self.root, &self.key(UNINSTALL_KEY), "InstallLocation")?;
        let loc = loc.trim().trim_end_matches('\\');
        (!loc.is_empty()).then(|| PathBuf::from(loc))
    }

    /// The tasks the last install chose (ours, else Inno Setup's).
    fn previous_tasks(&self) -> Option<Vec<String>> {
        let k = self.key(UNINSTALL_KEY);
        get_sz(self.root, &k, "SelectedTasks").or_else(|| get_sz(self.root, &k, "Inno Setup: Selected Tasks")).map(|s| task_list(&s))
    }
}

fn test_root() -> bool {
    std::env::var("RENOTEPAD_SETUP_ROOT").is_ok_and(|r| !r.trim().is_empty())
}

fn exts() -> impl Iterator<Item = &'static str> {
    crate::assoc::BUILTIN_EXTS.iter().copied()
}

fn write_registry(reg: &Reg, dir: &Path, exe: &Path, tasks: &Tasks) -> Result<(), String> {
    let exe_s = exe.to_string_lossy();
    let open_cmd = format!("\"{exe_s}\" \"%1\"");
    let icon = format!("{exe_s},0");
    let root = reg.root;

    reg.sz(&format!(r"Microsoft\Windows\CurrentVersion\App Paths\{EXE}"), "", &exe_s)?;

    let prog = format!(r"Classes\{PROG_ID}");
    reg.sz(&prog, "", i18n::tr().file_type_name)?;
    reg.sz(&prog, "AppUserModelID", jumplist::APP_ID)?;
    let file_icon = crate::assoc::file_icon(&exe_s);
    reg.sz(&format!(r"{prog}\DefaultIcon"), "", &file_icon)?;
    reg.sz(&format!(r"{prog}\shell\open\command"), "", &open_cmd)?;

    let app = format!(r"Classes\Applications\{EXE}");
    reg.sz(&app, "FriendlyAppName", APP_NAME)?;
    // The icon of the files after a pick in Open with. The app's own entry there
    // shows the icon of the exe.
    reg.sz(&format!(r"{app}\DefaultIcon"), "", &file_icon)?;
    reg.sz(&format!(r"{app}\shell\open\command"), "", &open_cmd)?;

    reg.sz(CAP_KEY, "ApplicationName", APP_NAME)?;
    reg.sz(CAP_KEY, "ApplicationIcon", &icon)?;
    reg.sz(CAP_KEY, "ApplicationDescription", DESCRIPTION)?;
    reg.sz("RegisteredApplications", APP_NAME, &format!(r"Software\{CAP_KEY}"))?;
    for e in exts() {
        reg.sz(&format!(r"Classes\.{e}\OpenWithProgids"), PROG_ID, "")?;
        reg.sz(&format!(r"Classes\Applications\{EXE}\SupportedTypes"), &format!(".{e}"), "")?;
        reg.sz(&format!(r"{CAP_KEY}\FileAssociations"), &format!(".{e}"), PROG_ID)?;
    }

    let edit_with = r"Classes\*\shell\RENotepad";
    if tasks.edit_with {
        reg.sz(edit_with, "", &i18n::tr().shell_edit_with.replace("{app}", APP_NAME))?;
        reg.sz(edit_with, "Icon", &icon)?;
        reg.sz(&format!(r"{edit_with}\command"), "", &open_cmd)?;
    } else {
        delete_tree(root, &reg.key(edit_with));
    }

    // A fresh key: drops what an Inno Setup install kept there (its
    // UninstallString pointed at unins000.exe).
    let un = reg.key(UNINSTALL_KEY);
    delete_tree(root, &un);
    let dir_s = format!("{}\\", dir.to_string_lossy().trim_end_matches('\\'));
    set_sz(root, &un, "DisplayName", APP_NAME)?;
    set_sz(root, &un, "DisplayVersion", env!("CARGO_PKG_VERSION"))?;
    set_sz(root, &un, "Publisher", PUBLISHER)?;
    set_sz(root, &un, "DisplayIcon", &exe_s)?;
    set_sz(root, &un, "InstallLocation", &dir_s)?;
    set_sz(root, &un, "UninstallString", &format!("\"{exe_s}\" /Uninstall"))?;
    set_sz(root, &un, "QuietUninstallString", &format!("\"{exe_s}\" /Uninstall /VERYSILENT"))?;
    set_sz(root, &un, "URLInfoAbout", URL)?;
    set_sz(root, &un, "HelpLink", &format!("{URL}/issues"))?;
    set_sz(root, &un, "URLUpdateInfo", &format!("{URL}/releases"))?;
    set_sz(root, &un, "SelectedTasks", &task_string(tasks))?;
    set_dword(root, &un, "NoModify", 1)?;
    set_dword(root, &un, "NoRepair", 1)?;
    let kb = std::fs::metadata(exe).map(|m| m.len() / 1024).unwrap_or(0) as u32 + 2;
    set_dword(root, &un, "EstimatedSize", kb)?;
    let mut t: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    set_sz(root, &un, "InstallDate", &format!("{:04}{:02}{:02}", t.wYear, t.wMonth, t.wDay))?;
    Ok(())
}

fn remove_registry(reg: &Reg) {
    let root = reg.root;
    delete_tree(root, &reg.key(&format!(r"Microsoft\Windows\CurrentVersion\App Paths\{EXE}")));
    // Also the types added later in Settings > File associations (assoc.rs).
    let mut types: Vec<String> = exts().map(|e| format!(".{e}")).collect();
    for v in value_names(root, &reg.key(&format!(r"{CAP_KEY}\FileAssociations"))) {
        if v.starts_with('.') && !types.iter().any(|t| t.eq_ignore_ascii_case(&v)) {
            types.push(v);
        }
    }
    for t in &types {
        let ext_key = reg.key(&format!(r"Classes\{t}"));
        let owp = format!(r"{ext_key}\OpenWithProgids");
        delete_value(root, &owp, PROG_ID);
        delete_if_empty(root, &owp);
        delete_if_empty(root, &ext_key);
    }
    delete_tree(root, &reg.key(&format!(r"Classes\{PROG_ID}")));
    delete_tree(root, &reg.key(&format!(r"Classes\Applications\{EXE}")));
    delete_tree(root, &reg.key(r"Classes\*\shell\RENotepad"));
    delete_tree(root, &reg.key(r"Nikko Gonzales\RENotepad"));
    delete_if_empty(root, &reg.key("Nikko Gonzales"));
    delete_value(root, &reg.key("RegisteredApplications"), APP_NAME);
    delete_tree(root, &reg.key(UNINSTALL_KEY));
}

/// "Offered once, checked or not": the pins question is asked once per user.
fn pins_marker_set() -> bool {
    get_dword(HKEY_CURRENT_USER, &settings::key_path(), "fNotepadPinsImported").is_some()
}

fn set_pins_marker() {
    let _ = set_dword(HKEY_CURRENT_USER, &settings::key_path(), "fNotepadPinsImported", 1);
}

// ---------------------------------------------------------------- folders and shortcuts

fn known_folder(id: &windows_sys::core::GUID) -> Option<PathBuf> {
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::SHGetKnownFolderPath;
    unsafe {
        let mut p: *mut u16 = std::ptr::null_mut();
        let hr = SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut p);
        let out = if hr == 0 && !p.is_null() {
            let mut n = 0;
            while *p.add(n) != 0 {
                n += 1;
            }
            Some(PathBuf::from(String::from_utf16_lossy(std::slice::from_raw_parts(p, n))))
        } else {
            None
        };
        CoTaskMemFree(p as *const _);
        out
    }
}

fn default_dir(scope: Scope) -> PathBuf {
    use windows_sys::Win32::UI::Shell::{FOLDERID_ProgramFiles, FOLDERID_UserProgramFiles};
    let base = match scope {
        Scope::CurrentUser => known_folder(&FOLDERID_UserProgramFiles)
            .unwrap_or_else(|| PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("Programs")),
        Scope::AllUsers => known_folder(&FOLDERID_ProgramFiles).unwrap_or_else(|| PathBuf::from(r"C:\Program Files")),
    };
    base.join(APP_NAME)
}

/// (Start menu shortcut, desktop shortcut) of a scope.
fn link_paths(scope: Scope) -> (PathBuf, PathBuf) {
    use windows_sys::Win32::UI::Shell::{FOLDERID_CommonPrograms, FOLDERID_Desktop, FOLDERID_Programs, FOLDERID_PublicDesktop};
    let lnk = format!("{APP_NAME}.lnk");
    if let Ok(d) = std::env::var("RENOTEPAD_SETUP_LINKS") {
        let d = PathBuf::from(d);
        return (d.join("Programs").join(&lnk), d.join("Desktop").join(&lnk));
    }
    let (p, d) = match scope {
        Scope::CurrentUser => (&FOLDERID_Programs, &FOLDERID_Desktop),
        Scope::AllUsers => (&FOLDERID_CommonPrograms, &FOLDERID_PublicDesktop),
    };
    (known_folder(p).unwrap_or_default().join(&lnk), known_folder(d).unwrap_or_default().join(&lnk))
}

/// System.AppUserModel.ID: the taskbar button and jump list hang off it.
const PKEY_APPUSERMODEL_ID: windows::Win32::Foundation::PROPERTYKEY =
    windows::Win32::Foundation::PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 5 };

fn create_shortcut(lnk: &Path, target: &Path) -> Result<(), String> {
    use windows::core::{Interface, HSTRING, PCWSTR};
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER};
    use windows::Win32::System::Variant::VT_LPWSTR;
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
    use windows::Win32::UI::Shell::{IShellLinkW, SHStrDupW, ShellLink};
    if let Some(parent) = lnk.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let r: windows::core::Result<()> = unsafe {
        (|| {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&HSTRING::from(target.as_os_str()))?;
            if let Some(d) = target.parent() {
                link.SetWorkingDirectory(&HSTRING::from(d.as_os_str()))?;
            }
            link.SetIconLocation(&HSTRING::from(target.as_os_str()), 0)?;
            let store: IPropertyStore = link.cast()?;
            let id = wide(jumplist::APP_ID);
            let mut pv = PROPVARIANT::default();
            // CoTaskMem string: PROPVARIANT's Drop (PropVariantClear) frees it.
            let s = SHStrDupW(PCWSTR(id.as_ptr()))?;
            (*pv.Anonymous.Anonymous).vt = VT_LPWSTR;
            (*pv.Anonymous.Anonymous).Anonymous.pwszVal = s;
            store.SetValue(&PKEY_APPUSERMODEL_ID, &pv)?;
            store.Commit()?;
            let file: IPersistFile = link.cast()?;
            file.Save(&HSTRING::from(lnk.as_os_str()), true)
        })()
    };
    r.map_err(|e| format!("{}: {e}", lnk.display()))
}

// ---------------------------------------------------------------- files

/// Deletes a file, also a running exe (this one or another process's).
/// A running image can't be deleted, but on NTFS its data stream can be
/// renamed to an alternate stream, and then the file can be deleted (POSIX
/// semantics remove the name at once). Else: delete at the next restart,
/// which needs admin. False: the file stays.
fn remove_file_any(path: &Path) -> bool {
    if std::fs::symlink_metadata(path).is_err() || std::fs::remove_file(path).is_ok() {
        return true;
    }
    let w = wide(&path.to_string_lossy());
    if unsafe { unlink_mapped(&w) } && std::fs::symlink_metadata(path).is_err() {
        return true;
    }
    unsafe { MoveFileExW(w.as_ptr(), std::ptr::null(), MOVEFILE_DELAY_UNTIL_REBOOT) != 0 }
}

/// How long the uninstall tries to delete the shortcuts, both together.
const SHORTCUT_WAIT: Duration = Duration::from_secs(2);

/// Deletes a shortcut. The shell or a virus scanner can have a new one open for a
/// moment, so this tries again until the time is over. False: the shortcut is still
/// there, also when remove_file_any planned the delete for the next restart.
fn remove_shortcut(path: &Path, until: Instant) -> bool {
    let gone = || std::fs::symlink_metadata(path).is_err();
    while !gone() && std::fs::remove_file(path).is_err() {
        if Instant::now() >= until {
            remove_file_any(path);
            return gone();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}

unsafe fn unlink_mapped(path: &[u16]) -> bool {
    let open = || CreateFileW(path.as_ptr(), DELETE | SYNCHRONIZE, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, std::ptr::null(), OPEN_EXISTING, 0, std::ptr::null_mut());
    let h: HANDLE = open();
    if h == INVALID_HANDLE_VALUE {
        return false;
    }
    let stream: Vec<u16> = format!(":RENotepad.{}", std::process::id()).encode_utf16().collect();
    let off = std::mem::offset_of!(FILE_RENAME_INFO, FileName);
    let size = off + (stream.len() + 1) * 2;
    let mut buf = vec![0u64; size.div_ceil(8)];
    let info = buf.as_mut_ptr() as *mut FILE_RENAME_INFO;
    (*info).FileNameLength = (stream.len() * 2) as u32;
    std::ptr::copy_nonoverlapping(stream.as_ptr(), (buf.as_mut_ptr() as *mut u8).add(off) as *mut u16, stream.len());
    SetFileInformationByHandle(h, FileRenameInfo, info as *const _, size as u32);
    CloseHandle(h);
    let h = open();
    if h == INVALID_HANDLE_VALUE {
        return false;
    }
    let flags: u32 = 0x1 | 0x2; // FILE_DISPOSITION_FLAG_DELETE | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS
    let mut ok = SetFileInformationByHandle(h, FileDispositionInfoEx, (&flags as *const u32).cast(), 4) != 0;
    if !ok {
        let delete: u8 = 1; // FILE_DISPOSITION_INFO { DeleteFile: TRUE }
        ok = SetFileInformationByHandle(h, FileDispositionInfo, (&delete as *const u8).cast(), 1) != 0;
    }
    CloseHandle(h);
    ok
}

/// RENotepad.exe.old-* (a running copy moved aside) and RENotepad.exe.new.
fn remove_leftovers(dir: &Path) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_ascii_lowercase();
        if name.starts_with("renotepad.exe.old") || name == "renotepad.exe.new" {
            remove_file_any(&e.path());
        }
    }
}

/// Copies this exe to dst. A running dst can't be overwritten, but it can be
/// moved aside: the running copy keeps working, the next start gets the new one.
fn place_exe(src: &Path, dst: &Path) -> Result<(), String> {
    let err = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
    if let (Ok(a), Ok(b)) = (std::fs::canonicalize(src), std::fs::canonicalize(dst)) {
        if norm(&a) == norm(&b) {
            return Ok(());
        }
    }
    let new = dst.with_file_name(format!("{EXE}.new"));
    std::fs::copy(src, &new).map_err(|e| err(&new, e))?;
    if std::fs::rename(&new, dst).is_ok() {
        return Ok(());
    }
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let old = dst.with_file_name(format!("{EXE}.old-{nanos:x}"));
    if let Err(e) = std::fs::rename(dst, &old) {
        let _ = std::fs::remove_file(&new);
        return Err(err(dst, e));
    }
    if let Err(e) = std::fs::rename(&new, dst) {
        let _ = std::fs::rename(&old, dst);
        let _ = std::fs::remove_file(&new);
        return Err(err(dst, e));
    }
    remove_file_any(&old);
    Ok(())
}

fn notify_assoc() {
    if !test_root() {
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, std::ptr::null(), std::ptr::null()) };
    }
}

// ---------------------------------------------------------------- elevation

fn is_elevated() -> bool {
    use windows_sys::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        let mut tok: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok) == 0 {
            return false;
        }
        let mut e = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut len = 0u32;
        let ok = GetTokenInformation(tok, TokenElevation, (&mut e as *mut TOKEN_ELEVATION).cast(), std::mem::size_of::<TOKEN_ELEVATION>() as u32, &mut len) != 0;
        CloseHandle(tok);
        ok && e.TokenIsElevated != 0
    }
}

enum Elevation {
    Cancelled,
    Failed(String),
}

/// Runs this exe again elevated (the UAC prompt) and waits for its exit code.
fn run_elevated(args: &[String]) -> Result<i32, Elevation> {
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
    use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    let exe = std::env::current_exe().map_err(|e| Elevation::Failed(e.to_string()))?;
    let params: Vec<String> = args.iter().map(|a| quote_arg(a)).collect();
    let (verb, file, params) = (wide("runas"), wide(&exe.to_string_lossy()), wide(&params.join(" ")));
    unsafe {
        let mut sei: SHELLEXECUTEINFOW = std::mem::zeroed();
        sei.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        sei.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC;
        sei.lpVerb = verb.as_ptr();
        sei.lpFile = file.as_ptr();
        sei.lpParameters = params.as_ptr();
        sei.nShow = SW_SHOWNORMAL;
        if ShellExecuteExW(&mut sei) == 0 {
            let e = GetLastError();
            return Err(if e == ERROR_CANCELLED { Elevation::Cancelled } else { Elevation::Failed(format!("error {e}")) });
        }
        if sei.hProcess.is_null() {
            return Err(Elevation::Failed("no process".into()));
        }
        WaitForSingleObject(sei.hProcess, INFINITE);
        let mut code = 1u32;
        GetExitCodeProcess(sei.hProcess, &mut code);
        CloseHandle(sei.hProcess);
        Ok(code as i32)
    }
}

// ---------------------------------------------------------------- install

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub scope: Scope,
    pub dir: PathBuf,
    pub tasks: Tasks,
    pub launch: bool,
    pub default_apps: bool,
}

fn initial_plan(o: &Options, offer_pins: bool) -> Plan {
    let cu = Reg::new(Scope::CurrentUser).install_location();
    let au = Reg::new(Scope::AllUsers).install_location();
    let scope = o.scope.unwrap_or(if cu.is_none() && au.is_some() { Scope::AllUsers } else { Scope::CurrentUser });
    let existing = if scope == Scope::AllUsers { au } else { cu };
    let dir = o.dir.as_ref().map(PathBuf::from).or(existing).unwrap_or_else(|| default_dir(scope));
    let prev = Reg::new(scope).previous_tasks().unwrap_or_default();
    let defaults = Tasks {
        desktop_icon: prev.iter().any(|t| t == "desktopicon"),
        edit_with: prev.iter().any(|t| t == "editwith"),
        import_pins: true,
    };
    let mut tasks = resolve_tasks(defaults, o.tasks.as_deref(), &o.merge);
    tasks.import_pins &= offer_pins;
    Plan { scope, dir, tasks, launch: true, default_apps: false }
}

/// The machine part: files, registry, shortcuts. Runs elevated for all users.
fn install(plan: &Plan) -> Result<(), String> {
    let dir = &plan.dir;
    if !dir.is_absolute() {
        return Err(format!("{}: {}", dir.display(), i18n::tr().setup_bad_dir));
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    remove_leftovers(dir);
    let exe = dir.join(EXE);
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    place_exe(&me, &exe)?;
    let license = dir.join("LICENSE.txt");
    std::fs::write(&license, LICENSE).map_err(|e| format!("{}: {e}", license.display()))?;
    for f in INNO_FILES {
        remove_file_any(&dir.join(f));
    }
    write_registry(&Reg::new(plan.scope), dir, &exe, &plan.tasks)?;
    let (programs, desktop) = link_paths(plan.scope);
    create_shortcut(&programs, &exe)?;
    if plan.tasks.desktop_icon {
        create_shortcut(&desktop, &exe)?;
    } else {
        remove_file_any(&desktop);
    }
    notify_assoc();
    Ok(())
}

/// The per-user part, in the process of the user who ran Setup (never the
/// elevated copy, which can be another account).
fn after_install(plan: &Plan, interactive: bool) {
    // File types that this user saved in the app win over an all-users install.
    crate::assoc::fix_file_icons(&plan.dir.join(EXE));
    if !pins_marker_set() {
        set_pins_marker();
        if plan.tasks.import_pins {
            // Last: a changed jump list layout can crash this (jumplist.rs).
            let _ = jumplist::import_notepad_pins();
        }
    }
    if !interactive {
        return;
    }
    if plan.default_apps {
        let uri = if plan.scope == Scope::AllUsers {
            "ms-settings:defaultapps?registeredAppMachine=RENotepad"
        } else {
            "ms-settings:defaultapps?registeredAppUser=RENotepad"
        };
        shell_open(uri, None);
    }
    if plan.launch {
        shell_open(&plan.dir.join(EXE).to_string_lossy(), Some(&plan.dir));
    } else {
        let tr = i18n::tr();
        message(tr.setup_window_title, &tr.setup_done.replace("{version}", env!("CARGO_PKG_VERSION")), &[(tr.dlg_ok, IDOK)]);
    }
}

fn shell_open(target: &str, dir: Option<&Path>) {
    let (verb, t) = (wide("open"), wide(target));
    let d = dir.map(|d| wide(&d.to_string_lossy()));
    unsafe {
        ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), t.as_ptr(), std::ptr::null(), d.as_ref().map_or(std::ptr::null(), |d| d.as_ptr()), SW_SHOWNORMAL);
    }
}

fn fail(o: &Options, what: &str) {
    if !o.suppress_msgboxes {
        let tr = i18n::tr();
        message(tr.setup_window_title, &format!("{}{what}", tr.setup_failed), &[(tr.dlg_ok, IDOK)]);
    }
}

/// Theme and language as the editor has them.
fn init_ui() {
    let key = settings::key_path();
    theme::set_app_dark(get_dword(HKEY_CURRENT_USER, &key, "fDarkMode").is_none_or(|v| v != 0));
    let pref = get_dword(HKEY_CURRENT_USER, &key, "iLanguage").map(|v| i18n::LangPref::from_dword(v as i32)).unwrap_or_default();
    i18n::set_language(pref);
}

pub fn run_install(args: &[String]) -> i32 {
    let o = parse(args);
    init_ui();
    let interactive = o.interactive();
    let elevated = is_elevated();
    let offer_pins = !o.elevated_child && !pins_marker_set();
    let mut plan = initial_plan(&o, offer_pins);
    loop {
        if interactive && !show_install_dialog(&mut plan, offer_pins, elevated) {
            return EXIT_CANCELLED;
        }
        if plan.scope == Scope::AllUsers && !elevated && !o.elevated_child && !test_root() {
            let mut child = vec![
                "/ALLUSERS".to_string(),
                "/VERYSILENT".into(),
                format!("/DIR={}", plan.dir.to_string_lossy().trim_end_matches('\\')),
                format!("/TASKS={}", task_string(&plan.tasks)),
                ELEVATED_FLAG.into(),
            ];
            if o.suppress_msgboxes {
                child.push("/SUPPRESSMSGBOXES".into());
            }
            match run_elevated(&child) {
                Ok(EXIT_OK) => {}
                Ok(code) => return code,
                Err(Elevation::Cancelled) if interactive => {
                    let tr = i18n::tr();
                    message(tr.setup_window_title, tr.setup_needs_admin, &[(tr.dlg_ok, IDOK)]);
                    continue;
                }
                Err(Elevation::Cancelled) => return EXIT_CANCELLED,
                Err(Elevation::Failed(e)) => {
                    fail(&o, &e);
                    return EXIT_FAILED;
                }
            }
        } else if let Err(e) = install(&plan) {
            fail(&o, &e);
            return EXIT_FAILED;
        }
        break;
    }
    if !o.elevated_child {
        after_install(&plan, interactive);
    }
    EXIT_OK
}

// ---------------------------------------------------------------- uninstall

/// The install to remove: the scope asked for, else the one this exe runs
/// from, else the per-user one, else the all-users one.
fn find_install(scope: Option<Scope>, me_dir: &Path) -> Option<(Scope, PathBuf)> {
    let cu = Reg::new(Scope::CurrentUser).install_location().map(|d| (Scope::CurrentUser, d));
    let au = Reg::new(Scope::AllUsers).install_location().map(|d| (Scope::AllUsers, d));
    match scope {
        Some(Scope::CurrentUser) => cu,
        Some(Scope::AllUsers) => au,
        None => {
            let here = |x: &Option<(Scope, PathBuf)>| x.as_ref().is_some_and(|(_, d)| norm(d) == norm(me_dir));
            if here(&cu) {
                cu
            } else if here(&au) {
                au
            } else {
                cu.or(au)
            }
        }
    }
}

fn uninstall(scope: Scope, dir: &Path) -> Result<(), String> {
    remove_registry(&Reg::new(scope));
    // Not the folder that is being removed.
    let _ = std::env::set_current_dir(std::env::temp_dir());
    let (programs, desktop) = link_paths(scope);
    let removed = uninstall_files(dir, &programs, &desktop);
    notify_assoc();
    removed
}

/// The shortcuts and the app folder. Err: what stays.
fn uninstall_files(dir: &Path, programs: &Path, desktop: &Path) -> Result<(), String> {
    let until = Instant::now() + SHORTCUT_WAIT;
    let mut stays: Vec<String> = [programs, desktop].into_iter().filter(|p| !remove_shortcut(p, until)).map(|p| p.display().to_string()).collect();
    for f in ["LICENSE.txt"].into_iter().chain(INNO_FILES) {
        remove_file_any(&dir.join(f));
    }
    remove_leftovers(dir);
    let exe = dir.join(EXE);
    if !remove_file_any(&exe) {
        stays.push(exe.display().to_string());
        return Err(stays.join("\n"));
    }
    if std::fs::remove_dir(dir).is_err() && dir.exists() {
        let w = wide(&dir.to_string_lossy());
        unsafe { MoveFileExW(w.as_ptr(), std::ptr::null(), MOVEFILE_DELAY_UNTIL_REBOOT) };
    }
    if stays.is_empty() {
        Ok(())
    } else {
        Err(stays.join("\n"))
    }
}

pub fn run_uninstall(args: &[String]) -> i32 {
    let o = parse(args);
    init_ui();
    let tr = i18n::tr();
    let interactive = o.interactive();
    let me_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default();
    let Some((scope, dir)) = find_install(o.scope, &me_dir) else {
        if !o.suppress_msgboxes && !o.elevated_child {
            message(tr.uninstall_title, tr.uninstall_not_installed, &[(tr.dlg_ok, IDOK)]);
        }
        return EXIT_FAILED;
    };
    if interactive && !o.elevated_child && message(tr.uninstall_title, tr.uninstall_confirm, &[(tr.uninstall_button, IDOK), (tr.dlg_cancel, IDCANCEL)]) != IDOK {
        return EXIT_CANCELLED;
    }
    let code = if scope == Scope::AllUsers && !is_elevated() && !o.elevated_child && !test_root() {
        let mut child = vec!["/Uninstall".to_string(), "/ALLUSERS".into(), "/VERYSILENT".into(), ELEVATED_FLAG.into()];
        if o.suppress_msgboxes {
            child.push("/SUPPRESSMSGBOXES".into());
        }
        match run_elevated(&child) {
            Ok(c) => c,
            Err(Elevation::Cancelled) => EXIT_CANCELLED,
            Err(Elevation::Failed(e)) => {
                fail(&o, &e);
                EXIT_FAILED
            }
        }
    } else {
        match uninstall(scope, &dir) {
            Ok(()) => EXIT_OK,
            Err(e) => {
                fail(&o, &e);
                EXIT_FAILED
            }
        }
    };
    // The file types that this user saved in the app, beside an all-users install.
    if code == EXIT_OK && scope == Scope::AllUsers && !o.elevated_child {
        let user = Reg::new(Scope::CurrentUser);
        let exe = dir.join(EXE);
        let ours = [PROG_ID, r"Applications\RENotepad.exe"].iter().any(|k| {
            get_sz(user.root, &user.key(&format!(r"Classes\{k}\shell\open\command")), "").is_some_and(|c| crate::assoc::opens(&c, &exe.to_string_lossy()))
        });
        if ours {
            remove_registry(&user);
            notify_assoc();
        }
    }
    if code == EXIT_OK && interactive && !o.elevated_child {
        message(tr.uninstall_title, tr.uninstall_done, &[(tr.dlg_ok, IDOK)]);
    }
    code
}

// ---------------------------------------------------------------- dialogs

const ID_ICON: u16 = 10;
const ID_TITLE: u16 = 11;
const ID_SUB: u16 = 12;
const ID_TEXT: u16 = 13;
const ID_ME: u16 = 20;
const ID_ALL: u16 = 21;
const ID_DIR: u16 = 30;
const ID_BROWSE: u16 = 31;
const ID_DESKTOP: u16 = 40;
const ID_EDITWITH: u16 = 41;
const ID_PINS: u16 = 42;
const ID_DEFAULTAPPS: u16 = 43;
const ID_LAUNCH: u16 = 44;
const SS_ICON_REALSIZE: u32 = 0x3 | 0x40; // SS_ICON | SS_REALSIZECONTROL
const SS_NOPREFIX: u32 = 0x80;
const BCM_SETSHIELD: u32 = 0x160C;

/// A checkbox or radio with its own label (themed check text ignores dialog
/// colors in dark mode); dialogs::check_mnemonic and forward_label_click drive it.
#[allow(clippy::too_many_arguments)]
fn check_item(t: &mut dialogs::Template, text: &str, id: u16, radio: bool, group: bool, x: i16, y: i16, cx: i16) {
    let kind = if radio { BS_AUTORADIOBUTTON } else { BS_AUTOCHECKBOX } as u32;
    t.item(dialogs::BUTTON, "", id, kind | WS_TABSTOP | if group { WS_GROUP } else { 0 }, x, y, 10, 10);
    t.item(dialogs::STATIC, text, id + dialogs::LABEL_OFFSET, dialogs::SS_NOTIFY, x + 13, y, cx - 13, 10);
}

fn install_template(offer_pins: bool) -> dialogs::Template {
    let tr = i18n::tr();
    let mut checks = vec![(tr.setup_desktop, ID_DESKTOP), (tr.setup_edit_with, ID_EDITWITH)];
    if offer_pins {
        checks.push((tr.setup_pins, ID_PINS));
    }
    checks.push((tr.setup_default_apps, ID_DEFAULTAPPS));
    checks.push((tr.setup_launch, ID_LAUNCH));
    // The dialog grows with its widest text, and each button with its own.
    let r = dialogs::Ruler::new();
    let heading = tr.setup_heading.replace("{version}", env!("CARGO_PKG_VERSION"));
    let labels = checks.iter().map(|c| c.0).chain([tr.setup_scope_me, tr.setup_scope_all]).map(|text| 16 + 13 + r.text(text) + 10);
    let w = labels.chain([40 + r.title(&heading) + 10, 40 + r.text(tr.setup_subtitle) + 10]).fold(290, i16::max);
    let browse = r.button(tr.setup_browse, 54);
    // Install has the shield of Windows beside its text for all users.
    let button = r.button(tr.setup_install, 48).max(r.button(tr.dlg_cancel, 48)) + 12;
    let y_checks: i16 = 116;
    let y_btn = y_checks + checks.len() as i16 * 13 + 10;
    let mut t = dialogs::Template::new(tr.setup_window_title, DS_CENTER as u32 | WS_MINIMIZEBOX, w, y_btn + 14 + 10);
    t.item(dialogs::STATIC, "#1", ID_ICON, SS_ICON_REALSIZE, 10, 9, 22, 22);
    t.item(dialogs::STATIC, &heading, ID_TITLE, SS_NOPREFIX, 40, 7, w - 50, 15);
    t.item(dialogs::STATIC, tr.setup_subtitle, ID_SUB, SS_NOPREFIX, 40, 23, w - 50, 10);
    t.label(tr.setup_scope, 10, 42, w - 20, 10);
    check_item(&mut t, tr.setup_scope_me, ID_ME, true, true, 16, 55, w - 26);
    check_item(&mut t, tr.setup_scope_all, ID_ALL, true, false, 16, 68, w - 26);
    t.label(tr.setup_dir, 10, 85, w - 20, 10);
    t.item(dialogs::EDIT, "", ID_DIR, WS_BORDER | WS_TABSTOP | WS_GROUP | ES_AUTOHSCROLL as u32, 10, 96, w - 20 - browse - 4, 14);
    t.item(dialogs::BUTTON, tr.setup_browse, ID_BROWSE, WS_TABSTOP | BS_PUSHBUTTON as u32, w - 10 - browse, 96, browse, 14);
    for (i, (text, id)) in checks.iter().enumerate() {
        check_item(&mut t, text, *id, false, i == 0, 16, y_checks + i as i16 * 13, w - 26);
    }
    t.item(dialogs::BUTTON, tr.setup_install, IDOK as u16, WS_TABSTOP | WS_GROUP | BS_DEFPUSHBUTTON as u32, w - 10 - button - 6 - button, y_btn, button, 14);
    t.item(dialogs::BUTTON, tr.dlg_cancel, IDCANCEL as u16, WS_TABSTOP | BS_PUSHBUTTON as u32, w - 10 - button, y_btn, button, 14);
    t
}

struct Ui {
    plan: Plan,
    elevated: bool,
    /// The suggested folder of each scope: [CurrentUser, AllUsers].
    dirs: [String; 2],
    title_font: HFONT,
    icons: Vec<HICON>,
    result: Option<bool>,
}

fn ghost() -> bool {
    std::env::var("RENOTEPAD_SETUP_GHOST").is_ok_and(|v| v == "1")
}

/// See-through, click-through, never active: for PrintWindow in the UI tests.
unsafe fn make_ghost(dlg: HWND) {
    let ex = GetWindowLongW(dlg, GWL_EXSTYLE) as u32 | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW;
    SetWindowLongW(dlg, GWL_EXSTYLE, ex as i32);
    SetLayeredWindowAttributes(dlg, 0, 1, LWA_ALPHA);
}

unsafe fn item(dlg: HWND, id: u16) -> HWND {
    GetDlgItem(dlg, id as i32)
}

unsafe fn checked(dlg: HWND, id: u16) -> bool {
    let h = item(dlg, id);
    !h.is_null() && SendMessageW(h, BM_GETCHECK, 0, 0) == 1
}

unsafe fn set_check(dlg: HWND, id: u16, on: bool) {
    let h = item(dlg, id);
    if !h.is_null() {
        SendMessageW(h, BM_SETCHECK, on as usize, 0);
    }
}

/// The app icon on the window (title bar, taskbar) and in the icon control.
unsafe fn set_icons(dlg: HWND, icons: &mut Vec<HICON>) {
    use windows_sys::Win32::UI::HiDpi::GetSystemMetricsForDpi;
    let dpi = GetDpiForWindow(dlg);
    let load = |px: i32| LoadImageW(dialogs::hinstance(), 1 as _, IMAGE_ICON, px, px, 0) as HICON;
    for (kind, metric) in [(ICON_BIG, SM_CXICON), (ICON_SMALL, SM_CXSMICON)] {
        let i = load(GetSystemMetricsForDpi(metric, dpi));
        if !i.is_null() {
            SendMessageW(dlg, WM_SETICON, kind as usize, i as isize);
            icons.push(i);
        }
    }
    let ctl = item(dlg, ID_ICON);
    if !ctl.is_null() {
        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(ctl, &mut rc);
        let i = load((rc.right - rc.left).min(rc.bottom - rc.top));
        if !i.is_null() {
            SendMessageW(ctl, STM_SETICON, i as usize, 0);
            icons.push(i);
        }
    }
}

unsafe fn free_icons(icons: &mut Vec<HICON>) {
    for i in icons.drain(..) {
        DestroyIcon(i);
    }
}

unsafe fn update_shield(dlg: HWND, ui: &Ui) {
    let all = checked(dlg, ID_ALL);
    SendMessageW(item(dlg, IDOK as u16), BCM_SETSHIELD, 0, (all && !ui.elevated) as isize);
}

unsafe fn set_title_font(dlg: HWND, ui: &mut Ui) {
    let old = ui.title_font;
    ui.title_font = theme::font_weight(theme::ui_face(), 20, GetDpiForWindow(dlg), 600);
    SendMessageW(item(dlg, ID_TITLE), WM_SETFONT, ui.title_font as usize, 1);
    if !old.is_null() {
        windows_sys::Win32::Graphics::Gdi::DeleteObject(old);
    }
}

unsafe fn init_install(dlg: HWND, ui: &mut Ui) {
    theme::apply_dialog(dlg);
    set_icons(dlg, &mut ui.icons);
    set_title_font(dlg, ui);
    let p = &ui.plan;
    set_check(dlg, if p.scope == Scope::AllUsers { ID_ALL } else { ID_ME }, true);
    dialogs::set_text(item(dlg, ID_DIR), &p.dir.to_string_lossy());
    set_check(dlg, ID_DESKTOP, p.tasks.desktop_icon);
    set_check(dlg, ID_EDITWITH, p.tasks.edit_with);
    set_check(dlg, ID_PINS, p.tasks.import_pins);
    set_check(dlg, ID_DEFAULTAPPS, p.default_apps);
    set_check(dlg, ID_LAUNCH, p.launch);
    update_shield(dlg, ui);
    SetFocus(item(dlg, IDOK as u16));
}

unsafe fn scope_changed(dlg: HWND, ui: &mut Ui) {
    let all = checked(dlg, ID_ALL);
    let (now, other) = if all { (1, 0) } else { (0, 1) };
    let edit = item(dlg, ID_DIR);
    let cur = dialogs::get_text(edit);
    if norm(Path::new(cur.trim())) == norm(Path::new(&ui.dirs[other])) {
        dialogs::set_text(edit, &ui.dirs[now]);
    }
    update_shield(dlg, ui);
}

unsafe fn browse(dlg: HWND) {
    let edit = item(dlg, ID_DIR);
    let cur = dialogs::get_text(edit);
    let start = Path::new(cur.trim()).parent().filter(|p| p.is_dir()).map(Path::to_path_buf);
    if let Some(picked) = crate::filedlg::pick_folder(dlg as _, start.as_deref()) {
        let p = PathBuf::from(&picked);
        let p = if p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(APP_NAME)) { p } else { p.join(APP_NAME) };
        dialogs::set_text(edit, &p.to_string_lossy());
    }
}

/// Reads the dialog into the plan. False: the folder isn't usable.
unsafe fn collect(dlg: HWND, ui: &mut Ui) -> bool {
    let dir = dialogs::get_text(item(dlg, ID_DIR)).trim().trim_matches('"').trim_end_matches('\\').to_string();
    let path = PathBuf::from(&dir);
    if dir.is_empty() || !path.is_absolute() {
        let tr = i18n::tr();
        message(tr.setup_window_title, tr.setup_bad_dir, &[(tr.dlg_ok, IDOK)]);
        SetFocus(item(dlg, ID_DIR));
        return false;
    }
    let p = &mut ui.plan;
    p.scope = if checked(dlg, ID_ALL) { Scope::AllUsers } else { Scope::CurrentUser };
    p.dir = path;
    p.tasks.desktop_icon = checked(dlg, ID_DESKTOP);
    p.tasks.edit_with = checked(dlg, ID_EDITWITH);
    p.tasks.import_pins = checked(dlg, ID_PINS);
    p.default_apps = checked(dlg, ID_DEFAULTAPPS);
    p.launch = checked(dlg, ID_LAUNCH);
    true
}

unsafe extern "system" fn install_proc(dlg: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    if let Some(r) = theme::dialog_color_msg(msg, wp) {
        return r;
    }
    if msg == WM_INITDIALOG {
        SetWindowLongPtrW(dlg, GWLP_USERDATA, lp);
        init_install(dlg, &mut *(lp as *mut Ui));
        return 0; // the focus is set
    }
    let ptr = GetWindowLongPtrW(dlg, GWLP_USERDATA) as *mut Ui;
    if ptr.is_null() {
        return 0;
    }
    let ui = &mut *ptr;
    let done = |ui: &mut Ui, ok: bool| {
        ui.result = Some(ok);
        PostMessageW(dlg, WM_NULL, 0, 0);
    };
    match msg {
        WM_COMMAND => {
            let (id, code) = ((wp & 0xFFFF) as u16, ((wp >> 16) & 0xFFFF) as u32);
            if dialogs::forward_label_click(dlg, id, code) {
                return 1;
            }
            match id {
                ID_ME | ID_ALL if code == BN_CLICKED => scope_changed(dlg, ui),
                ID_BROWSE if code == BN_CLICKED => browse(dlg),
                x if x == IDOK as u16 => {
                    if collect(dlg, ui) {
                        done(ui, true);
                    }
                }
                x if x == IDCANCEL as u16 => done(ui, false),
                _ => return 0,
            }
            1
        }
        WM_CLOSE => {
            done(ui, false);
            1
        }
        WM_DPICHANGED => {
            set_title_font(dlg, ui);
            0
        }
        _ => 0,
    }
}

/// The Setup dialog. False: cancelled.
fn show_install_dialog(plan: &mut Plan, offer_pins: bool, elevated: bool) -> bool {
    let t = install_template(offer_pins).build();
    let dirs = [default_dir_or_existing(Scope::CurrentUser, plan), default_dir_or_existing(Scope::AllUsers, plan)];
    let ui = Box::into_raw(Box::new(Ui { plan: plan.clone(), elevated, dirs, title_font: std::ptr::null_mut(), icons: Vec::new(), result: None }));
    unsafe {
        let dlg = CreateDialogIndirectParamW(dialogs::hinstance(), t.as_ptr().cast(), std::ptr::null_mut(), Some(install_proc), ui as LPARAM);
        if dlg.is_null() {
            drop(Box::from_raw(ui));
            return false;
        }
        if ghost() {
            make_ghost(dlg);
            ShowWindow(dlg, SW_SHOWNOACTIVATE);
        } else {
            ShowWindow(dlg, SW_SHOW);
            SetForegroundWindow(dlg);
        }
        let mut msg: MSG = std::mem::zeroed();
        while (*ui).result.is_none() && GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if dialogs::check_mnemonic(dlg, &msg) || IsDialogMessageW(dlg, &msg) != 0 {
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        DestroyWindow(dlg);
        let mut ui = Box::from_raw(ui);
        free_icons(&mut ui.icons);
        if !ui.title_font.is_null() {
            windows_sys::Win32::Graphics::Gdi::DeleteObject(ui.title_font);
        }
        if ui.result == Some(true) {
            *plan = ui.plan.clone();
            true
        } else {
            false
        }
    }
}

/// The folder a scope suggests: the existing install's, else the default.
fn default_dir_or_existing(scope: Scope, plan: &Plan) -> String {
    if scope == plan.scope {
        return plan.dir.to_string_lossy().into_owned();
    }
    Reg::new(scope).install_location().unwrap_or_else(|| default_dir(scope)).to_string_lossy().into_owned()
}

/// Grows the text label to fit its text, and the dialog with it.
unsafe fn fit_text(dlg: HWND) {
    let lbl = item(dlg, ID_TEXT);
    let mut rc: RECT = std::mem::zeroed();
    GetWindowRect(lbl, &mut rc);
    MapWindowPoints(std::ptr::null_mut(), dlg, &mut rc as *mut RECT as *mut POINT, 2);
    let text = wide(&dialogs::get_text(lbl));
    let hdc = GetDC(lbl);
    let old = SelectObject(hdc, SendMessageW(lbl, WM_GETFONT, 0, 0) as _);
    let mut calc = RECT { left: 0, top: 0, right: rc.right - rc.left, bottom: 0 };
    DrawTextW(hdc, text.as_ptr(), -1, &mut calc, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX | DT_EDITCONTROL);
    SelectObject(hdc, old);
    ReleaseDC(lbl, hdc);
    let grow = calc.bottom - (rc.bottom - rc.top);
    if grow <= 0 {
        return;
    }
    SetWindowPos(lbl, std::ptr::null_mut(), 0, 0, rc.right - rc.left, calc.bottom, SWP_NOMOVE | SWP_NOZORDER);
    for id in [IDOK, IDCANCEL] {
        let b = item(dlg, id as u16);
        if b.is_null() {
            continue;
        }
        let mut br: RECT = std::mem::zeroed();
        GetWindowRect(b, &mut br);
        MapWindowPoints(std::ptr::null_mut(), dlg, &mut br as *mut RECT as *mut POINT, 2);
        SetWindowPos(b, std::ptr::null_mut(), br.left, br.top + grow, 0, 0, SWP_NOSIZE | SWP_NOZORDER);
    }
    let mut wr: RECT = std::mem::zeroed();
    GetWindowRect(dlg, &mut wr);
    SetWindowPos(dlg, std::ptr::null_mut(), wr.left, wr.top - grow / 2, wr.right - wr.left, wr.bottom - wr.top + grow, SWP_NOZORDER);
}

unsafe extern "system" fn message_proc(dlg: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    if let Some(r) = theme::dialog_color_msg(msg, wp) {
        return r;
    }
    match msg {
        WM_INITDIALOG => {
            theme::apply_dialog(dlg);
            let icons = Box::into_raw(Box::new(Vec::new()));
            set_icons(dlg, &mut *icons);
            SetWindowLongPtrW(dlg, GWLP_USERDATA, icons as isize);
            fit_text(dlg);
            if ghost() || lp == 1 {
                make_ghost(dlg);
            }
            SetFocus(item(dlg, IDOK as u16));
            0
        }
        WM_COMMAND => {
            let id = (wp & 0xFFFF) as i32;
            if id == IDOK || id == IDCANCEL {
                EndDialog(dlg, id as isize);
                return 1;
            }
            0
        }
        WM_CLOSE => {
            EndDialog(dlg, IDCANCEL as isize);
            1
        }
        WM_DESTROY => {
            let p = GetWindowLongPtrW(dlg, GWLP_USERDATA) as *mut Vec<HICON>;
            if !p.is_null() {
                free_icons(&mut Box::from_raw(p));
            }
            0
        }
        _ => 0,
    }
}

/// A themed message with up to two buttons (IDOK first, IDCANCEL second).
/// Returns the id pressed; Esc and the close box give IDCANCEL.
fn message(title: &str, text: &str, buttons: &[(&str, i32)]) -> i32 {
    let w: i16 = 250;
    let mut t = dialogs::Template::new(title, DS_CENTER as u32, w, 62);
    t.item(dialogs::STATIC, text, ID_TEXT, SS_NOPREFIX, 12, 12, w - 24, 10);
    let n = buttons.len() as i16;
    let r = dialogs::Ruler::new();
    let cx = buttons.iter().map(|b| r.button(b.0, 60)).max().unwrap_or(60);
    for (i, (caption, id)) in buttons.iter().enumerate() {
        let x = w - 10 - (n - i as i16) * cx - (n - 1 - i as i16) * 6;
        let style = WS_TABSTOP | if i == 0 { BS_DEFPUSHBUTTON } else { BS_PUSHBUTTON } as u32;
        t.item(dialogs::BUTTON, caption, *id as u16, style, x, 38, cx, 14);
    }
    let words = t.build();
    let r = unsafe { DialogBoxIndirectParamW(dialogs::hinstance(), words.as_ptr().cast(), std::ptr::null_mut(), Some(message_proc), 0) };
    r as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_text_of_setup_is_cut_in_any_language() {
        i18n::in_each_language(|lang| {
            let heading = i18n::tr().setup_heading.replace("{version}", env!("CARGO_PKG_VERSION"));
            for pins in [true, false] {
                dialogs::assert_layout_fits(&install_template(pins), &heading, &format!("{lang:?} Setup, pins {pins}"));
            }
        });
    }

    fn args(s: &[&str]) -> Vec<String> {
        s.iter().map(|a| a.to_string()).collect()
    }

    #[test]
    fn action_from_name_and_flags() {
        let none: Vec<String> = Vec::new();
        assert_eq!(action(r"D:\Downloads\RENotepad-0.22.2-setup.exe", &none), Some(Action::Install));
        assert_eq!(action(r"C:\dl\RENOTEPAD-0.22.2-ARM64-SETUP.EXE", &none), Some(Action::Install));
        assert_eq!(action(r"C:\dl\RENotepad-0.22.2-setup (1).exe", &none), Some(Action::Install));
        assert_eq!(action(r"C:\Program Files\RENotepad\RENotepad.exe", &none), None);
        assert_eq!(action(r"C:\x\RENotepad.exe", &args(&["notes.txt"])), None);
        assert_eq!(action(r"C:\x\RENotepad.exe", &args(&["/install"])), Some(Action::Install));
        assert_eq!(action(r"C:\x\RENotepad.exe", &args(&["/SETUP"])), Some(Action::Install));
        assert_eq!(action(r"C:\x\RENotepad.exe", &args(&["/Uninstall", "/VERYSILENT"])), Some(Action::Uninstall));
        // Uninstall wins over a setup name.
        assert_eq!(action(r"C:\x\RENotepad-1.0.0-setup.exe", &args(&["/uninstall"])), Some(Action::Uninstall));
        // A file that only looks like a flag is a file.
        assert_eq!(action(r"C:\x\RENotepad.exe", &args(&["/Install.txt"])), None);
    }

    #[test]
    fn parse_inno_flags() {
        let o = parse(&args(&["/VERYSILENT", "/suppressmsgboxes", "/NORESTART", "/SP-", "/CURRENTUSER", "/CLOSEAPPLICATIONS"]));
        assert!(o.very_silent && o.suppress_msgboxes && !o.silent && !o.interactive());
        assert_eq!(o.scope, Some(Scope::CurrentUser));
        assert_eq!(o.dir, None);
        let o = parse(&args(&["/SILENT", "/ALLUSERS", r"/DIR=C:\Program Files\RENotepad"]));
        assert!(o.silent && !o.interactive());
        assert_eq!(o.scope, Some(Scope::AllUsers));
        assert_eq!(o.dir.as_deref(), Some(r"C:\Program Files\RENotepad"));
        // Quotes that survive the command line split.
        assert_eq!(parse(&args(&[r#"/DIR="D:\Apps\RE Notepad""#])).dir.as_deref(), Some(r"D:\Apps\RE Notepad"));
        assert_eq!(parse(&args(&["/DIR="])).dir, None);
        assert!(parse(&[]).interactive());
        assert!(parse(&args(&[ELEVATED_FLAG])).elevated_child);
        assert!(!parse(&args(&["/ELEVATED"])).elevated_child);
    }

    #[test]
    fn parse_tasks_and_merge() {
        let o = parse(&args(&["/TASKS=desktopicon,EditWith"]));
        assert_eq!(o.tasks, Some(vec!["desktopicon".to_string(), "editwith".into()]));
        let o = parse(&args(&[r#"/MERGETASKS="!importpins""#, "/MERGETASKS=*desktopicon"]));
        assert_eq!(o.merge, vec!["!importpins".to_string(), "desktopicon".into()]);
        assert_eq!(parse(&args(&["/TASKS="])).tasks, Some(vec![]));
        let d = Tasks { desktop_icon: false, import_pins: true, edit_with: false };
        assert_eq!(resolve_tasks(d, None, &[]), d);
        assert_eq!(resolve_tasks(d, None, &["!importpins".into()]), Tasks { import_pins: false, ..d });
        assert_eq!(resolve_tasks(d, Some(&["editwith".into()]), &[]), Tasks { desktop_icon: false, import_pins: false, edit_with: true });
        assert_eq!(resolve_tasks(d, Some(&[]), &["desktopicon".into(), "nosuchtask".into()]), Tasks { desktop_icon: true, ..Tasks::default() });
        assert_eq!(task_string(&Tasks { desktop_icon: true, import_pins: true, edit_with: true }), "desktopicon,editwith");
        assert_eq!(task_string(&Tasks::default()), "");
    }

    #[test]
    fn quoted_args_round_trip() {
        assert_eq!(quote_arg("/VERYSILENT"), "/VERYSILENT");
        assert_eq!(quote_arg(r"/DIR=C:\Program Files\RENotepad"), r#""/DIR=C:\Program Files\RENotepad""#);
        assert_eq!(quote_arg(r"/DIR=C:\a b\"), r#""/DIR=C:\a b\\""#);
        assert_eq!(quote_arg(r#"a"b"#), r#""a\"b""#);
        assert_eq!(quote_arg(""), r#""""#);
        // The quoted form parses back to the same option.
        let o = parse(&args(&[r"/DIR=C:\Program Files\RENotepad"]));
        assert_eq!(o.dir.as_deref(), Some(r"C:\Program Files\RENotepad"));
    }

    #[test]
    fn norm_compares_folders() {
        assert_eq!(norm(Path::new(r"\\?\D:\Apps\Local\Programs\RENotepad\")), norm(Path::new(r"d:\apps\local\programs\renotepad")));
    }

    #[test]
    fn license_is_embedded() {
        assert!(LICENSE.contains("MIT License"));
    }

    /// The registry part end to end, in an isolated HKCU test root: every key
    /// Setup writes, then uninstall removes them, an existing file type key stays.
    #[test]
    fn registry_round_trip_in_test_root() {
        let root = format!(r"Software\RENotepad.Test.Setup.{}", std::process::id());
        unsafe { std::env::set_var("RENOTEPAD_SETUP_ROOT", &root) };
        let reg = Reg::new(Scope::CurrentUser);
        assert_eq!(reg.prefix, format!(r"{root}\User"));
        // A file type with another app's entry before Setup.
        set_sz(HKEY_CURRENT_USER, &reg.key(r"Classes\.txt\OpenWithProgids"), "Other.txt", "").unwrap();
        let dir = PathBuf::from(r"C:\Test Apps\RENotepad");
        let exe = dir.join(EXE);
        let tasks = Tasks { desktop_icon: true, import_pins: false, edit_with: true };
        write_registry(&reg, &dir, &exe, &tasks).unwrap();
        let un = reg.key(UNINSTALL_KEY);
        let h = HKEY_CURRENT_USER;
        assert_eq!(get_sz(h, &un, "DisplayName").as_deref(), Some("RENotepad"));
        assert_eq!(get_sz(h, &un, "DisplayVersion").as_deref(), Some(env!("CARGO_PKG_VERSION")));
        assert_eq!(get_sz(h, &un, "Publisher").as_deref(), Some("Nikko Gonzales"));
        assert_eq!(get_sz(h, &un, "InstallLocation").as_deref(), Some(r"C:\Test Apps\RENotepad\"));
        assert_eq!(get_sz(h, &un, "UninstallString").as_deref(), Some(r#""C:\Test Apps\RENotepad\RENotepad.exe" /Uninstall"#));
        assert_eq!(get_sz(h, &un, "QuietUninstallString").as_deref(), Some(r#""C:\Test Apps\RENotepad\RENotepad.exe" /Uninstall /VERYSILENT"#));
        assert_eq!(get_sz(h, &un, "URLInfoAbout").as_deref(), Some(URL));
        assert_eq!(get_dword(h, &un, "NoModify"), Some(1));
        assert_eq!(get_dword(h, &un, "NoRepair"), Some(1));
        assert_eq!(reg.install_location(), Some(dir.clone()));
        assert_eq!(reg.previous_tasks(), Some(vec!["desktopicon".to_string(), "editwith".into()]));
        assert_eq!(get_sz(h, &reg.key(r"Classes\RENotepad.txt"), "AppUserModelID").as_deref(), Some("NikkoGonzales.RENotepad"));
        assert_eq!(get_sz(h, &reg.key(r"Classes\RENotepad.txt\shell\open\command"), "").as_deref(), Some(r#""C:\Test Apps\RENotepad\RENotepad.exe" "%1""#));
        // Files get the file icon by its resource id, the app keeps the first icon.
        for (k, name, icon) in [
            (r"Classes\RENotepad.txt\DefaultIcon", "", "-2"),
            (r"Classes\Applications\RENotepad.exe\DefaultIcon", "", "-2"),
            (r"Nikko Gonzales\RENotepad\Capabilities", "ApplicationIcon", "0"),
            (r"Classes\*\shell\RENotepad", "Icon", "0"),
        ] {
            assert_eq!(get_sz(h, &reg.key(k), name), Some(format!(r"C:\Test Apps\RENotepad\RENotepad.exe,{icon}")), "{k}");
        }
        assert_eq!(get_sz(h, &reg.key(r"Microsoft\Windows\CurrentVersion\App Paths\RENotepad.exe"), "").as_deref(), Some(r"C:\Test Apps\RENotepad\RENotepad.exe"));
        assert_eq!(get_sz(h, &reg.key("RegisteredApplications"), "RENotepad").as_deref(), Some(r"Software\Nikko Gonzales\RENotepad\Capabilities"));
        assert_eq!(value_names(h, &reg.key(r"Nikko Gonzales\RENotepad\Capabilities\FileAssociations")).len(), 17);
        assert_eq!(value_names(h, &reg.key(r"Classes\Applications\RENotepad.exe\SupportedTypes")).len(), 17);
        for e in exts() {
            assert_eq!(get_sz(h, &reg.key(&format!(r"Classes\.{e}\OpenWithProgids")), PROG_ID).as_deref(), Some(""), "{e}");
        }
        assert_eq!(get_sz(h, &reg.key(r"Classes\*\shell\RENotepad"), "").as_deref(), Some("Edit with RENotepad"));
        // A reinstall without editwith drops the menu entry.
        write_registry(&reg, &dir, &exe, &Tasks::default()).unwrap();
        assert!(!key_exists(h, &reg.key(r"Classes\*\shell\RENotepad")));
        assert_eq!(reg.previous_tasks(), Some(vec![]));

        remove_registry(&reg);
        for k in [r"Classes\RENotepad.txt", r"Classes\Applications\RENotepad.exe", "Nikko Gonzales", r"Microsoft\Windows\CurrentVersion\App Paths\RENotepad.exe", UNINSTALL_KEY, r"Classes\.md", r"Classes\.json"] {
            assert!(!key_exists(h, &reg.key(k)), "{k} left");
        }
        assert!(get_sz(h, &reg.key("RegisteredApplications"), "RENotepad").is_none());
        // The other app's entry stays, only ours went.
        assert_eq!(value_names(h, &reg.key(r"Classes\.txt\OpenWithProgids")), vec!["Other.txt".to_string()]);
        unsafe { std::env::remove_var("RENOTEPAD_SETUP_ROOT") };
        delete_tree(HKEY_CURRENT_USER, &root);
    }

    #[test]
    fn shortcut_carries_app_id() {
        use windows::core::{Interface, HSTRING};
        use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READ};
        use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
        use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let dir = std::env::temp_dir().join(format!("renotepad-setup-lnk-{}", std::process::id()));
        let lnk = dir.join("sub").join("RENotepad.lnk");
        let target = std::env::current_exe().unwrap();
        create_shortcut(&lnk, &target).unwrap();
        let id = unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            link.cast::<IPersistFile>().unwrap().Load(&HSTRING::from(lnk.as_os_str()), STGM_READ).unwrap();
            let pv = link.cast::<IPropertyStore>().unwrap().GetValue(&PKEY_APPUSERMODEL_ID).unwrap();
            windows::core::BSTR::try_from(&pv).unwrap().to_string()
        };
        assert_eq!(id, "NikkoGonzales.RENotepad");
        assert!(remove_file_any(&lnk));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An installed app with its shortcuts, in a temp folder: no registry, no real shortcut.
    fn installed(name: &str) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
        let base = std::env::temp_dir().join(format!("renotepad-setup-{name}-{}", std::process::id()));
        let (dir, programs, desktop) = (base.join("app"), base.join("Programs").join("RENotepad.lnk"), base.join("Desktop").join("RENotepad.lnk"));
        for f in [&dir.join(EXE), &dir.join("LICENSE.txt"), &programs, &desktop] {
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, b"x").unwrap();
        }
        (base, dir, programs, desktop)
    }

    /// Opens a file as a program that does not let others delete it.
    fn hold(path: &Path) -> std::fs::File {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE).open(path).unwrap()
    }

    #[test]
    fn uninstall_waits_for_a_shortcut_that_is_open_for_a_moment() {
        let (base, dir, programs, desktop) = installed("wait");
        let file = hold(&programs);
        let holder = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            drop(file);
        });
        let removed = uninstall_files(&dir, &programs, &desktop);
        holder.join().unwrap();
        assert_eq!((removed, programs.exists()), (Ok(()), false));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn uninstall_names_a_shortcut_that_stays_and_removes_the_rest() {
        let (base, dir, programs, desktop) = installed("stays");
        let file = hold(&programs);
        let removed = uninstall_files(&dir, &programs, &desktop);
        assert_eq!(removed, Err(programs.display().to_string()));
        assert_eq!((programs.exists(), desktop.exists(), dir.exists()), (true, false, false));
        drop(file);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn place_exe_replaces_and_leaves_no_temp() {
        let dir = std::env::temp_dir().join(format!("renotepad-setup-place-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("src.bin");
        std::fs::write(&src, b"new").unwrap();
        let dst = dir.join(EXE);
        std::fs::write(&dst, b"old").unwrap();
        place_exe(&src, &dst).unwrap();
        assert_eq!(std::fs::read(&dst).unwrap(), b"new");
        assert!(!dir.join(format!("{EXE}.new")).exists());
        // The same file: nothing to do.
        place_exe(&dst, &dst).unwrap();
        std::fs::write(dir.join(format!("{EXE}.old-1")), b"x").unwrap();
        remove_leftovers(&dir);
        assert!(!dir.join(format!("{EXE}.old-1")).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
