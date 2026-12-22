//! Windows file associations and Default Apps integration.
//! Reads UserChoiceLatest / UserChoice for default status, manages flexible
//! per-user HKCU registrations (built-in + custom extensions) without admin,
//! and opens Windows 11 Default Apps directly to RENotepad.

use crate::{dialogs, jumplist, theme, wide};
use windows_sys::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::Shell::{SHChangeNotify, ShellExecuteW, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const PROG_ID: &str = "RENotepad.txt";
const APP_REG_NAME: &str = "RENotepad";
const CAP_SUBKEY: &str = r"Nikko Gonzales\RENotepad\Capabilities";

/// The 17 built-in extensions registered by the installer.
pub const BUILTIN_EXTS: &[(&str, &str)] = &[
    ("txt", "Text document"),
    ("log", "Log file"),
    ("ini", "Configuration file"),
    ("cfg", "Config file"),
    ("conf", "Config file"),
    ("md", "Markdown document"),
    ("csv", "Comma-separated values"),
    ("tsv", "Tab-separated values"),
    ("json", "JSON document"),
    ("jsonl", "JSON Lines"),
    ("ndjson", "Newline-delimited JSON"),
    ("xml", "XML document"),
    ("yaml", "YAML document"),
    ("yml", "YAML document"),
    ("toml", "TOML config"),
    ("nfo", "Info file"),
    ("srt", "Subtitle file"),
];

/// Optional HKCU prefix override for isolated tests (e.g. "Software\RENotepad.Test\Assoc").
fn root_prefix() -> String {
    std::env::var("RENOTEPAD_ASSOC_ROOT")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Software".to_string())
}

/// Normalizes user input like ".RS ", "py", " .env " into "rs", "py", "env".
/// Returns None for empty or invalid extensions.
pub fn normalize_ext(raw: &str) -> Option<String> {
    let s = raw.trim().trim_start_matches('.').to_ascii_lowercase();
    if s.is_empty() || s.len() > 16 {
        return None;
    }
    if !s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'+') {
        return None;
    }
    Some(s)
}

fn reg_get_string(root: HKEY, subkey: &str, name: &str) -> Option<String> {
    let sk = wide(subkey);
    let vn = wide(name);
    let mut hkey: HKEY = std::ptr::null_mut();
    unsafe {
        if RegOpenKeyExW(root, sk.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return None;
        }
        let mut ty: u32 = 0;
        let mut bytes: u32 = 0;
        let rc = RegQueryValueExW(hkey, vn.as_ptr(), std::ptr::null(), &mut ty, std::ptr::null_mut(), &mut bytes);
        if rc != 0 || (ty != REG_SZ && ty != REG_EXPAND_SZ) || bytes < 2 {
            RegCloseKey(hkey);
            return None;
        }
        let mut buf = vec![0u16; (bytes as usize).div_ceil(2)];
        let mut len = bytes;
        let ok = RegQueryValueExW(hkey, vn.as_ptr(), std::ptr::null(), &mut ty, buf.as_mut_ptr().cast(), &mut len) == 0;
        RegCloseKey(hkey);
        if !ok {
            return None;
        }
        while buf.last() == Some(&0) {
            buf.pop();
        }
        Some(String::from_utf16_lossy(&buf))
    }
}

fn reg_set_string(root: HKEY, subkey: &str, name: &str, value: &str) -> bool {
    let sk = wide(subkey);
    let vn = wide(name);
    let vv = wide(value);
    let mut hkey: HKEY = std::ptr::null_mut();
    unsafe {
        if RegCreateKeyExW(root, sk.as_ptr(), 0, std::ptr::null(), 0, KEY_WRITE, std::ptr::null(), &mut hkey, std::ptr::null_mut()) != 0 {
            return false;
        }
        let ok = RegSetValueExW(hkey, vn.as_ptr(), 0, REG_SZ, vv.as_ptr().cast(), (vv.len() * 2) as u32) == 0;
        RegCloseKey(hkey);
        ok
    }
}

fn reg_delete_value(root: HKEY, subkey: &str, name: &str) {
    let sk = wide(subkey);
    let vn = wide(name);
    let mut hkey: HKEY = std::ptr::null_mut();
    unsafe {
        if RegOpenKeyExW(root, sk.as_ptr(), 0, KEY_WRITE, &mut hkey) == 0 {
            RegDeleteValueW(hkey, vn.as_ptr());
            RegCloseKey(hkey);
        }
    }
}

