//! Outline quick-jump (Ctrl+Shift+O): zero-mutation in-memory heading picker
//! for Markdown (#..######) and Org-mode (*..******) documents.

use crate::{dialogs, i18n, markdown, org, theme, wide};
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateSolidBrush, DeleteObject, DrawTextW, FillRect, FrameRect, SelectObject, SetBkColor,
    SetBkMode, SetTextColor, DT_END_ELLIPSIS, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER,
    HBRUSH, HDC, HFONT, OPAQUE, TRANSPARENT,
};
use windows_sys::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, SetFocus, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const MAX_SHOWN: usize = 250;
const ID_FILTER: usize = 201;
const ID_LIST: usize = 202;
const EM_SETCUEBANNER: u32 = 0x1501;

/// Heading format mode for outline extraction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutlineMode {
    Markdown,
    Org,
    Auto,
}

impl OutlineMode {
    /// Choose the outline mode from an optional file path.
    pub fn from_path(path: Option<&str>) -> Self {
        match path {
            Some(p) if org::is_org(p) => OutlineMode::Org,
            Some(p) if markdown::is_markdown(p) => OutlineMode::Markdown,
            _ => OutlineMode::Auto,
        }
    }
}

/// A single extracted heading entry (1-based line number, level 1..=6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    pub level: u8,
    pub line: usize,
    pub title: String,
}

/// Parse a Markdown ATX heading (`#`..`######` followed by space/tab).
fn parse_markdown_heading(line: &str) -> Option<(u8, String)> {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && i < 3 && bytes[i] == b' ' {
        i += 1;
    }
    let start = i;
    while i < bytes.len() && bytes[i] == b'#' {
        i += 1;
    }
    let level = i - start;
    if !(1..=6).contains(&level) {
        return None;
    }
    if i >= bytes.len() || (bytes[i] != b' ' && bytes[i] != b'\t') {
        return None;
    }
    let mut rest = line[i..].trim();
    // Strip optional CommonMark closing sequence: trailing `#+` preceded by whitespace.
    if let Some(trimmed) = rest.strip_suffix('#') {
        let no_hashes = trimmed.trim_end_matches('#');
        if no_hashes.is_empty() {
            rest = "";
        } else if no_hashes.ends_with(' ') || no_hashes.ends_with('\t') {
            rest = no_hashes.trim_end();
        }
    }
    if rest.is_empty() {
        return None;
    }
    Some((level as u8, rest.to_string()))
}

/// Parse an Org-mode heading (`*`..`******` at column 0 followed by space/tab).
fn parse_org_heading(line: &str) -> Option<(u8, String)> {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && bytes[i] == b'*' {
        i += 1;
    }
    if !(1..=6).contains(&i) {
        return None;
    }
    if i >= bytes.len() || (bytes[i] != b' ' && bytes[i] != b'\t') {
        return None;
    }
    let title = line[i..].trim();
    if title.is_empty() {
        return None;
    }
    Some((i as u8, title.to_string()))
}

/// Detect an opening or closing Markdown fenced code delimiter (``` or ~~~).
fn parse_md_fence(line: &str) -> Option<(u8, usize, bool)> {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && i < 3 && bytes[i] == b' ' {
        i += 1;
    }
    let ch = *bytes.get(i)?;
    if ch != b'`' && ch != b'~' {
        return None;
    }
    let start = i;
    while i < bytes.len() && bytes[i] == ch {
        i += 1;
    }
    let len = i - start;
    if len < 3 {
        return None;
    }
    let rest = line[i..].trim();
    // Backtick info strings cannot contain backticks per CommonMark.
    if ch == b'`' && rest.contains('`') {
        return None;
    }
    Some((ch, len, rest.is_empty()))
}

/// True when `line` starts an Org `#+BEGIN_SRC` block (case-insensitive).
fn is_org_begin_src(line: &str) -> bool {
    let t = line.trim_start();
    if t.len() < 11 {
        return false;
    }
    let prefix = &t.as_bytes()[..11];
    prefix.eq_ignore_ascii_case(b"#+BEGIN_SRC")
        && (t.len() == 11 || matches!(t.as_bytes()[11], b' ' | b'\t'))
}

