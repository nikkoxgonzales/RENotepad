//! Quick Open (Ctrl+Shift+P): lightweight fuzzy file picker over the active
//! folder pane root (or the active file's parent folder).

use crate::{dialogs, theme, wide};
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateSolidBrush, DeleteObject, FillRect, SetBkColor, SetBkMode, SetTextColor, HBRUSH, HDC,
    OPAQUE,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, SetFocus, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const MAX_FILES: usize = 4000;
const MAX_DEPTH: usize = 8;
const MAX_SHOWN: usize = 60;

const ID_FILTER: usize = 201;
const ID_LIST: usize = 202;

const SKIP_DIRS: &[&str] = &[".git", "target", "node_modules", ".hg", ".svn", "__pycache__"];

/// Collect relative file paths under `root`, skipping heavy VCS/build dirs.
pub fn collect_files(root: &Path, show_hidden: bool, max_files: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack: Vec<(PathBuf, String, usize)> = vec![(root.to_path_buf(), String::new(), 0)];
    while let Some((dir, prefix, depth)) = stack.pop() {
        if out.len() >= max_files || depth > MAX_DEPTH {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        let mut subdirs = Vec::new();
        for entry in rd.flatten() {
            if out.len() >= max_files {
                break;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if !show_hidden && name.starts_with('.') {
                continue;
            }
            let Ok(ft) = entry.file_type() else { continue };
            let rel = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            if ft.is_dir() {
                if SKIP_DIRS.iter().any(|s| s.eq_ignore_ascii_case(&name)) {
                    continue;
                }
                subdirs.push((entry.path(), rel, depth + 1));
            } else if ft.is_file() {
                out.push(rel);
            }
        }
        for sd in subdirs.into_iter().rev() {
            stack.push(sd);
        }
    }
    out.sort_by_key(|a| a.to_ascii_lowercase());
    out
}

/// Zero-allocation ASCII case-insensitive substring search.
fn find_icase(hay: &[u8], needle_low: &[u8]) -> Option<usize> {
    let n = needle_low.len();
    if n == 0 {
        return Some(0);
    }
    if n > hay.len() {
        return None;
    }
    let first = needle_low[0];
    for i in 0..=hay.len() - n {
        if hay[i].to_ascii_lowercase() == first
            && hay[i + 1..i + n].iter().zip(&needle_low[1..]).all(|(&a, &b)| a.to_ascii_lowercase() == b)
        {
            return Some(i);
        }
    }
    None
}

/// Zero-allocation scorer given a pre-lowercased query byte slice.
pub fn fuzzy_score_lower(q: &[u8], candidate: &str) -> Option<i32> {
    if q.is_empty() {
        return Some(0);
    }
    let c = candidate.as_bytes();
    let base_start = c.iter().rposition(|&b| b == b'/').map_or(0, |i| i + 1);
    let base = &c[base_start..];

    if base.len() == q.len() && base.iter().zip(q).all(|(&a, &b)| a.to_ascii_lowercase() == b) {
        return Some(10_000);
    }
    if base.len() >= q.len() && base[..q.len()].iter().zip(q).all(|(&a, &b)| a.to_ascii_lowercase() == b) {
        return Some(8_000 - (base.len() as i32));
    }
    if let Some(pos) = find_icase(base, q) {
        return Some(6_000 - (pos as i32 * 4) - (base.len() as i32));
    }
    if let Some(pos) = find_icase(c, q) {
        return Some(4_000 - (pos as i32 * 2) - (c.len() as i32));
    }

    let mut score: i32 = 1_000;
    let mut qi = 0usize;
    let mut prev_match: Option<usize> = None;
    for (idx, &raw) in c.iter().enumerate() {
        if raw.to_ascii_lowercase() == q[qi] {
            qi += 1;
            if let Some(pm) = prev_match {
                if idx == pm + 1 {
                    score += 18;
                }
            }
            if idx == 0 || idx == base_start || matches!(c[idx - 1], b'/' | b'_' | b'-' | b'.') {
                score += 24;
            }
            if idx >= base_start {
                score += 8;
            }
            prev_match = Some(idx);
            if qi == q.len() {
                return Some(score - (c.len() as i32));
            }
        }
    }
    None
}

/// Case-insensitive fuzzy/substring score (higher is better, None = no match).
#[cfg(test)]
pub fn fuzzy_score(query: &str, candidate: &str) -> Option<i32> {
    let q = query.trim().to_ascii_lowercase();
    fuzzy_score_lower(q.as_bytes(), candidate)
}

/// Filter and rank `files` against `query`, returning at most `limit` matches.
pub fn filter_files<'a>(files: &'a [String], query: &str, limit: usize) -> Vec<&'a str> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return files.iter().take(limit).map(String::as_str).collect();
    }
    let qb = q.as_bytes();
    let mut scored: Vec<(i32, &str)> = files
        .iter()
        .filter_map(|f| fuzzy_score_lower(qb, f).map(|sc| (sc, f.as_str())))
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    scored.truncate(limit);
    scored.into_iter().map(|(_, s)| s).collect()
}