fn reg_enum_value_names(root: HKEY, subkey: &str) -> Vec<String> {
    let sk = wide(subkey);
    let mut hkey: HKEY = std::ptr::null_mut();
    let mut out = Vec::new();
    unsafe {
        if RegOpenKeyExW(root, sk.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return out;
        }
        let mut idx: u32 = 0;
        let mut buf = [0u16; 256];
        loop {
            let mut len = buf.len() as u32;
            let rc = RegEnumValueW(hkey, idx, buf.as_mut_ptr(), &mut len, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
            if rc != 0 {
                break;
            }
            out.push(String::from_utf16_lossy(&buf[..len as usize]));
            idx += 1;
        }
        RegCloseKey(hkey);
    }
    out
}

/// True when Windows currently routes `.ext` to RENotepad.
pub fn is_default_for(ext: &str) -> bool {
    let Some(ext) = normalize_ext(ext) else { return false };
    let latest = format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.{ext}\UserChoiceLatest\ProgId");
    if let Some(p) = reg_get_string(HKEY_CURRENT_USER, &latest, "ProgId") {
        return p.eq_ignore_ascii_case(PROG_ID);
    }
    let legacy = format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.{ext}\UserChoice");
    reg_get_string(HKEY_CURRENT_USER, &legacy, "ProgId")
        .is_some_and(|p| p.eq_ignore_ascii_case(PROG_ID))
}

pub fn is_default_txt() -> bool {
    if let Ok(v) = std::env::var("RENOTEPAD_FORCE_DEFAULT") {
        return v == "1";
    }
    is_default_for("txt")
}

/// True when a registry key exists (even with no values).
fn reg_key_exists(root: HKEY, subkey: &str) -> bool {
    let sk = wide(subkey);
    let mut hkey: HKEY = std::ptr::null_mut();
    unsafe {
        if RegOpenKeyExW(root, sk.as_ptr(), 0, KEY_READ, &mut hkey) == 0 {
            RegCloseKey(hkey);
            true
        } else {
            false
        }
    }
}

/// Creates a registry key if absent; never deletes it or its values.
fn reg_ensure_key(root: HKEY, subkey: &str) {
    let sk = wide(subkey);
    let mut hkey: HKEY = std::ptr::null_mut();
    unsafe {
        if RegCreateKeyExW(root, sk.as_ptr(), 0, std::ptr::null(), 0, KEY_WRITE, std::ptr::null(), &mut hkey, std::ptr::null_mut()) == 0 {
            RegCloseKey(hkey);
        }
    }
}

fn normalize_exts(names: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut exts: Vec<String> = names.into_iter().filter_map(|n| normalize_ext(&n)).collect();
    exts.sort();
    exts.dedup();
    exts
}

/// Picks the registered extensions. An existing HKCU FileAssociations key is
/// authoritative even when empty (the user unchecked every type); only an
/// absent HKCU key falls back to HKLM (all-users installs).
fn pick_registered_exts(hkcu_key_exists: bool, hkcu: Vec<String>, hklm: Vec<String>) -> Vec<String> {
    if hkcu_key_exists {
        normalize_exts(hkcu)
    } else {
        normalize_exts(hklm)
    }
}

/// Lists all extensions currently registered under RENotepad Capabilities\FileAssociations.
pub fn registered_exts() -> Vec<String> {
    let prefix = root_prefix();
    let key = format!(r"{prefix}\{CAP_SUBKEY}\FileAssociations");
    let hkcu_exists = reg_key_exists(HKEY_CURRENT_USER, &key);
    let hkcu = reg_enum_value_names(HKEY_CURRENT_USER, &key);
    let hklm = if !hkcu_exists && prefix == "Software" {
        reg_enum_value_names(HKEY_LOCAL_MACHINE, &key)
    } else {
        Vec::new()
    };
    pick_registered_exts(hkcu_exists, hkcu, hklm)
}

/// The resource id of the file icon in the exe (build.rs). The app icon is 1.
const FILE_ICON_ID: u16 = 2;

/// The DefaultIcon value for the files that `exe` opens. A minus sign: by
/// resource id, not by position.
pub fn file_icon(exe: &str) -> String {
    format!("{exe},-{FILE_ICON_ID}")
}

/// The registry command `command` starts `exe`.
pub fn opens(command: &str, exe: &str) -> bool {
    command.to_lowercase().starts_with(&format!("\"{}\"", exe.to_lowercase()))
}

/// Gives the user's files of `exe` the file icon, where an older version (the app
/// icon, or Windows' text icon) or Windows itself (Open with: no icon at all)
/// left another. Only in keys that open `exe`: a copy elsewhere can be too old to
/// have the icon. An icon that the user chose stays. True: a value changed.
fn update_icons(prefix: &str, exe: &str) -> bool {
    // Windows names the second key when the user picks the app in Open with.
    let app_key = format!(r"Applications\{}", exe.rsplit('\\').next().unwrap_or(exe));
    let mut changed = false;
    for key in [PROG_ID, &app_key] {
        let key = format!(r"{prefix}\Classes\{key}");
        let opens_exe = reg_get_string(HKEY_CURRENT_USER, &format!(r"{key}\shell\open\command"), "").is_some_and(|c| opens(&c, exe));
        let icon_key = format!(r"{key}\DefaultIcon");
        let old = reg_get_string(HKEY_CURRENT_USER, &icon_key, "")
            .is_none_or(|i| i.eq_ignore_ascii_case(&format!("{exe},0")) || i.to_ascii_lowercase().ends_with(r"\imageres.dll,-102"));
        if opens_exe && old {
            changed |= reg_set_string(HKEY_CURRENT_USER, &icon_key, "", &file_icon(exe));
        }
    }
    changed
}

/// `update_icons` at a start of the app and after Setup. Windows hears of it only
/// when a value changed. A UI test (RENOTEPAD_KEY) needs a root of its own.
pub fn fix_file_icons(exe: &std::path::Path) {
    let prefix = root_prefix();
    let real = prefix == "Software";
    if (real && crate::settings::is_test_mode()) || !update_icons(&prefix, &exe.to_string_lossy()) {
        return;
    }
    if real {
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, std::ptr::null(), std::ptr::null()) };
    }
}