/// True when `line` ends an Org `#+END_SRC` block (case-insensitive).
fn is_org_end_src(line: &str) -> bool {
    let t = line.trim();
    t.len() == 9 && t.as_bytes().eq_ignore_ascii_case(b"#+END_SRC")
}

/// Split `text` into lines on CRLF, LF or bare CR, matching the editor.
/// `str::lines` only handles CRLF/LF, so a CR-only file would be one line.
fn split_lines(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let bytes = rest.as_bytes();
        let end = bytes.iter().position(|&b| b == b'\n' || b == b'\r').unwrap_or(bytes.len());
        let line = &rest[..end];
        // Skip the break: CRLF is one break, bare CR or LF is one break.
        let skip = if end >= bytes.len() {
            end
        } else if bytes[end] == b'\r' && bytes.get(end + 1) == Some(&b'\n') {
            end + 2
        } else {
            end + 1
        };
        rest = &rest[skip..];
        Some(line)
    })
}

/// Extract Markdown and/or Org-mode headings from `text` in memory without mutating it.
/// Skips headings inside Markdown fenced code blocks and Org `#+BEGIN_SRC` blocks.
pub fn extract_headings(text: &str, mode: OutlineMode) -> Vec<Heading> {
    let allow_md = matches!(mode, OutlineMode::Markdown | OutlineMode::Auto);
    let allow_org = matches!(mode, OutlineMode::Org | OutlineMode::Auto);

    let mut out = Vec::new();
    let mut md_fence: Option<(u8, usize)> = None;
    let mut in_org_src = false;

    for (idx, line) in split_lines(text).enumerate() {
        if let Some((fch, flen)) = md_fence {
            if let Some((c, l, only_ws)) = parse_md_fence(line) {
                if c == fch && l >= flen && only_ws {
                    md_fence = None;
                }
            }
            continue;
        }
        if in_org_src {
            if is_org_end_src(line) {
                in_org_src = false;
            }
            continue;
        }

        if allow_md {
            if let Some((c, l, _)) = parse_md_fence(line) {
                md_fence = Some((c, l));
                continue;
            }
        }
        if allow_org && is_org_begin_src(line) {
            in_org_src = true;
            continue;
        }

        if allow_md {
            if let Some((level, title)) = parse_markdown_heading(line) {
                out.push(Heading { level, line: idx + 1, title });
                continue;
            }
        }
        if allow_org {
            if let Some((level, title)) = parse_org_heading(line) {
                out.push(Heading { level, line: idx + 1, title });
            }
        }
    }
    out
}

/// Unicode-aware case-insensitive fuzzy/substring score (higher is better).
pub fn fuzzy_score(query: &str, candidate: &str) -> Option<i32> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Some(0);
    }
    let c = candidate.to_lowercase();
    if c == q {
        return Some(10_000);
    }
    if c.starts_with(&q) {
        return Some(8_000 - (c.chars().count() as i32));
    }
    if let Some(byte_pos) = c.find(&q) {
        let char_pos = c[..byte_pos].chars().count() as i32;
        return Some(6_000 - char_pos * 4 - (c.chars().count() as i32));
    }

    let q_chars: Vec<char> = q.chars().collect();
    let c_chars: Vec<char> = c.chars().collect();
    let mut qi = 0usize;
    let mut score: i32 = 1_000;
    let mut prev_match: Option<usize> = None;

    for (idx, &ch) in c_chars.iter().enumerate() {
        if ch == q_chars[qi] {
            qi += 1;
            if let Some(pm) = prev_match {
                if idx == pm + 1 {
                    score += 18;
                }
            }
            if idx == 0 || matches!(c_chars[idx - 1], ' ' | '/' | '_' | '-' | ':' | '.') {
                score += 24;
            }
            prev_match = Some(idx);
            if qi == q_chars.len() {
                return Some(score - (c_chars.len() as i32));
            }
        }
    }
    None
}

/// Filter and rank `headings` against `query`, returning at most `limit` matches.
/// Empty queries preserve document order.
pub fn filter_headings<'a>(headings: &'a [Heading], query: &str, limit: usize) -> Vec<&'a Heading> {
    if query.trim().is_empty() {
        return headings.iter().take(limit).collect();
    }
    let mut scored: Vec<(i32, usize, &Heading)> = headings
        .iter()
        .enumerate()
        .filter_map(|(i, h)| fuzzy_score(query, &h.title).map(|sc| (sc, i, h)))
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    scored.truncate(limit);
    scored.into_iter().map(|(_, _, h)| h).collect()
}

