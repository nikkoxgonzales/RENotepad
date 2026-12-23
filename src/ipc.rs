//! Single-instance IPC: forwards file open requests from a newly launched
//! process to an existing visible RENotepad window via WM_COPYDATA.

use crate::{app::APP_NAME, text, wide};
use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, EnumWindows, GetClassNameW, GetPropW, GetWindowThreadProcessId, IsWindowVisible,
    SendMessageTimeoutW, SetPropW, SMTO_ABORTIFHUNG, WM_COPYDATA,
};

/// Magic dwData identifier for WM_COPYDATA open-files payloads ("RENP").
pub const COPYDATA_OPEN_FILES: usize = 0x5245_4E50;

/// The dwData of this app's messages. A portable copy has its own number, so
/// it and the installed app (also an older version) refuse each other's files.
pub fn copydata_id() -> usize {
    COPYDATA_OPEN_FILES ^ crate::portable::id()
}

/// The window property with `portable::id`: the installed app has none (0).
const PORTABLE_PROP: &str = "RENotepad.Portable";

pub fn mark_window(hwnd: HWND) {
    let id = crate::portable::id();
    if id != 0 {
        unsafe { SetPropW(hwnd, wide(PORTABLE_PROP).as_ptr(), id as _) };
    }
}

const PAYLOAD_VERSION: u8 = 1;
const FLAG_FORCE_ANSI: u8 = 1 << 0;
const FLAG_FORCE_UNICODE: u8 = 1 << 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenFilesPayload {
    pub force_ansi: bool,
    pub force_unicode: bool,
    pub paths: Vec<String>,
}

/// Serialize an OpenFilesPayload into a compact binary buffer:
/// [version: u8][flags: u8][count: u32 LE]([byte_len: u32 LE][utf8 bytes])*
pub fn encode_payload(payload: &OpenFilesPayload) -> Vec<u8> {
    let mut flags = 0u8;
    if payload.force_ansi {
        flags |= FLAG_FORCE_ANSI;
    }
    if payload.force_unicode {
        flags |= FLAG_FORCE_UNICODE;
    }
    let count = payload.paths.len() as u32;
    let total_bytes: usize = 6 + payload.paths.iter().map(|p| 4 + p.len()).sum::<usize>();
    let mut out = Vec::with_capacity(total_bytes);
    out.push(PAYLOAD_VERSION);
    out.push(flags);
    out.extend_from_slice(&count.to_le_bytes());
    for p in &payload.paths {
        out.extend_from_slice(&(p.len() as u32).to_le_bytes());
        out.extend_from_slice(p.as_bytes());
    }
    out
}

/// Deserialize a WM_COPYDATA payload buffer back into OpenFilesPayload.
pub fn decode_payload(bytes: &[u8]) -> Option<OpenFilesPayload> {
    if bytes.len() < 6 || bytes[0] != PAYLOAD_VERSION {
        return None;
    }
    let flags = bytes[1];
    let count = u32::from_le_bytes([bytes[2], bytes[3], bytes[4], bytes[5]]) as usize;
    let mut pos = 6usize;
    let mut paths = Vec::with_capacity(count.min(256));
    for _ in 0..count {
        if pos + 4 > bytes.len() {
            return None;
        }
        let len = u32::from_le_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]) as usize;
        pos += 4;
        if pos + len > bytes.len() {
            return None;
        }
        let s = std::str::from_utf8(&bytes[pos..pos + len]).ok()?;
        if !s.is_empty() {
            paths.push(s.to_string());
        }
        pos += len;
    }
    if pos != bytes.len() || paths.is_empty() {
        return None;
    }
    Some(OpenFilesPayload {
        force_ansi: (flags & FLAG_FORCE_ANSI) != 0,
        force_unicode: (flags & FLAG_FORCE_UNICODE) != 0,
        paths,
    })
}