/// Ensures the HKCU ProgID and RegisteredApplications entries exist.
pub fn ensure_registered_base() {
    let prefix = root_prefix();
    let exe = std::env::current_exe()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| "RENotepad.exe".into());
    let prog_key = format!(r"{prefix}\Classes\{PROG_ID}");
    reg_set_string(HKEY_CURRENT_USER, &prog_key, "", "Text Document");
    reg_set_string(HKEY_CURRENT_USER, &prog_key, "AppUserModelID", jumplist::APP_ID);
    reg_set_string(HKEY_CURRENT_USER, &format!(r"{prog_key}\DefaultIcon"), "", &file_icon(&exe));
    reg_set_string(HKEY_CURRENT_USER, &format!(r"{prog_key}\shell\open\command"), "", &format!("\"{exe}\" \"%1\""));

    let cap_key = format!(r"{prefix}\{CAP_SUBKEY}");
    reg_set_string(HKEY_CURRENT_USER, &cap_key, "ApplicationName", APP_REG_NAME);
    reg_set_string(HKEY_CURRENT_USER, &cap_key, "ApplicationDescription", "Fast, lightweight Windows 11-style text editor.");
    reg_set_string(HKEY_CURRENT_USER, &format!(r"{prefix}\RegisteredApplications"), APP_REG_NAME, &cap_key);
}