// ------------------------------------------------------------ Win32 modal UI

struct State {
    files: Vec<String>,
    shown: Vec<String>,
    chosen: Option<String>,
    done: bool,
    edit: HWND,
    list: HWND,
    bg_brush: HBRUSH,
    ctrl_brush: HBRUSH,
    bg_color: COLORREF,
    ctrl_color: COLORREF,
    fg_color: COLORREF,
    orig_edit_proc: WNDPROC,
}

static mut STATE: *mut State = std::ptr::null_mut();

/// Open the Quick Open modal dialog and return the chosen full path, if any.
pub fn show(owner: HWND, root: &Path, show_hidden: bool) -> Option<PathBuf> {
    let files = collect_files(root, show_hidden, MAX_FILES);
    if files.is_empty() {
        return None;
    }
    let pal = theme::palette();
    let dpi = unsafe { GetDpiForWindow(owner).max(96) };
    let s = |v: i32| (v * dpi as i32 + 48) / 96;

    let class = wide("RENotepadQuickOpen");
    unsafe {
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: dialogs::hinstance(),
            hIcon: std::ptr::null_mut(),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class.as_ptr(),
            hIconSm: std::ptr::null_mut(),
        };
        RegisterClassExW(&wc);

        let font = theme::font(theme::ui_face(), 14, dpi);
        let bg_brush = CreateSolidBrush(pal.strip);
        let ctrl_brush = CreateSolidBrush(pal.surface);

        let mut st = Box::new(State {
            files,
            shown: Vec::new(),
            chosen: None,
            done: false,
            edit: std::ptr::null_mut(),
            list: std::ptr::null_mut(),
            bg_brush,
            ctrl_brush,
            bg_color: pal.strip,
            ctrl_color: pal.surface,
            fg_color: pal.text,
            orig_edit_proc: None,
        });
        STATE = &mut *st;

        let w = s(480);
        let h = s(360);
        let title = wide("Quick open");
        let hwnd = CreateWindowExW(
            WS_EX_DLGMODALFRAME,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_CAPTION | WS_SYSMENU,
            0, 0, w, h,
            owner,
            std::ptr::null_mut(),
            dialogs::hinstance(),
            std::ptr::null(),
        );
        theme::apply_window(hwnd);

        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut rc);
        let pad = s(10);
        let eh = s(28);
        let cw = rc.right - pad * 2;

        let edit = CreateWindowExW(
            WS_EX_CLIENTEDGE,
            wide("EDIT").as_ptr(),
            std::ptr::null(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | 0x0080u32 /* ES_AUTOHSCROLL */,
            pad, pad, cw, eh,
            hwnd,
            ID_FILTER as HMENU,
            dialogs::hinstance(),
            std::ptr::null(),
        );
        let list = CreateWindowExW(
            WS_EX_CLIENTEDGE,
            wide("LISTBOX").as_ptr(),
            std::ptr::null(),
            WS_CHILD | WS_VISIBLE | WS_VSCROLL | WS_TABSTOP | 0x0101u32 /* LBS_NOTIFY | LBS_NOINTEGRALHEIGHT */,
            pad, pad + eh + s(8), cw, rc.bottom - pad * 2 - eh - s(8),
            hwnd,
            ID_LIST as HMENU,
            dialogs::hinstance(),
            std::ptr::null(),
        );
        SendMessageW(edit, WM_SETFONT, font as WPARAM, 0);
        SendMessageW(list, WM_SETFONT, font as WPARAM, 0);
        theme::apply_control(list, "Explorer");

        let prev = SetWindowLongPtrW(edit, GWLP_WNDPROC, edit_proc as *const () as isize);
        st.edit = edit;
        st.list = list;
        st.orig_edit_proc = std::mem::transmute::<isize, WNDPROC>(prev);

        refill(&mut st, "");
        dialogs::center_on_owner(hwnd);
        EnableWindow(owner, 0);
        ShowWindow(hwnd, SW_SHOW);
        SetFocus(edit);

        let mut msg: MSG = std::mem::zeroed();
        while !st.done && GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        EnableWindow(owner, 1);
        DestroyWindow(hwnd);
        SetFocus(owner);
        DeleteObject(font);
        DeleteObject(bg_brush);
        DeleteObject(ctrl_brush);
        STATE = std::ptr::null_mut();

        st.chosen.map(|rel| root.join(rel.replace('/', "\\")))
    }
}