// ------------------------------------------------------------ Win32 modal UI

struct State {
    headings: Vec<Heading>,
    shown: Vec<Heading>,
    chosen_line: Option<usize>,
    done: bool,
    edit: HWND,
    list: HWND,
    font: HFONT,
    bg_brush: HBRUSH,
    ctrl_brush: HBRUSH,
    sel_brush: HBRUSH,
    sep_brush: HBRUSH,
    accent_brush: HBRUSH,
    bg_color: COLORREF,
    ctrl_color: COLORREF,
    fg_color: COLORREF,
    muted_color: COLORREF,
    pad_x: i32,
    bar_inset: i32,
    indent_step: i32,
    line_col_w: i32,
    accent_w: i32,
    edit_frame: RECT,
    list_frame: RECT,
    orig_edit_proc: WNDPROC,
    orig_list_proc: WNDPROC,
}

static mut STATE: *mut State = std::ptr::null_mut();

/// Open the Outline quick-jump modal palette and return the chosen 1-based line number.
pub fn show(owner: HWND, headings: &[Heading]) -> Option<usize> {
    if headings.is_empty() {
        return None;
    }
    let pal = theme::palette();
    let dpi = unsafe { GetDpiForWindow(owner).max(96) };
    let s = |v: i32| (v * dpi as i32 + 48) / 96;

    let class = wide("RENotepadOutline");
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
        let dark = theme::is_dark();
        let bg_brush = CreateSolidBrush(pal.strip);
        let ctrl_brush = CreateSolidBrush(pal.surface);
        let sel_brush = CreateSolidBrush(if dark {
            theme::rgb(52, 52, 52)
        } else {
            theme::rgb(224, 236, 250)
        });
        let sep_brush = CreateSolidBrush(pal.separator);
        let accent_brush = CreateSolidBrush(if dark {
            theme::rgb(96, 205, 255)
        } else {
            theme::rgb(0, 103, 192)
        });

        let mut st = Box::new(State {
            headings: headings.to_vec(),
            shown: Vec::new(),
            chosen_line: None,
            done: false,
            edit: std::ptr::null_mut(),
            list: std::ptr::null_mut(),
            font,
            bg_brush,
            ctrl_brush,
            sel_brush,
            sep_brush,
            accent_brush,
            bg_color: pal.strip,
            ctrl_color: pal.surface,
            fg_color: pal.text,
            muted_color: pal.text_secondary,
            pad_x: s(10),
            bar_inset: s(3).max(1),
            indent_step: s(14),
            line_col_w: s(56),
            accent_w: s(3).max(2),
            edit_frame: RECT { left: 0, top: 0, right: 0, bottom: 0 },
            list_frame: RECT { left: 0, top: 0, right: 0, bottom: 0 },
            orig_edit_proc: None,
            orig_list_proc: None,
        });
        STATE = &mut *st;

        let w = s(500);
        let h = s(380);
        let title = wide(i18n::tr().outline_title);
        let hwnd = CreateWindowExW(
            WS_EX_DLGMODALFRAME,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_CAPTION | WS_SYSMENU,
            0,
            0,
            w,
            h,
            owner,
            std::ptr::null_mut(),
            dialogs::hinstance(),
            std::ptr::null(),
        );
        theme::apply_window(hwnd);

        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut rc);
        let pad = s(10);
        let eh = s(26);
        let cw = rc.right - pad * 2;
        let ly = pad + eh + s(10);
        let lh = rc.bottom - ly - pad;
        st.edit_frame = RECT {
            left: pad - 1,
            top: pad - 1,
            right: pad + cw + 1,
            bottom: pad + eh + 1,
        };
        st.list_frame = RECT {
            left: pad - 1,
            top: ly - 1,
            right: pad + cw + 1,
            bottom: ly + lh + 1,
        };

        let edit = CreateWindowExW(
            0,
            wide("EDIT").as_ptr(),
            std::ptr::null(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | 0x0080u32, /* ES_AUTOHSCROLL */
            pad,
            pad,
            cw,
            eh,
            hwnd,
            ID_FILTER as HMENU,
            dialogs::hinstance(),
            std::ptr::null(),
        );
        let list = CreateWindowExW(
            0,
            wide("LISTBOX").as_ptr(),
            std::ptr::null(),
            WS_CHILD | WS_VISIBLE | WS_VSCROLL | WS_TABSTOP | 0x0151u32,
            /* LBS_NOTIFY | LBS_NOINTEGRALHEIGHT | LBS_OWNERDRAWFIXED | LBS_HASSTRINGS */
            pad,
            ly,
            cw,
            lh,
            hwnd,
            ID_LIST as HMENU,
            dialogs::hinstance(),
            std::ptr::null(),
        );
        SendMessageW(edit, WM_SETFONT, font as WPARAM, 0);
        let cue = wide(i18n::tr().outline_filter_placeholder);
        SendMessageW(edit, EM_SETCUEBANNER, 1, cue.as_ptr() as LPARAM);
        let m = (s(6) as usize) | ((s(6) as usize) << 16);
        SendMessageW(edit, 0x00D3u32 /* EM_SETMARGINS */, 3, m as LPARAM);
        SendMessageW(list, WM_SETFONT, font as WPARAM, 0);
        SendMessageW(list, 0x01A0u32 /* LB_SETITEMHEIGHT */, 0, s(26) as LPARAM);
        theme::apply_control(list, "Explorer");

        let prev_edit = SetWindowLongPtrW(edit, GWLP_WNDPROC, edit_proc as *const () as isize);
        let prev_list = SetWindowLongPtrW(list, GWLP_WNDPROC, list_proc as *const () as isize);
        st.edit = edit;
        st.list = list;
        st.orig_edit_proc = std::mem::transmute::<isize, WNDPROC>(prev_edit);
        st.orig_list_proc = std::mem::transmute::<isize, WNDPROC>(prev_list);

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
        DeleteObject(sel_brush);
        DeleteObject(sep_brush);
        DeleteObject(accent_brush);
        STATE = std::ptr::null_mut();

        st.chosen_line
    }
}