/// Updates HKCU Capabilities\FileAssociations and OpenWithProgids to match `exts`.
pub fn set_registered_exts(exts: &[String]) {
    ensure_registered_base();
    let prefix = root_prefix();
    let fa_key = format!(r"{prefix}\{CAP_SUBKEY}\FileAssociations");
    let prev = registered_exts();
    let wanted: Vec<String> = exts.iter().filter_map(|e| normalize_ext(e)).collect();

    for old in &prev {
        if !wanted.iter().any(|w| w == old) {
            reg_delete_value(HKEY_CURRENT_USER, &fa_key, &format!(".{old}"));
            reg_delete_value(HKEY_CURRENT_USER, &format!(r"{prefix}\Classes\.{old}\OpenWithProgids"), PROG_ID);
        }
    }
    for ext in &wanted {
        reg_set_string(HKEY_CURRENT_USER, &fa_key, &format!(".{ext}"), PROG_ID);
        reg_set_string(HKEY_CURRENT_USER, &format!(r"{prefix}\Classes\.{ext}\OpenWithProgids"), PROG_ID, "");
    }
    // Keep the HKCU key present even when every type was unchecked, so
    // registered_exts treats the empty list as authoritative and does not
    // resurrect HKLM types.
    reg_ensure_key(HKEY_CURRENT_USER, &fa_key);
    if prefix == "Software" {
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, std::ptr::null(), std::ptr::null()) };
    }
}

/// Opens Windows 11 Default Apps directly to RENotepad.
pub fn open_default_apps() {
    let has_hkcu = reg_get_string(HKEY_CURRENT_USER, r"Software\RegisteredApplications", APP_REG_NAME).is_some();
    let has_hklm = reg_get_string(HKEY_LOCAL_MACHINE, r"Software\RegisteredApplications", APP_REG_NAME).is_some();
    let uri = if has_hkcu {
        "ms-settings:defaultapps?registeredAppUser=RENotepad"
    } else if has_hklm {
        "ms-settings:defaultapps?registeredAppMachine=RENotepad"
    } else {
        // Portable / unregistered run: register built-in types in HKCU first.
        let defaults: Vec<String> = BUILTIN_EXTS.iter().map(|(e, _)| (*e).to_string()).collect();
        set_registered_exts(&defaults);
        "ms-settings:defaultapps?registeredAppUser=RENotepad"
    };
    let verb = wide("open");
    let target = wide(uri);
    unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), target.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
}

// ------------------------------------------------------------- settings dialog

const IDC_LIST: u16 = 301;
const IDC_CUSTOM_EDIT: u16 = 302;
const IDC_ADD_BTN: u16 = 303;
const IDC_REMOVE_BTN: u16 = 304;
const IDC_OPEN_WIN_BTN: u16 = 305;
const IDC_SAVE_BTN: u16 = IDOK as u16;
const IDC_CANCEL_BTN: u16 = IDCANCEL as u16;

struct Row {
    ext: String,
    desc: String,
    custom: bool,
    checked: bool,
    is_default: bool,
}

struct DlgState {
    rows: Vec<Row>,
}

fn build_rows() -> Vec<Row> {
    let reg = registered_exts();
    let mut rows = Vec::new();
    for (ext, desc) in BUILTIN_EXTS {
        let checked = reg.iter().any(|r| r == ext);
        rows.push(Row {
            ext: (*ext).to_string(),
            desc: (*desc).to_string(),
            custom: false,
            checked,
            is_default: is_default_for(ext),
        });
    }
    for ext in reg {
        if !BUILTIN_EXTS.iter().any(|(b, _)| *b == ext) {
            rows.push(Row {
                is_default: is_default_for(&ext),
                ext,
                desc: "Custom extension".to_string(),
                custom: true,
                checked: true,
            });
        }
    }
    rows
}

unsafe fn populate_list(lv: HWND, rows: &[Row]) {
    SendMessageW(lv, LVM_DELETEALLITEMS, 0, 0);
    for (i, r) in rows.iter().enumerate() {
        let mut ext_w = wide(&format!(".{}", r.ext));
        let mut item: LVITEMW = std::mem::zeroed();
        item.mask = LVIF_TEXT;
        item.iItem = i as i32;
        item.pszText = ext_w.as_mut_ptr();
        SendMessageW(lv, LVM_INSERTITEMW, 0, &item as *const _ as LPARAM);

        let mut desc_w = wide(&r.desc);
        let mut sub1: LVITEMW = std::mem::zeroed();
        sub1.iSubItem = 1;
        sub1.pszText = desc_w.as_mut_ptr();
        SendMessageW(lv, LVM_SETITEMTEXTW, i, &sub1 as *const _ as LPARAM);

        let status = if r.is_default { "Default" } else if r.checked { "Registered" } else { "Off" };
        let mut st_w = wide(status);
        let mut sub2: LVITEMW = std::mem::zeroed();
        sub2.iSubItem = 2;
        sub2.pszText = st_w.as_mut_ptr();
        SendMessageW(lv, LVM_SETITEMTEXTW, i, &sub2 as *const _ as LPARAM);

        // Checkbox state: 2 = checked, 1 = unchecked (1-based state image index).
        let mut st_item: LVITEMW = std::mem::zeroed();
        st_item.stateMask = LVIS_STATEIMAGEMASK;
        st_item.state = if r.checked { 2u32 << 12 } else { 1u32 << 12 };
        SendMessageW(lv, LVM_SETITEMSTATE, i, &st_item as *const _ as LPARAM);
    }
}