/// Decide whether this launch should forward its file arguments to an existing
/// window instead of creating a new window.
pub fn should_forward(args: &text::Args, open_in_existing_window: bool, test_mode: bool) -> bool {
    if !open_in_existing_window || test_mode {
        return false;
    }
    if args.new_window || args.test_instance || args.print || args.import_pins || args.import_recent || args.pin || args.toggle_pin || args.list_pins {
        return false;
    }
    !args.files.is_empty()
}

/// Resolve relative paths against the caller's working directory before sending
/// to another process that may have a different current directory.
pub fn resolve_paths(paths: &[String]) -> Vec<String> {
    paths
        .iter()
        .map(|p| {
            std::path::absolute(p)
                .map(|abs| abs.to_string_lossy().into_owned())
                .unwrap_or_else(|_| p.clone())
        })
        .collect()
}

struct EnumCtx {
    self_pid: u32,
    class_wide: Vec<u16>,
    prop_wide: Vec<u16>,
    portable_id: usize,
    found: HWND,
}

unsafe extern "system" fn enum_windows_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam as *mut EnumCtx);
    if IsWindowVisible(hwnd) == 0 {
        return 1;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == 0 || pid == ctx.self_pid {
        return 1;
    }
    let mut buf = [0u16; 64];
    let n = GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
    if n > 0 {
        let target_len = ctx.class_wide.len().saturating_sub(1);
        if n as usize == target_len && buf[..target_len] == ctx.class_wide[..target_len] && GetPropW(hwnd, ctx.prop_wide.as_ptr()) as usize == ctx.portable_id {
            ctx.found = hwnd;
            return 0;
        }
    }
    1
}

/// Find an existing visible top-level RENotepad window belonging to another process
/// of the same copy: the installed app, or this portable folder.
pub fn find_existing_window() -> Option<HWND> {
    unsafe {
        let mut ctx = EnumCtx {
            self_pid: GetCurrentProcessId(),
            class_wide: wide(APP_NAME),
            prop_wide: wide(PORTABLE_PROP),
            portable_id: crate::portable::id(),
            found: std::ptr::null_mut(),
        };
        EnumWindows(Some(enum_windows_proc), &mut ctx as *mut EnumCtx as LPARAM);
        if ctx.found.is_null() { None } else { Some(ctx.found) }
    }
}