unsafe fn refill(st: &mut State, query: &str) {
    SendMessageW(st.list, WM_SETREDRAW, 0, 0);
    SendMessageW(st.list, 0x0184u32 /* LB_RESETCONTENT */, 0, 0);
    st.shown = filter_headings(&st.headings, query, MAX_SHOWN)
        .into_iter()
        .cloned()
        .collect();
    for item in &st.shown {
        let w = wide(&item.title);
        SendMessageW(st.list, 0x0180u32 /* LB_ADDSTRING */, 0, w.as_ptr() as LPARAM);
    }
    if !st.shown.is_empty() {
        SendMessageW(st.list, 0x0186u32 /* LB_SETCURSEL */, 0, 0);
    }
    SendMessageW(st.list, WM_SETREDRAW, 1, 0);
}

unsafe fn accept(st: &mut State) {
    let idx = SendMessageW(st.list, 0x0188u32 /* LB_GETCURSEL */, 0, 0);
    if idx >= 0 && (idx as usize) < st.shown.len() {
        st.chosen_line = Some(st.shown[idx as usize].line);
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
            let cur = SendMessageW(st.list, 0x0188u32 /* LB_GETCURSEL */, 0, 0);
            let count = st.shown.len() as isize;
            if count > 0 {
                let next = if vk == VK_DOWN {
                    (cur + 1).min(count - 1)
                } else {
                    (cur - 1).max(0)
                };
                SendMessageW(st.list, 0x0186u32 /* LB_SETCURSEL */, next as WPARAM, 0);
            }
            return 0;
        }
    }
    CallWindowProcW(st.orig_edit_proc, hwnd, msg, wp, lp)
}