unsafe fn refill(st: &mut State, query: &str) {
    SendMessageW(st.list, WM_SETREDRAW, 0, 0);
    SendMessageW(st.list, 0x0184u32, 0, 0);
    st.shown = filter_files(&st.files, query, MAX_SHOWN)
        .into_iter()
        .map(String::from)
        .collect();
    for item in &st.shown {
        let w = wide(item);
        SendMessageW(st.list, 0x0180u32, 0, w.as_ptr() as LPARAM);
    }
    if !st.shown.is_empty() {
        SendMessageW(st.list, 0x0186u32, 0, 0);
    }
    SendMessageW(st.list, WM_SETREDRAW, 1, 0);
}

unsafe fn accept(st: &mut State) {
    let idx = SendMessageW(st.list, 0x0188u32, 0, 0);
    if idx >= 0 && (idx as usize) < st.shown.len() {
        st.chosen = Some(st.shown[idx as usize].clone());
    }
    st.done = true;
}

unsafe extern "system" fn edit_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if STATE.is_null() {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    let st = &mut *STATE;
    if msg == WM_KEYDOWN {
        let vk = wp as u16;
        if vk == VK_ESCAPE {
            st.done = true;
            return 0;
        }
        if vk == VK_RETURN {
            accept(st);
            return 0;
        }
        if vk == VK_DOWN || vk == VK_UP {
            let cur = SendMessageW(st.list, 0x0188u32, 0, 0);
            let count = st.shown.len() as isize;
            if count > 0 {
                let next = if vk == VK_DOWN { (cur + 1).min(count - 1) } else { (cur - 1).max(0) };
                SendMessageW(st.list, 0x0186u32, next as WPARAM, 0);
            }
            return 0;
        }
    }
    CallWindowProcW(st.orig_edit_proc, hwnd, msg, wp, lp)
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if STATE.is_null() {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    let st = &mut *STATE;
    match msg {
        WM_CLOSE => {
            st.done = true;
            0
        }
        WM_ERASEBKGND => {
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            FillRect(wp as HDC, &rc, st.bg_brush);
            1
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            let hdc = wp as HDC;
            SetTextColor(hdc, st.fg_color);
            SetBkColor(hdc, st.ctrl_color);
            SetBkMode(hdc, OPAQUE as i32);
            st.ctrl_brush as LRESULT
        }
        WM_CTLCOLORSTATIC => {
            let hdc = wp as HDC;
            SetTextColor(hdc, st.fg_color);
            SetBkColor(hdc, st.bg_color);
            st.bg_brush as LRESULT
        }
        WM_COMMAND => {
            let id = wp & 0xFFFF;
            let code = ((wp >> 16) & 0xFFFF) as u32;
            if id == ID_FILTER && code == EN_CHANGE {
                let q = dialogs::get_text(st.edit);
                refill(st, &q);
            } else if id == ID_LIST && code == 2u32 /* LBN_DBLCLK */ {
                accept(st);
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_ranks_exact_and_basename_above_deep_matches() {
        let files = vec![
            "docs/app_notes.md".to_string(),
            "src/app.rs".to_string(),
            "src/apple_pie.rs".to_string(),
            "tests/ui/smoke.ps1".to_string(),
        ];
        let res = filter_files(&files, "app.rs", 10);
        assert_eq!(res.first().copied(), Some("src/app.rs"));

        let res2 = filter_files(&files, "smk", 10);
        assert_eq!(res2, vec!["tests/ui/smoke.ps1"]);

        assert!(filter_files(&files, "zzzz", 10).is_empty());
    }

    #[test]
    fn collect_files_skips_git_and_hidden() {
        let dir = std::env::temp_dir().join(format!("renotepad-qo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join(".git/config"), "x").unwrap();
        std::fs::write(dir.join(".hidden"), "x").unwrap();
        std::fs::write(dir.join("src/main.rs"), "fn main() {}").unwrap();
        std::fs::write(dir.join("README.md"), "# hi").unwrap();

        let visible = collect_files(&dir, false, 100);
        assert_eq!(visible, vec!["README.md", "src/main.rs"]);

        let with_hidden = collect_files(&dir, true, 100);
        assert_eq!(with_hidden, vec![".hidden", "README.md", "src/main.rs"]);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