/// Send the encoded file-open payload to an existing RENotepad window.
/// Returns true if the target window acknowledged the message.
pub fn forward_to_existing(target: HWND, payload: &OpenFilesPayload) -> bool {
    let encoded = encode_payload(payload);
    unsafe {
        let mut target_pid = 0u32;
        GetWindowThreadProcessId(target, &mut target_pid);
        if target_pid != 0 {
            AllowSetForegroundWindow(target_pid);
        }
        let cds = COPYDATASTRUCT {
            dwData: copydata_id(),
            cbData: encoded.len() as u32,
            lpData: encoded.as_ptr() as *mut _,
        };
        let mut result: usize = 0;
        let ok = SendMessageTimeoutW(
            target,
            WM_COPYDATA,
            0,
            &cds as *const COPYDATASTRUCT as LPARAM,
            SMTO_ABORTIFHUNG,
            3000,
            &mut result,
        );
        ok != 0 && result != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_roundtrip_single_and_multiple() {
        let p = OpenFilesPayload {
            force_ansi: true,
            force_unicode: false,
            paths: vec![
                r"C:\docs\hello world.txt".into(),
                r"D:\notes\日本語_中文.md".into(),
            ],
        };
        let bytes = encode_payload(&p);
        assert_eq!(decode_payload(&bytes), Some(p));
    }

    #[test]
    fn payload_roundtrip_unicode_flag() {
        let p = OpenFilesPayload {
            force_ansi: false,
            force_unicode: true,
            paths: vec![r"C:\a.txt".into()],
        };
        let bytes = encode_payload(&p);
        assert_eq!(decode_payload(&bytes), Some(p));
    }

    #[test]
    fn decode_rejects_invalid_buffers() {
        assert_eq!(decode_payload(&[]), None);
        assert_eq!(decode_payload(&[1, 0, 0, 0, 0, 0]), None); // 0 paths
        assert_eq!(decode_payload(&[2, 0, 1, 0, 0, 0, 1, 0, 0, 0, b'a']), None); // wrong version
        assert_eq!(decode_payload(&[1, 0, 1, 0, 0, 0, 5, 0, 0, 0, b'a']), None); // truncated
        assert_eq!(decode_payload(&[1, 0, 1, 0, 0, 0, 1, 0, 0, 0, b'a', 0]), None); // trailing junk
        assert_eq!(decode_payload(&[1, 0, 1, 0, 0, 0, 2, 0, 0, 0, 0xFF, 0xFE]), None); // bad UTF-8
        assert_eq!(decode_payload(&[1, 0, 1, 0, 0, 0, 1, 0]), None); // truncated entry length header
    }

    #[test]
    fn decode_payload_skips_trailing_empty_entry_at_exact_end() {
        // count = 2: first entry "a" (len 1), second entry "" (len 0) right at buffer end (pos + 4 == len)
        let buf = [1, 0, 2, 0, 0, 0, 1, 0, 0, 0, b'a', 0, 0, 0, 0];
        assert_eq!(
            decode_payload(&buf),
            Some(OpenFilesPayload { force_ansi: false, force_unicode: false, paths: vec!["a".into()] })
        );
    }

    #[test]
    fn should_forward_respects_flags_and_settings() {
        let file_args = text::parse_args(r#""RENotepad.exe" "C:\tmp\a.txt""#);
        assert!(should_forward(&file_args, true, false));
        assert!(!should_forward(&file_args, false, false));
        assert!(!should_forward(&file_args, true, true));

        let empty_args = text::parse_args(r#""RENotepad.exe""#);
        assert!(!should_forward(&empty_args, true, false));

        let new_win = text::parse_args(r#""RENotepad.exe" --new-window "C:\tmp\a.txt""#);
        assert!(!should_forward(&new_win, true, false));

        let test_inst = text::parse_args(r#""RENotepad.exe" --test-instance "C:\tmp\a.txt""#);
        assert!(!should_forward(&test_inst, true, false));

        let print_args = text::parse_args(r#""RENotepad.exe" /P "C:\tmp\a.txt""#);
        assert!(!should_forward(&print_args, true, false));

        let pin_args = text::parse_args(r#""RENotepad.exe" /PinToJumpList "C:\tmp\a.txt""#);
        assert!(!should_forward(&pin_args, true, false));

        let toggle_args = text::parse_args(r#""RENotepad.exe" /ToggleJumpListPin "C:\tmp\a.txt""#);
        assert!(!should_forward(&toggle_args, true, false));

        let list_args = text::parse_args(r#""RENotepad.exe" /ListJumpListPins"#);
        assert!(!should_forward(&list_args, true, false));

        let import_pins = text::parse_args(r#""RENotepad.exe" /ImportNotepadPins "C:\tmp\a.txt""#);
        assert!(!should_forward(&import_pins, true, false));

        let import_recent = text::parse_args(r#""RENotepad.exe" /ImportNotepadRecent "C:\tmp\a.txt""#);
        assert!(!should_forward(&import_recent, true, false));
    }

    #[test]
    fn resolve_paths_makes_relative_paths_absolute() {
        let abs = r"C:\tmp\already_abs.txt".to_string();
        let resolved = resolve_paths(&["notes.txt".into(), abs.clone()]);
        assert_eq!(resolved.len(), 2);
        assert!(std::path::Path::new(&resolved[0]).is_absolute());
        assert!(resolved[0].ends_with("notes.txt"));
        assert_eq!(resolved[1], abs);
    }
}