unsafe extern "system" fn list_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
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
    }
    let r = CallWindowProcW(st.orig_list_proc, hwnd, msg, wp, lp);
    if msg == WM_LBUTTONUP {
        // Accept only when the click hit an actual item. LB_ITEMFROMPOINT:
        // low word = index, high word = 0 inside an item, nonzero outside.
        let hit = SendMessageW(st.list, 0x01A9u32 /* LB_ITEMFROMPOINT */, 0, lp);
        let idx = (hit & 0xFFFF) as usize;
        let inside = ((hit >> 16) & 0xFFFF) == 0 && idx < st.shown.len();
        if inside {
            SendMessageW(st.list, 0x0186u32 /* LB_SETCURSEL */, idx as WPARAM, 0);
            accept(st);
        }
    }
    r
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
            let hdc = wp as HDC;
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            FillRect(hdc, &rc, st.bg_brush);
            FrameRect(hdc, &st.edit_frame, st.sep_brush);
            FrameRect(hdc, &st.list_frame, st.sep_brush);
            1
        }
        WM_DRAWITEM => {
            let dis = &*(lp as *const DRAWITEMSTRUCT);
            if dis.itemID == u32::MAX {
                return 1;
            }
            let selected = (dis.itemState & 0x0001) != 0;
            FillRect(
                dis.hDC,
                &dis.rcItem,
                if selected { st.sel_brush } else { st.ctrl_brush },
            );
            if selected {
                let bar = RECT {
                    left: dis.rcItem.left,
                    top: dis.rcItem.top + st.bar_inset,
                    right: dis.rcItem.left + st.accent_w,
                    bottom: dis.rcItem.bottom - st.bar_inset,
                };
                FillRect(dis.hDC, &bar, st.accent_brush);
            }
            if let Some(item) = st.shown.get(dis.itemID as usize) {
                let indent = (item.level.saturating_sub(1) as i32) * st.indent_step;
                let mut tr = dis.rcItem;
                tr.left += st.pad_x + indent;
                tr.right = (dis.rcItem.right - st.line_col_w - st.pad_x).max(tr.left);

                let prev = SelectObject(dis.hDC, st.font);
                SetBkMode(dis.hDC, TRANSPARENT as i32);
                SetTextColor(dis.hDC, st.fg_color);
                let w = wide(&item.title);
                DrawTextW(
                    dis.hDC,
                    w.as_ptr(),
                    (w.len().saturating_sub(1)) as i32,
                    &mut tr,
                    DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
                );

                let mut lr = dis.rcItem;
                lr.left = (dis.rcItem.right - st.line_col_w - st.pad_x).max(dis.rcItem.left);
                lr.right = dis.rcItem.right - st.pad_x;
                SetTextColor(dis.hDC, st.muted_color);
                let line_label = wide(&format!("{} {}", i18n::tr().status_ln, item.line));
                DrawTextW(
                    dis.hDC,
                    line_label.as_ptr(),
                    (line_label.len().saturating_sub(1)) as i32,
                    &mut lr,
                    DT_SINGLELINE | DT_VCENTER | DT_RIGHT | DT_NOPREFIX,
                );
                SelectObject(dis.hDC, prev);
            }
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
    fn extracts_markdown_headings_and_skips_fenced_code() {
        let doc = "\
# Intro
Some text
## Setup ##
```markdown
# Not a heading
## Also inside backticks
```
~~~
### Inside tildes
~~~
### Deep Dive
#### Level 4
##### Level 5
###### Level 6
####### Too many hashes
#NoSpace
";
        let hs = extract_headings(doc, OutlineMode::Markdown);
        assert_eq!(
            hs,
            vec![
                Heading { level: 1, line: 1, title: "Intro".into() },
                Heading { level: 2, line: 3, title: "Setup".into() },
                Heading { level: 3, line: 11, title: "Deep Dive".into() },
                Heading { level: 4, line: 12, title: "Level 4".into() },
                Heading { level: 5, line: 13, title: "Level 5".into() },
                Heading { level: 6, line: 14, title: "Level 6".into() },
            ]
        );
    }

    #[test]
    fn extracts_org_headings_and_skips_begin_src_blocks() {
        let doc = "\
#+TITLE: Roadmap
* TODO Release Plan :work:
Body line
#+BEGIN_SRC org
* Not a heading inside src
** Also ignored
#+END_SRC
** DONE Ship Outline
#+begin_src rust
* Still ignored lowercase
#+end_src
*** Verify Tests
****** Level 6
******* Level 7 ignored
*NotHeading
";
        let hs = extract_headings(doc, OutlineMode::Org);
        assert_eq!(
            hs,
            vec![
                Heading { level: 1, line: 2, title: "TODO Release Plan :work:".into() },
                Heading { level: 2, line: 8, title: "DONE Ship Outline".into() },
                Heading { level: 3, line: 12, title: "Verify Tests".into() },
                Heading { level: 6, line: 13, title: "Level 6".into() },
            ]
        );
    }

    #[test]
    fn auto_mode_handles_both_markdown_and_org_and_respects_fences() {
        let doc = "\
# Markdown Top
* Org Top
```
# Skipped MD
```
#+BEGIN_SRC text
* Skipped Org
#+END_SRC
## Markdown Sub
** Org Sub
";
        let hs = extract_headings(doc, OutlineMode::Auto);
        assert_eq!(hs.len(), 4);
        assert_eq!(hs[0], Heading { level: 1, line: 1, title: "Markdown Top".into() });
        assert_eq!(hs[1], Heading { level: 1, line: 2, title: "Org Top".into() });
        assert_eq!(hs[2], Heading { level: 2, line: 9, title: "Markdown Sub".into() });
        assert_eq!(hs[3], Heading { level: 2, line: 10, title: "Org Sub".into() });
    }

    #[test]
    fn fuzzy_filter_ranks_matches_and_preserves_order_on_empty_query() {
        let hs = vec![
            Heading { level: 1, line: 1, title: "Getting Started".into() },
            Heading { level: 2, line: 10, title: "Configuration Options".into() },
            Heading { level: 2, line: 25, title: "Config".into() },
            Heading { level: 2, line: 40, title: "中文标题测试".into() },
        ];
        let all = filter_headings(&hs, "", 50);
        assert_eq!(all.len(), 4);
        assert_eq!(all[0].line, 1);
        assert_eq!(all[3].line, 40);

        let cfg = filter_headings(&hs, "config", 50);
        assert_eq!(cfg.len(), 2);
        assert_eq!(cfg[0].title, "Config");
        assert_eq!(cfg[1].title, "Configuration Options");

        let subseq = filter_headings(&hs, "gstr", 50);
        assert_eq!(subseq.len(), 1);
        assert_eq!(subseq[0].title, "Getting Started");

        let cjk = filter_headings(&hs, "标题", 50);
        assert_eq!(cjk.len(), 1);
        assert_eq!(cjk[0].line, 40);

        assert!(filter_headings(&hs, "zzzzz", 50).is_empty());
    }

    #[test]
    fn extracts_cr_only_markdown_headings() {
        let doc = "# One\rBody\r## Two\r```\r# Hidden\r```\r### Three\r";
        let hs = extract_headings(doc, OutlineMode::Markdown);
        assert_eq!(hs, vec![Heading { level: 1, line: 1, title: "One".into() }, Heading { level: 2, line: 3, title: "Two".into() }, Heading { level: 3, line: 7, title: "Three".into() }]);
    }

    #[test]
    fn extracts_cr_only_org_headings() {
        let doc = "* One\rBody\r#+BEGIN_SRC org\r* Hidden\r#+END_SRC\r** Two\r";
        let hs = extract_headings(doc, OutlineMode::Org);
        assert_eq!(hs, vec![Heading { level: 1, line: 1, title: "One".into() }, Heading { level: 2, line: 6, title: "Two".into() }]);
    }

    #[test]
    fn extracts_mixed_line_endings_with_editor_line_numbers() {
        let doc = "# A\r\n\n## B\r### C\n#### D\r\n";
        let hs = extract_headings(doc, OutlineMode::Markdown);
        assert_eq!(hs, vec![Heading { level: 1, line: 1, title: "A".into() }, Heading { level: 2, line: 3, title: "B".into() }, Heading { level: 3, line: 4, title: "C".into() }, Heading { level: 4, line: 5, title: "D".into() }]);
    }

    #[test]
    fn mode_from_path_detects_org_and_markdown() {
        assert_eq!(OutlineMode::from_path(Some("notes.org")), OutlineMode::Org);
        assert_eq!(OutlineMode::from_path(Some("README.md")), OutlineMode::Markdown);
        assert_eq!(OutlineMode::from_path(Some("notes.txt")), OutlineMode::Auto);
        assert_eq!(OutlineMode::from_path(None), OutlineMode::Auto);
    }
}