unsafe fn sync_checks_from_list(lv: HWND, rows: &mut [Row]) {
    for (i, r) in rows.iter_mut().enumerate() {
        let state = SendMessageW(lv, LVM_GETITEMSTATE, i, LVIS_STATEIMAGEMASK as LPARAM) as u32;
        r.checked = (state >> 12) == 2;
    }
}

unsafe extern "system" fn dlg_proc(dlg: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> isize {
    if let Some(r) = theme::dialog_color_msg(msg, wparam) {
        return r;
    }
    match msg {
        WM_INITDIALOG => {
            SetWindowLongPtrW(dlg, GWLP_USERDATA, lparam);
            let st = &mut *(lparam as *mut DlgState);
            theme::apply_dialog(dlg);
            dialogs::center_on_owner(dlg);

            let lv = GetDlgItem(dlg, IDC_LIST as i32);
            SendMessageW(lv, LVM_SETEXTENDEDLISTVIEWSTYLE, 0, (LVS_EX_CHECKBOXES | LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER) as LPARAM);
            if theme::is_dark() {
                theme::apply_control(lv, "DarkMode_Explorer");
                SendMessageW(lv, LVM_SETBKCOLOR, 0, theme::EDIT_BG as LPARAM);
                SendMessageW(lv, LVM_SETTEXTBKCOLOR, 0, theme::EDIT_BG as LPARAM);
                SendMessageW(lv, LVM_SETTEXTCOLOR, 0, theme::EDIT_FG as LPARAM);
            }
            let cols = [("Extension", 88), ("Description", 172), ("Status", 88)];
            for (idx, (title, width)) in cols.iter().enumerate() {
                let mut tw = wide(title);
                let mut col: LVCOLUMNW = std::mem::zeroed();
                col.mask = LVCF_TEXT | LVCF_WIDTH;
                col.cx = *width;
                col.pszText = tw.as_mut_ptr();
                SendMessageW(lv, LVM_INSERTCOLUMNW, idx, &col as *const _ as LPARAM);
            }
            populate_list(lv, &st.rows);
            1
        }
        WM_COMMAND => {
            let ptr = GetWindowLongPtrW(dlg, GWLP_USERDATA) as *mut DlgState;
            if ptr.is_null() {
                return 0;
            }
            let st = &mut *ptr;
            let id = (wparam & 0xFFFF) as u16;
            let lv = GetDlgItem(dlg, IDC_LIST as i32);
            match id {
                IDC_ADD_BTN => {
                    sync_checks_from_list(lv, &mut st.rows);
                    let raw = dialogs::get_text(GetDlgItem(dlg, IDC_CUSTOM_EDIT as i32));
                    for part in raw.split(|c: char| c == ',' || c == ';' || c.is_whitespace()) {
                        if let Some(ext) = normalize_ext(part) {
                            if let Some(existing) = st.rows.iter_mut().find(|r| r.ext == ext) {
                                existing.checked = true;
                            } else {
                                st.rows.push(Row {
                                    is_default: is_default_for(&ext),
                                    ext,
                                    desc: "Custom extension".to_string(),
                                    custom: true,
                                    checked: true,
                                });
                            }
                        }
                    }
                    dialogs::set_text(GetDlgItem(dlg, IDC_CUSTOM_EDIT as i32), "");
                    populate_list(lv, &st.rows);
                    1
                }
                IDC_REMOVE_BTN => {
                    sync_checks_from_list(lv, &mut st.rows);
                    let sel = SendMessageW(lv, LVM_GETNEXTITEM, usize::MAX, LVNI_SELECTED as LPARAM);
                    if sel >= 0 && (sel as usize) < st.rows.len() && st.rows[sel as usize].custom {
                        st.rows.remove(sel as usize);
                        populate_list(lv, &st.rows);
                    }
                    1
                }
                IDC_OPEN_WIN_BTN => {
                    sync_checks_from_list(lv, &mut st.rows);
                    let chosen: Vec<String> = st.rows.iter().filter(|r| r.checked).map(|r| r.ext.clone()).collect();
                    set_registered_exts(&chosen);
                    open_default_apps();
                    1
                }
                IDC_SAVE_BTN => {
                    sync_checks_from_list(lv, &mut st.rows);
                    let chosen: Vec<String> = st.rows.iter().filter(|r| r.checked).map(|r| r.ext.clone()).collect();
                    set_registered_exts(&chosen);
                    EndDialog(dlg, IDOK as isize);
                    1
                }
                IDC_CANCEL_BTN => {
                    EndDialog(dlg, IDCANCEL as isize);
                    1
                }
                _ => 0,
            }
        }
        WM_CLOSE => {
            EndDialog(dlg, IDCANCEL as isize);
            1
        }
        _ => 0,
    }
}

/// Shows the File Associations settings dialog.
pub fn show_dialog(owner: HWND) -> bool {
    let mut t = dialogs::Template::new("File associations", 0, 268, 224);
    t.label("Choose file types RENotepad registers for (per-user, no admin needed):", 10, 8, 248, 12);
    // SysListView32 via custom class in template? Use CreateWindowExW? Template::item takes ordinal.
    // Let us add a custom SysListView32 item helper or build directly.
    drop(t);
    show_dialog_impl(owner)
}

fn show_dialog_impl(owner: HWND) -> bool {
    // Build DLGTEMPLATE with SysListView32 control.
    let mut words: Vec<u16> = Vec::new();
    let push_u32 = |w: &mut Vec<u16>, v: u32| {
        w.push(v as u16);
        w.push((v >> 16) as u16);
    };
    let push_str = |w: &mut Vec<u16>, s: &str| {
        w.extend(s.encode_utf16());
        w.push(0);
    };
    let style = DS_SETFONT as u32 | DS_MODALFRAME as u32 | WS_POPUP | WS_CAPTION | WS_SYSMENU;
    push_u32(&mut words, style);
    push_u32(&mut words, 0);
    words.push(8); // item count
    for v in [0i16, 0, 268, 228] {
        words.push(v as u16);
    }
    words.push(0);
    words.push(0);
    let tr = crate::i18n::tr();
    push_str(&mut words, tr.assoc_title);
    words.push(9);
    push_str(&mut words, "Segoe UI");

    let add_ord = |w: &mut Vec<u16>, class: u16, text: &str, id: u16, st: u32, x: i16, y: i16, cx: i16, cy: i16| {
        if w.len() % 2 == 1 { w.push(0); }
        push_u32(w, WS_CHILD | WS_VISIBLE | st);
        push_u32(w, 0);
        for v in [x, y, cx, cy] { w.push(v as u16); }
        w.push(id);
        w.push(0xFFFF);
        w.push(class);
        push_str(w, text);
        w.push(0);
    };
    let add_cls = |w: &mut Vec<u16>, class: &str, text: &str, id: u16, st: u32, x: i16, y: i16, cx: i16, cy: i16| {
        if w.len() % 2 == 1 { w.push(0); }
        push_u32(w, WS_CHILD | WS_VISIBLE | st);
        push_u32(w, 0);
        for v in [x, y, cx, cy] { w.push(v as u16); }
        w.push(id);
        push_str(w, class);
        push_str(w, text);
        w.push(0);
    };

    // 1. Header label
    add_ord(&mut words, dialogs::STATIC, tr.assoc_header, 0xFFFF, 0, 10, 8, 248, 16);
    // 2. SysListView32
    add_cls(&mut words, "SysListView32", "", IDC_LIST, WS_BORDER | WS_TABSTOP | LVS_REPORT | LVS_SINGLESEL | LVS_SHOWSELALWAYS, 10, 28, 248, 134);
    // 3. Custom extension edit
    add_ord(&mut words, dialogs::EDIT, "", IDC_CUSTOM_EDIT, WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32, 10, 170, 118, 14);
    // 4. Add button
    add_ord(&mut words, dialogs::BUTTON, tr.assoc_add_ext, IDC_ADD_BTN, WS_TABSTOP | BS_PUSHBUTTON as u32, 134, 169, 54, 15);
    // 5. Remove custom button
    add_ord(&mut words, dialogs::BUTTON, tr.assoc_remove, IDC_REMOVE_BTN, WS_TABSTOP | BS_PUSHBUTTON as u32, 194, 169, 64, 15);
    // 6. Open Windows Default Apps
    add_ord(&mut words, dialogs::BUTTON, tr.assoc_win_defaults, IDC_OPEN_WIN_BTN, WS_TABSTOP | BS_PUSHBUTTON as u32, 10, 202, 110, 16);
    // 7. Save
    add_ord(&mut words, dialogs::BUTTON, tr.dlg_save, IDC_SAVE_BTN, WS_TABSTOP | BS_DEFPUSHBUTTON as u32, 148, 202, 52, 16);
    // 8. Cancel
    add_ord(&mut words, dialogs::BUTTON, tr.dlg_cancel, IDC_CANCEL_BTN, WS_TABSTOP | BS_PUSHBUTTON as u32, 206, 202, 52, 16);

    let mut state = DlgState { rows: build_rows() };
    let rc = unsafe {
        DialogBoxIndirectParamW(
            dialogs::hinstance(),
            words.as_ptr().cast(),
            owner,
            Some(dlg_proc),
            &mut state as *mut DlgState as LPARAM,
        )
    };
    rc == IDOK as isize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_ext_handles_dots_case_and_invalid() {
        assert_eq!(normalize_ext(".TXT"), Some("txt".into()));
        assert_eq!(normalize_ext("  .rs  "), Some("rs".into()));
        assert_eq!(normalize_ext("c++"), Some("c++".into()));
        assert_eq!(normalize_ext(""), None);
        assert_eq!(normalize_ext("..."), None);
        assert_eq!(normalize_ext("a/b"), None);
    }

    #[test]
    fn absent_hkcu_key_falls_back_to_hklm() {
        assert_eq!(
            pick_registered_exts(false, Vec::new(), vec![".txt".into(), ".log".into()]),
            vec!["log".to_string(), "txt".to_string()]
        );
    }

    #[test]
    fn existing_empty_hkcu_key_is_authoritative_over_hklm() {
        assert_eq!(
            pick_registered_exts(true, Vec::new(), vec![".txt".into(), ".log".into()]),
            Vec::<String>::new()
        );
    }

    // Registry tests share the RENOTEPAD_ASSOC_ROOT env var; serialize them.
    static REGISTRY_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn empty_set_creates_fa_key_and_reads_empty() {
        let _guard = REGISTRY_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let root = r"Software\RENotepad.Test.AssocEmpty";
        unsafe { std::env::set_var("RENOTEPAD_ASSOC_ROOT", root); }
        set_registered_exts(&["txt".into()]);
        let fa_key = format!(r"{root}\{CAP_SUBKEY}\FileAssociations");
        assert!(reg_key_exists(HKEY_CURRENT_USER, &fa_key));
        set_registered_exts(&[]);
        assert!(reg_key_exists(HKEY_CURRENT_USER, &fa_key), "empty set must keep the HKCU FileAssociations key");
        assert_eq!(registered_exts(), Vec::<String>::new());
        unsafe {
            std::env::remove_var("RENOTEPAD_ASSOC_ROOT");
            let w = wide(root);
            let _ = windows_sys::Win32::System::Registry::RegDeleteTreeW(
                windows_sys::Win32::System::Registry::HKEY_CURRENT_USER,
                w.as_ptr(),
            );
        }
    }

    /// Runs `f` with a registry prefix of its own, and removes it after.
    fn with_root(name: &str, f: impl Fn(&str)) {
        let root = format!(r"Software\RENotepad.Test.{name}.{}", std::process::id());
        f(&root);
        let w = wide(&root);
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, w.as_ptr()) };
    }

    const EXE: &str = r"C:\Test Apps\RENotepad.exe";

    fn set_key(root: &str, key: &str, exe: &str, icon: Option<&str>) {
        reg_set_string(HKEY_CURRENT_USER, &format!(r"{root}\Classes\{key}\shell\open\command"), "", &format!("\"{exe}\" \"%1\""));
        if let Some(i) = icon {
            reg_set_string(HKEY_CURRENT_USER, &format!(r"{root}\Classes\{key}\DefaultIcon"), "", i);
        }
    }

    fn icon_of(root: &str, key: &str) -> Option<String> {
        reg_get_string(HKEY_CURRENT_USER, &format!(r"{root}\Classes\{key}\DefaultIcon"), "")
    }

    #[test]
    fn an_old_app_icon_on_files_becomes_the_file_icon_once() {
        with_root("IconOld", |root| {
            set_key(root, PROG_ID, EXE, Some(r"c:\test apps\RENotepad.exe,0"));
            set_key(root, r"Applications\RENotepad.exe", EXE, Some(r"C:\Test Apps\RENotepad.exe,0"));
            assert!(update_icons(root, EXE));
            assert_eq!(icon_of(root, PROG_ID).as_deref(), Some(r"C:\Test Apps\RENotepad.exe,-2"));
            assert_eq!(icon_of(root, r"Applications\RENotepad.exe").as_deref(), Some(r"C:\Test Apps\RENotepad.exe,-2"));
            assert!(!update_icons(root, EXE), "a second start changes nothing");
        });
    }

    #[test]
    fn the_windows_text_icon_and_a_missing_icon_become_the_file_icon() {
        with_root("IconNone", |root| {
            set_key(root, PROG_ID, EXE, Some(r"%SystemRoot%\System32\imageres.dll,-102"));
            set_key(root, r"Applications\RENotepad.exe", EXE, None);
            assert!(update_icons(root, EXE));
            assert_eq!(icon_of(root, PROG_ID), Some(file_icon(EXE)));
            assert_eq!(icon_of(root, r"Applications\RENotepad.exe"), Some(file_icon(EXE)));
        });
    }

    #[test]
    fn another_copy_and_a_chosen_icon_stay() {
        with_root("IconOther", |root| {
            set_key(root, PROG_ID, r"D:\Old\RENotepad.exe", Some(r"D:\Old\RENotepad.exe,0"));
            set_key(root, r"Applications\RENotepad.exe", EXE, Some(r"C:\my.ico"));
            assert!(!update_icons(root, EXE));
            assert_eq!(icon_of(root, PROG_ID).as_deref(), Some(r"D:\Old\RENotepad.exe,0"));
            assert_eq!(icon_of(root, r"Applications\RENotepad.exe").as_deref(), Some(r"C:\my.ico"));
        });
    }

    #[test]
    fn no_registration_gets_no_key() {
        with_root("IconAbsent", |root| {
            assert!(!update_icons(root, EXE));
            assert!(!reg_key_exists(HKEY_CURRENT_USER, root));
        });
    }

    #[test]
    fn isolated_registry_roundtrip() {
        let _guard = REGISTRY_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let root = r"Software\RENotepad.Test.Assoc";
        unsafe { std::env::set_var("RENOTEPAD_ASSOC_ROOT", root); }
        set_registered_exts(&["txt".into(), "rs".into(), "env".into()]);
        let got = registered_exts();
        assert!(got.iter().any(|e| e == "txt"));
        assert!(got.iter().any(|e| e == "rs"));
        assert!(got.iter().any(|e| e == "env"));
        let exe = std::env::current_exe().unwrap();
        assert_eq!(icon_of(root, PROG_ID), Some(file_icon(&exe.to_string_lossy())));
        set_registered_exts(&["txt".into()]);
        let got2 = registered_exts();
        assert!(got2.iter().any(|e| e == "txt"));
        assert!(!got2.iter().any(|e| e == "rs"));
        assert!(!got2.iter().any(|e| e == "env"));
        unsafe {
            std::env::remove_var("RENOTEPAD_ASSOC_ROOT");
            let w = wide(root);
            let _ = windows_sys::Win32::System::Registry::RegDeleteTreeW(
                windows_sys::Win32::System::Registry::HKEY_CURRENT_USER,
                w.as_ptr(),
            );
        }
    }
}