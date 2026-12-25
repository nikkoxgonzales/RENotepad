//! The Markdown preview control: a read-only RichEdit (Msftedit.dll, part of
//! every Windows since XP SP1) that shows `markdown::to_rtf`. app.rs owns one per
//! tab while that tab previews. windows-sys 0.61 has no RichEdit module, so the
//! few messages and structs it needs are declared here.

mod copy;
pub use copy::copy_code;

use crate::markdown::{self, Colors};
use crate::encoding::{self, Encoding};
use crate::{dialogs, theme, wide};
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::System::LibraryLoader::{LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows_sys::Win32::UI::Controls::NMHDR;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const EM_STREAMIN: u32 = WM_USER + 73;
const SF_RTF: usize = 0x0002;

#[repr(C, packed(4))]
struct EditStream {
    cookie: usize,
    error: u32,
    callback: Option<unsafe extern "system" fn(usize, *mut u8, i32, *mut i32) -> u32>,
}

const EM_GETTEXTRANGE: u32 = WM_USER + 75;
const EM_SETBKGNDCOLOR: u32 = WM_USER + 67;
const EM_SETEVENTMASK: u32 = WM_USER + 69;
const EM_SETTEXTEX: u32 = WM_USER + 97;
const EM_GETSCROLLPOS: u32 = WM_USER + 221;
const EM_SETSCROLLPOS: u32 = WM_USER + 222;
const EM_SETEDITSTYLE: u32 = WM_USER + 204;
const EM_GETZOOM: u32 = WM_USER + 224;
const EM_GETRECT: u32 = 0x00B2;
/// Without it, table cell edges that have no border show as gray gridlines.
const SES_HIDEGRIDLINES: usize = 0x0002_0000;
const ENM_LINK: isize = 0x0400_0000;
const EN_LINK: u32 = 0x070B;
const EM_SETREADONLY: u32 = 0x00CF;

#[repr(C)]
struct SetTextEx {
    flags: u32,
    codepage: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CharRange {
    min: i32,
    max: i32,
}

#[repr(C)]
struct TextRange {
    chrg: CharRange,
    text: *mut u16,
}

/// richedit.h packs its structs to 4 bytes: on x64, wparam starts at offset 28, not 32.
#[repr(C, packed(4))]
struct EnLink {
    hdr: NMHDR,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    chrg: CharRange,
}

/// A hidden, read-only preview control.
pub fn create(parent: HWND, id: usize) -> HWND {
    unsafe {
        // Loaded once and kept: the class lives as long as the DLL.
        static LOADED: std::sync::Once = std::sync::Once::new();
        LOADED.call_once(|| {
            LoadLibraryExW(wide("Msftedit.dll").as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        });
        let class = wide("RICHEDIT50W");
        let style = WS_CHILD | WS_CLIPSIBLINGS | WS_VSCROLL | ES_MULTILINE as u32 | ES_READONLY as u32;
        let h = CreateWindowExW(0, class.as_ptr(), std::ptr::null(), style, 0, 0, 0, 0, parent, id as HMENU, dialogs::hinstance(), std::ptr::null());
        // RichEdit registers its own OLE drop target: drops go to the main window instead.
        crate::dragdrop::unregister_child(h);
        SendMessageW(h, EM_SETEVENTMASK, 0, ENM_LINK);
        SendMessageW(h, EM_SETEDITSTYLE, SES_HIDEGRIDLINES, SES_HIDEGRIDLINES as isize);
        h
    }
}

/// The window property that holds the preview's background color + 1 (0: none yet).
const BG_PROP: &str = "RENotepad.PreviewBg";

/// Set the control's background, and keep it for `paint_padding`.
fn set_background(h: HWND, bg: u32) {
    unsafe {
        SendMessageW(h, EM_SETBKGNDCOLOR, 0, bg as isize);
        let name = wide(BG_PROP);
        SetPropW(h, name.as_ptr(), (bg as usize + 1) as _);
    }
}

/// The preview pads its text with a format rect inset (`App::pad_edit`). RichEdit
/// scrolls and repaints only that rect, but it draws a line that crosses the
/// rect's top or bottom edge whole: table borders and tall CJK glyphs reach some
/// pixels into the padding. Nothing repainted the padding after that, so the
/// pixels stayed there after the line scrolled away (issue #126). Called after
/// each WM_PAINT, this fills the padding above and below the rect again.
pub fn paint_padding(h: HWND) {
    use windows_sys::Win32::Graphics::Gdi::{CreateSolidBrush, DeleteObject, FillRect, GetDC, ReleaseDC};
    unsafe {
        let name = wide(BG_PROP);
        let bg = GetPropW(h, name.as_ptr()) as usize;
        if bg == 0 {
            return;
        }
        let mut client: RECT = std::mem::zeroed();
        GetClientRect(h, &mut client);
        let mut text: RECT = std::mem::zeroed();
        SendMessageW(h, EM_GETRECT, 0, &mut text as *mut RECT as isize);
        let bands = padding_bands(client, text);
        if bands.is_empty() {
            return;
        }
        let dc = GetDC(h);
        let brush = CreateSolidBrush((bg - 1) as u32);
        for r in &bands {
            FillRect(dc, r, brush);
        }
        DeleteObject(brush);
        ReleaseDC(h, dc);
    }
}

/// The padding of the client rect above and below the text rect.
fn padding_bands(client: RECT, text: RECT) -> Vec<RECT> {
    let mut v = Vec::new();
    let top = text.top.clamp(client.top, client.bottom);
    if top > client.top {
        v.push(RECT { left: client.left, top: client.top, right: client.right, bottom: top });
    }
    let bottom = text.bottom.clamp(client.top, client.bottom);
    if bottom < client.bottom && bottom >= top {
        v.push(RECT { left: client.left, top: bottom, right: client.right, bottom: client.bottom });
    }
    v
}

/// Drop the window property: called on WM_NCDESTROY.
pub fn forget(h: HWND) {
    unsafe {
        let name = wide(BG_PROP);
        RemovePropW(h, name.as_ptr());
    }
}

/// GitHub's Markdown colors (github-markdown-css), for the app's theme:
/// (background, colors). Translucent GitHub colors are blended over the background.
fn colors() -> (u32, Colors) {
    let rgb = theme::rgb;
    if theme::is_dark() {
        let bg = rgb(0x0d, 0x11, 0x17);
        let c = Colors {
            text: rgb(0xf0, 0xf6, 0xfc),
            muted: rgb(0x91, 0x98, 0xa1),
            link: rgb(0x44, 0x93, 0xf8),
            code_bg: theme::mix(bg, rgb(0x65, 0x6c, 0x76), 0.2),
            pre_bg: rgb(0x15, 0x1b, 0x23),
            border: rgb(0x3d, 0x44, 0x4d),
            border_muted: theme::mix(bg, rgb(0x3d, 0x44, 0x4d), 0.7),
            mark: theme::mix(bg, rgb(0xbb, 0x80, 0x09), 0.15),
            alerts: [
                (rgb(0x1f, 0x6f, 0xeb), rgb(0x44, 0x93, 0xf8)),
                (rgb(0x23, 0x86, 0x36), rgb(0x3f, 0xb9, 0x50)),
                (rgb(0x89, 0x57, 0xe5), rgb(0xab, 0x7d, 0xf8)),
                (rgb(0x9e, 0x6a, 0x03), rgb(0xd2, 0x99, 0x22)),
                (rgb(0xda, 0x36, 0x33), rgb(0xf8, 0x51, 0x49)),
            ],
            syntax: [
                rgb(0x91, 0x98, 0xa1),
                rgb(0xff, 0x7b, 0x72),
                rgb(0xa5, 0xd6, 0xff),
                rgb(0x79, 0xc0, 0xff),
                rgb(0xd2, 0xa8, 0xff),
                rgb(0xff, 0xa6, 0x57),
                rgb(0x7e, 0xe7, 0x87),
                rgb(0xaf, 0xf5, 0xb4),
                rgb(0xff, 0xdc, 0xd7),
            ],
        };
        (bg, c)
    } else {
        let bg = rgb(0xff, 0xff, 0xff);
        let c = Colors {
            text: rgb(0x1f, 0x23, 0x28),
            muted: rgb(0x59, 0x63, 0x6e),
            link: rgb(0x09, 0x69, 0xda),
            code_bg: theme::mix(bg, rgb(0x81, 0x8b, 0x98), 0.2),
            pre_bg: rgb(0xf6, 0xf8, 0xfa),
            border: rgb(0xd1, 0xd9, 0xe0),
            border_muted: theme::mix(bg, rgb(0xd1, 0xd9, 0xe0), 0.7),
            mark: rgb(0xff, 0xf8, 0xc5),
            alerts: [
                (rgb(0x09, 0x69, 0xda), rgb(0x09, 0x69, 0xda)),
                (rgb(0x1a, 0x7f, 0x37), rgb(0x1a, 0x7f, 0x37)),
                (rgb(0x82, 0x50, 0xdf), rgb(0x82, 0x50, 0xdf)),
                (rgb(0x9a, 0x67, 0x00), rgb(0x9a, 0x67, 0x00)),
                (rgb(0xd1, 0x24, 0x2f), rgb(0xd1, 0x24, 0x2f)),
            ],
            syntax: [
                rgb(0x59, 0x63, 0x6e),
                rgb(0xcf, 0x22, 0x2e),
                rgb(0x0a, 0x30, 0x69),
                rgb(0x05, 0x50, 0xae),
                rgb(0x66, 0x39, 0xba),
                rgb(0x95, 0x38, 0x00),
                rgb(0x11, 0x63, 0x29),
                rgb(0x11, 0x63, 0x29),
                rgb(0x82, 0x07, 0x1e),
            ],
        };
        (bg, c)
    }
}

/// The width in twips that the text has at the control's size, DPI and zoom.
fn text_width(h: HWND) -> i32 {
    unsafe {
        let mut rc: RECT = std::mem::zeroed();
        SendMessageW(h, EM_GETRECT, 0, &mut rc as *mut RECT as isize);
        let dpi = GetDpiForWindow(h).max(96) as i32;
        let (mut num, mut den) = (0i32, 0i32);
        SendMessageW(h, EM_GETZOOM, &mut num as *mut i32 as usize, &mut den as *mut i32 as isize);
        let (num, den) = if num > 0 && den > 0 { (num, den) } else { (1, 1) };
        // A small margin: a row that reaches the edge exactly can wrap.
        ((rc.right - rc.left) * 1440 / dpi * den / num - 30).max(1500)
    }
}

/// The width in twips of a 10pt Consolas character as the control draws it:
/// GDI rounds glyph widths to whole pixels at the control's DPI and zoom.
fn code_char(h: HWND) -> f32 {
    use windows_sys::Win32::Graphics::Gdi::*;
    unsafe {
        let dpi = GetDpiForWindow(h).max(96) as i32;
        let (mut num, mut den) = (0i32, 0i32);
        SendMessageW(h, EM_GETZOOM, &mut num as *mut i32 as usize, &mut den as *mut i32 as isize);
        let (num, den) = if num > 0 && den > 0 { (num, den) } else { (1, 1) };
        let px = -((10 * dpi * num) as f32 / (72 * den) as f32).round() as i32;
        let face = wide("Consolas");
        let font = CreateFontW(px, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 0, 0, face.as_ptr());
        let dc = GetDC(h);
        let old = SelectObject(dc, font);
        let sample = wide(&"M".repeat(64));
        let mut size = std::mem::zeroed();
        GetTextExtentPoint32W(dc, sample.as_ptr(), 64, &mut size);
        SelectObject(dc, old);
        ReleaseDC(h, dc);
        DeleteObject(font);
        if size.cx <= 0 {
            return 110.0;
        }
        size.cx as f32 * 1440.0 * den as f32 / (64.0 * dpi as f32 * num as f32)
    }
}

/// The preview's width changed since it last rendered: its tables and boxes must fit again.
pub fn width_changed(h: HWND) -> bool {
    unsafe { GetWindowLongPtrW(h, GWLP_USERDATA) as i32 != text_width(h) }
}

/// Show `md` in the theme's colors, keeping the scroll position (theme changes
/// re-render). `dir` is the file's folder, for pictures; `open` are the
/// `<details>` blocks that the user toggled.
pub fn render(h: HWND, md: &str, dir: Option<&Path>, toggled: &[u32]) {
    render_anchored(h, md, dir, toggled, None);
}

/// A preview block on the screen: its first source line and the y of its top
/// in the control's client area (pixels).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Anchor {
    pub line: u32,
    pub y: i32,
}

/// `render`, then put the block of `anchor.line` at `anchor.y` again (None: keep
/// the pixel scroll position). Gives the block map: (source line, character
/// position) of each block, for `top_anchor` and `show_line`.
pub fn render_anchored(h: HWND, md: &str, dir: Option<&Path>, toggled: &[u32], anchor: Option<Anchor>) -> Vec<(u32, i32)> {
    let (bg, c) = colors();
    let width = text_width(h);
    let picture = |url: &str| load_picture(url, dir);
    let opts = markdown::Options { width, toggled_details: toggled, picture: &picture, code_char: code_char(h) };
    let (rtf, blocks) = markdown::to_rtf_blocks(md, &c, &opts);
    unsafe {
        SetWindowLongPtrW(h, GWLP_USERDATA, width as isize);
        // Redraw off before the color, as load_rtf turns it on only after the new text.
        SendMessageW(h, WM_SETREDRAW, 0, 0);
    }
    set_background(h, bg);
    let (mut map, mut end) = (Vec::new(), 0);
    load_rtf_then(h, rtf, &mut |h| {
        let before: Vec<u32> = blocks.iter().map(|b| b.before).collect();
        let text = text_of(h);
        end = text.len().saturating_sub(1) as i32;
        let cps = block_cps(&text, &before);
        map = blocks.iter().zip(cps).map(|(b, cp)| (b.line, cp)).collect();
        let Some((a, i)) = anchor.and_then(|a| Some((a, block_for_line(&map, a.line)?))) else { return false };
        scroll_cp_to(h, map[i].1, a.y);
        true
    });
    // The end of the text, so that a line inside the last block has a place too.
    if let Some(&(last, _)) = map.last() {
        let md: Vec<u16> = md.encode_utf16().collect();
        let lines = line_ends(&md, md.len()) + !matches!(md.last(), Some(10 | 13)) as u32;
        map.push((lines.max(last + 1), end));
    }
    map
}

/// The control's whole text as RichEdit holds it: one character for each
/// character position, with the table marks (U+FFF9 row start, U+FFFB row end,
/// 0x07 cell end) and \r paragraph ends.
fn text_of(h: HWND) -> Vec<u16> {
    const EM_GETTEXTLENGTHEX: u32 = WM_USER + 95;
    const EM_GETTEXTEX: u32 = WM_USER + 94;
    #[repr(C)]
    struct GetTextLengthEx {
        flags: u32,
        codepage: u32,
    }
    #[repr(C)]
    struct GetTextEx {
        cb: u32,
        flags: u32,
        codepage: u32,
        default_char: *const u8,
        used_default: *mut i32,
    }
    unsafe {
        // GTL_PRECISE | GTL_NUMCHARS, in UTF-16.
        let gtl = GetTextLengthEx { flags: 2 | 8, codepage: 1200 };
        let n = SendMessageW(h, EM_GETTEXTLENGTHEX, &gtl as *const GetTextLengthEx as usize, 0).max(0) as usize;
        // Room for the table marks that the length may not count.
        let cap = n * 2 + 64;
        let mut buf = vec![0u16; cap];
        // GT_RAWTEXT: as in memory, with the table marks (EM_GETTEXTRANGE turns
        // them into tabs and line ends, and the positions no longer match).
        let gt = GetTextEx { cb: (cap * 2) as u32, flags: 4, codepage: 1200, default_char: std::ptr::null(), used_default: std::ptr::null_mut() };
        let got = SendMessageW(h, EM_GETTEXTEX, &gt as *const GetTextEx as usize, buf.as_mut_ptr() as isize).max(0) as usize;
        buf.truncate(got.min(cap));
        buf
    }
}

/// The character position of each block from the content characters before it
/// (`markdown::Block::before`, ascending): after that many in `text`, the start
/// of the next paragraph, past row starts and empty paragraphs.
pub(crate) fn block_cps(text: &[u16], before: &[u32]) -> Vec<i32> {
    let mut out = Vec::with_capacity(before.len());
    let (mut n, mut i) = (0u32, 0usize);
    for &want in before {
        while n < want && i < text.len() {
            n += markdown::is_content(text[i]) as u32;
            i += 1;
        }
        let mut at = i;
        if want > 0 {
            at += text[at..].iter().take_while(|&&c| c != 0x0D && c != 0x07).count();
        }
        at += text[at..].iter().take_while(|&&c| matches!(c, 0x0D | 0x07 | 0xFFF9 | 0xFFFB)).count();
        out.push(at.min(text.len().saturating_sub(1)) as i32);
    }
    out
}

/// Where source `line` of `old` is in `new` after an edit. The edit is the
/// part between the common start and the common end of the two texts. A line
/// that starts before the edit keeps its number; a line that starts after it
/// moves by the lines that the edit added or removed; a line inside it keeps
/// its number, but goes no further than the edit's last line.
pub fn remap_line(old: &[u16], new: &[u16], line: u32) -> u32 {
    let (old_lines, new_lines) = (line_ends(old, old.len()), line_ends(new, new.len()));
    // The offset where `line` starts in old.
    let mut start = 0usize;
    if line > 0 {
        let mut n = 0u32;
        match (0..old.len()).position(|i| {
            n += is_line_end(old, i) as u32;
            n == line
        }) {
            Some(p) => start = p + 1,
            None => return line.saturating_add(new_lines).saturating_sub(old_lines),
        }
    }
    // The line and all after it are unchanged: it moved with the end of the text.
    let tail = &old[start..];
    if new.ends_with(tail) {
        return line_ends(new, new.len() - tail.len());
    }
    // An edit in the line or after it, or one (Replace all) that keeps the line count.
    let prefix = common_start(old, new);
    if start <= prefix || old_lines == new_lines {
        return line;
    }
    let room = old.len().min(new.len()) - prefix;
    let suffix = old.iter().rev().zip(new.iter().rev()).take(room).take_while(|(a, b)| a == b).count();
    line.min(line_ends(new, new.len() - suffix))
}

fn is_line_end(t: &[u16], i: usize) -> bool {
    t[i] == 10 || (t[i] == 13 && t.get(i + 1) != Some(&10))
}

/// The line ends (\n, \r\n or a lone \r) in `t` before offset `to`.
fn line_ends(t: &[u16], to: usize) -> u32 {
    (0..to).filter(|&i| is_line_end(t, i)).count() as u32
}

fn common_start(old: &[u16], new: &[u16]) -> usize {
    old.iter().zip(new).take_while(|(a, b)| a == b).count()
}

/// The first line that an edit changed; None when the texts are the same.
pub fn first_changed_line(old: &[u16], new: &[u16]) -> Option<u32> {
    (old != new).then(|| line_ends(old, common_start(old, new)))
}

/// The block that starts on `line`, else the last block that starts before it
/// (the line is inside it), else the first block.
pub(crate) fn block_for_line(map: &[(u32, i32)], line: u32) -> Option<usize> {
    if map.is_empty() {
        return None;
    }
    let n = map.partition_point(|b| b.0 <= line);
    Some(n.saturating_sub(1))
}

/// The y of the top of character `cp` in client pixels.
fn y_of(h: HWND, cp: i32) -> i32 {
    const EM_POSFROMCHAR: u32 = 0x00D6;
    let mut pt = [0i32; 2];
    unsafe { SendMessageW(h, EM_POSFROMCHAR, pt.as_mut_ptr() as usize, cp as isize) };
    pt[1]
}

pub fn scroll_y(h: HWND) -> i32 {
    let mut pos = [0i32; 2];
    unsafe { SendMessageW(h, EM_GETSCROLLPOS, 0, pos.as_mut_ptr() as isize) };
    pos[1]
}

fn set_scroll_y(h: HWND, y: i32) {
    let mut pos = [0i32; 2];
    unsafe { SendMessageW(h, EM_GETSCROLLPOS, 0, pos.as_mut_ptr() as isize) };
    pos[1] = y.max(0);
    unsafe { SendMessageW(h, EM_SETSCROLLPOS, 0, pos.as_ptr() as isize) };
}

/// Scroll so that character `cp` has its top at client y `want`. Zoom can make
/// a scroll unit other than a pixel, so it measures and corrects, at most 3 times.
/// The end of the document can stop it short.
fn scroll_cp_to(h: HWND, cp: i32, want: i32) {
    let mut ratio = 1.0f64;
    for _ in 0..3 {
        let off = y_of(h, cp) - want;
        if off == 0 {
            return;
        }
        let before = scroll_y(h);
        set_scroll_y(h, before + (off as f64 * ratio).round() as i32);
        let moved = y_of(h, cp) - want - off; // pixels the block moved (negative: up)
        if moved == 0 {
            return; // at an end
        }
        let units = (scroll_y(h) - before) as f64;
        ratio = (units / -(moved as f64)).abs().clamp(0.1, 10.0);
    }
}

/// The text rect in client pixels.
fn text_rect(h: HWND) -> RECT {
    let mut rc: RECT = unsafe { std::mem::zeroed() };
    unsafe { SendMessageW(h, EM_GETRECT, 0, &mut rc as *mut RECT as isize) };
    rc
}

/// The block at the top of the view: the last block that starts at or above the
/// text rect's top, and where it is now. The first block when none is above.
pub fn top_anchor(h: HWND, map: &[(u32, i32)]) -> Option<Anchor> {
    if map.is_empty() {
        return None;
    }
    let top = text_rect(h).top;
    // Block tops go down with their character positions: a binary search.
    let n = map.partition_point(|b| y_of(h, b.1) <= top + 1);
    let i = n.saturating_sub(1);
    Some(Anchor { line: map[i].0, y: y_of(h, map[i].1) })
}

/// How far source `line` is into the block from `from` to `to` (its first line
/// and the next block's), as pixels of the block's height.
fn offset_in_block(from: u32, to: u32, line: u32, height: i32) -> i32 {
    if to <= from {
        return 0;
    }
    let part = f64::from(line.clamp(from, to) - from) / f64::from(to - from);
    (f64::from(height.max(0)) * part).round() as i32
}

/// The block that source `line` is in, and the line's y in the client area and
/// from the block's top. In a long block (code, a table) the y is in proportion.
fn place_of_line(h: HWND, map: &[(u32, i32)], line: u32) -> Option<(usize, i32, i32)> {
    let i = block_for_line(map, line)?;
    let y = y_of(h, map[i].1);
    let into = map.get(i + 1).map_or(0, |n| offset_in_block(map[i].0, n.0, line, y_of(h, n.1) - y));
    Some((i, y + into, into))
}

/// Whether source `line` is in the view: not in the last line's height of it.
pub fn line_shown(h: HWND, map: &[(u32, i32)], line: u32) -> bool {
    let rc = text_rect(h);
    let line_h = ((rc.bottom - rc.top) / 12).clamp(8, 64);
    place_of_line(h, map, line).is_some_and(|(_, y, _)| y >= rc.top && y < rc.bottom - line_h)
}

/// Follow the editor: when source `line` is outside the view, scroll it to
/// `at` (0 top, 1 bottom) of the view's height. Returns true when it scrolled.
pub fn show_line(h: HWND, map: &[(u32, i32)], line: u32, at: f64) -> bool {
    if line_shown(h, map, line) {
        return false;
    }
    let Some((i, _, into)) = place_of_line(h, map, line) else { return false };
    let rc = text_rect(h);
    let before = scroll_y(h);
    scroll_cp_to(h, map[i].1, rc.top + (f64::from(rc.bottom - rc.top) * at) as i32 - into);
    scroll_y(h) != before
}

pub fn is_rtf(path: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("rtf"))
}

/// The bytes of an RTF text, as Save writes them: RichEdit reads the 8-bit
/// ones in the code page that the file names (`\ansicpg`), so UTF-8 in place of
/// them shows as two or more wrong characters.
pub fn rtf_bytes(text: &[u16], enc: Encoding) -> Vec<u8> {
    let enc = if enc == Encoding::Ansi { enc } else { Encoding::Utf8 }; // no BOM, no UTF-16
    encoding::encode(text, enc, true).unwrap_or_default()
}

/// Streams raw RTF bytes directly into RichEdit via EM_STREAMIN (SF_RTF).
pub fn render_rtf_stream(h: HWND, rtf_bytes: &[u8]) {
    let (bg, c) = colors();
    let raw_str = String::from_utf8_lossy(rtf_bytes);
    let has_explicit_colortbl = raw_str.contains(r"\colortbl");
    let effective_bg = if theme::is_dark() && has_explicit_colortbl {
        theme::rgb(0xf6, 0xf8, 0xfa)
    } else {
        bg
    };

    struct Cursor<'a> {
        data: &'a [u8],
        pos: usize,
    }
    unsafe extern "system" fn stream_cb(cookie: usize, buf: *mut u8, cb: i32, pcb: *mut i32) -> u32 {
        let cur = &mut *(cookie as *mut Cursor<'_>);
        let avail = cur.data.len().saturating_sub(cur.pos);
        let n = (cb.max(0) as usize).min(avail);
        if n > 0 {
            std::ptr::copy_nonoverlapping(cur.data.as_ptr().add(cur.pos), buf, n);
            cur.pos += n;
        }
        *pcb = n as i32;
        0
    }

    let mut cursor = Cursor { data: rtf_bytes, pos: 0 };
    let mut es = EditStream {
        cookie: &mut cursor as *mut Cursor<'_> as usize,
        error: 0,
        callback: Some(stream_cb),
    };
    unsafe {
        SendMessageW(h, WM_SETREDRAW, 0, 0);
        set_background(h, effective_bg);
        SendMessageW(h, EM_SETREADONLY, 0, 0);
        SendMessageW(h, EM_STREAMIN, SF_RTF, &mut es as *mut EditStream as isize);
        if theme::is_dark() && !has_explicit_colortbl {
            #[repr(C, packed(4))]
            struct CharFormat2W {
                cb_size: u32,
                dw_mask: u32,
                dw_effects: u32,
                y_height: i32,
                y_offset: i32,
                cr_text_color: u32,
                b_char_set: u8,
                b_pitch_and_family: u8,
                sz_face_name: [u16; 32],
                w_weight: u16,
                s_spacing: i16,
                cr_back_color: u32,
                lcid: u32,
                dw_cookie: u32,
                s_style: i16,
                w_kerning: u16,
                b_underline_type: u8,
                b_animation: u8,
                b_rev_author: u8,
                b_underline_color: u8,
            }
            const EM_SETCHARFORMAT: u32 = WM_USER + 68;
            const SCF_ALL: usize = 0x0004;
            const CFM_COLOR: u32 = 0x4000_0000;
            let mut cf: CharFormat2W = std::mem::zeroed();
            cf.cb_size = std::mem::size_of::<CharFormat2W>() as u32;
            cf.dw_mask = CFM_COLOR;
            cf.cr_text_color = c.text;
            SendMessageW(h, EM_SETCHARFORMAT, SCF_ALL, &cf as *const CharFormat2W as isize);
        }
        SendMessageW(h, EM_SETREADONLY, 1, 0);
        SendMessageW(h, WM_SETREDRAW, 1, 0);
        windows_sys::Win32::Graphics::Gdi::InvalidateRect(h, std::ptr::null(), 1);
    }
}

/// Renders a parsed DOCX document into the existing RichEdit preview control.
pub fn render_docx(h: HWND, doc: &crate::docx_view::Document) {
    let (bg, c) = colors();
    let width = text_width(h);
    let rtf = crate::docx_view::to_rtf(doc, &c, width);
    unsafe {
        SetWindowLongPtrW(h, GWLP_USERDATA, width as isize);
        SendMessageW(h, WM_SETREDRAW, 0, 0);
    }
    set_background(h, bg);
    load_rtf(h, rtf);
}

/// Replace the control's content with `rtf`, at the same scroll position.
pub(crate) fn load_rtf(h: HWND, rtf: String) {
    load_rtf_then(h, rtf, &mut |_| false);
}

/// `load_rtf`; `place` runs with the new text before the redraw and returns
/// true when it set the scroll position itself.
fn load_rtf_then(h: HWND, rtf: String, place: &mut dyn FnMut(HWND) -> bool) {
    let mut rtf = rtf.into_bytes();
    rtf.push(0);
    unsafe {
        let mut pos = [0i32; 2];
        SendMessageW(h, EM_GETSCROLLPOS, 0, pos.as_mut_ptr() as isize);
        SendMessageW(h, WM_SETREDRAW, 0, 0);
        // The RTF is pure ASCII, so the code page does not matter.
        let st = SetTextEx { flags: 0, codepage: 0 };
        // A read-only RichEdit drops the pictures of RTF that it is given.
        SendMessageW(h, EM_SETREADONLY, 0, 0);
        SendMessageW(h, EM_SETTEXTEX, &st as *const SetTextEx as usize, rtf.as_ptr() as isize);
        SendMessageW(h, EM_SETREADONLY, 1, 0);
        if !place(h) {
            SendMessageW(h, EM_SETSCROLLPOS, 0, pos.as_ptr() as isize);
        }
        SendMessageW(h, WM_SETREDRAW, 1, 0);
        windows_sys::Win32::Graphics::Gdi::InvalidateRect(h, std::ptr::null(), 1);
    }
}

/// Larger picture files show as their alt text.
const MAX_PICTURE: u64 = 8 << 20;

type Loaded = Option<(bool, u32, u32, std::rc::Rc<str>)>;
/// A picture file's size and change time, and what loading it gave.
type CacheEntry = ((u64, Option<std::time::SystemTime>), Loaded);

/// A local PNG or JPEG for an image URL: a path relative to the file's folder,
/// or an absolute one. A URL with a scheme (http:, data:) or a network path
/// loads nothing: the preview makes no connection.
fn load_picture(url: &str, dir: Option<&Path>) -> Option<markdown::Picture> {
    if let Some(colon) = url.find(':') {
        if colon > 1 && url[..colon].chars().all(|c| c.is_ascii_alphabetic()) {
            return None;
        }
    }
    let path = markdown::percent_decode(url.split(['#', '?']).next().unwrap_or(""));
    if path.is_empty() || markdown::is_unc(&path) {
        return None;
    }
    let p = Path::new(&path);
    let full = if p.is_absolute() { p.to_path_buf() } else { dir?.join(p) };
    let meta = std::fs::metadata(&full).ok()?;
    if !meta.is_file() || meta.len() > MAX_PICTURE {
        return None;
    }
    let stamp = (meta.len(), meta.modified().ok());
    // Ceiling: the cache keeps every picture shown in this run.
    thread_local! {
        static CACHE: std::cell::RefCell<std::collections::HashMap<PathBuf, CacheEntry>> = Default::default();
    }
    let hit = CACHE.with(|c| c.borrow().get(&full).filter(|(s, _)| *s == stamp).map(|(_, v)| v.clone()));
    let v = match hit {
        Some(v) => v,
        None => {
            let v = std::fs::read(&full).ok().and_then(|b| {
                let (png, w, h) = markdown::picture_info(&b)?;
                Some((png, w, h, std::rc::Rc::from(to_hex(&b))))
            });
            CACHE.with(|c| c.borrow_mut().insert(full, (stamp, v.clone())));
            v
        }
    };
    v.map(|(png, width, height, hex)| markdown::Picture { png, width, height, hex })
}

/// The URL of a link the user just clicked, from a WM_NOTIFY.
///
/// # Safety
/// `lparam` must be the LPARAM of a WM_NOTIFY.
pub unsafe fn clicked_link(lparam: LPARAM) -> Option<String> {
    let hdr = &*(lparam as *const NMHDR);
    if hdr.code != EN_LINK {
        return None;
    }
    let link = std::ptr::read_unaligned(lparam as *const EnLink);
    if link.msg != WM_LBUTTONUP {
        return None;
    }
    let chrg = link.chrg;
    let len = (chrg.max - chrg.min).clamp(0, 1 << 16) as usize;
    let mut buf = vec![0u16; len + 1];
    let mut tr = TextRange { chrg, text: buf.as_mut_ptr() };
    let n = SendMessageW(hdr.hwndFrom, EM_GETTEXTRANGE, 0, &mut tr as *mut TextRange as isize).max(0) as usize;
    let range = String::from_utf16_lossy(&buf[..n.min(len)]);
    markdown::link_target(&range).map(str::to_string)
}

/// The bytes as lowercase hex digits, as an RTF picture wants them.
pub(crate) fn to_hex(b: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut hex = String::with_capacity(b.len() * 2);
    for &x in b {
        hex.push(DIGITS[(x >> 4) as usize] as char);
        hex.push(DIGITS[(x & 15) as usize] as char);
    }
    hex
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use windows_sys::Win32::Foundation::LRESULT;

    /// RichEdit controls made on 2 test threads at once lose link clicks and
    /// sometimes crash. The app makes them on its UI thread only. Each test
    /// that makes one holds this lock.
    pub(super) static RICHEDIT: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn render_md(h: HWND, md: &str) {
        render(h, md, None, &[]);
    }

    fn plain_text(h: HWND) -> String {
        let n = unsafe { GetWindowTextLengthW(h) };
        let mut buf = vec![0u16; n as usize + 1];
        let got = unsafe { GetWindowTextW(h, buf.as_mut_ptr(), n + 1) };
        String::from_utf16_lossy(&buf[..got.max(0) as usize])
    }

    /// An RTF file with raw 8-bit characters shows them in the code page that
    /// it names, also when that is not the code page of this PC.
    #[test]
    fn raw_8_bit_rtf_shows_its_characters() {
        let _one = RICHEDIT.lock().unwrap_or_else(|e| e.into_inner());
        let class = wide("STATIC");
        let null = std::ptr::null_mut();
        let parent = unsafe { CreateWindowExW(0, class.as_ptr(), std::ptr::null(), WS_POPUP, 0, 0, 600, 400, null, null, null, std::ptr::null()) };
        let h = create(parent, 1);
        let mut shown = Vec::new();
        for file in [&b"{\\rtf1\\ansi\\ansicpg1252 caf\xe9 na\xefve}"[..], &b"{\\rtf1\\ansi\\ansicpg1251 \xcf\xf0\xe8\xe2\xe5\xf2}"[..]] {
            let enc = encoding::detect(file);
            render_rtf_stream(h, &rtf_bytes(&encoding::decode(file, enc), enc));
            shown.push(plain_text(h).trim().to_string());
        }
        unsafe { DestroyWindow(parent) };
        assert_eq!(shown, ["caf\u{e9} na\u{ef}ve", "\u{41f}\u{440}\u{438}\u{432}\u{435}\u{442}"]);
    }

    /// The RTF from to_rtf loads in the real RichEdit: text, symbols and the
    /// link's hidden URL all come through.
    #[test]
    fn rendered_markdown_loads_in_richedit() {
        let _one = RICHEDIT.lock().unwrap_or_else(|e| e.into_inner());
        let class = wide("STATIC");
        let null = std::ptr::null_mut();
        let parent = unsafe { CreateWindowExW(0, class.as_ptr(), std::ptr::null(), WS_POPUP, 0, 0, 600, 400, null, null, null, std::ptr::null()) };
        let h = create(parent, 1);
        assert!(!h.is_null());
        render_md(h, "# Title\n\n- [x] done\n- item with [a link](docs/a.md)\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n`code` and é");
        let t = plain_text(h);
        assert!(t.contains("Title"), "{t:?}");
        assert!(t.contains("\u{2611}\tdone"), "{t:?}");
        assert!(t.contains("\u{2022}\titem with "), "{t:?}");
        assert!(t.contains("HYPERLINK \"docs/a.md\"a link"), "{t:?}");
        assert!(t.contains("code and \u{e9}"), "{t:?}");
        unsafe { DestroyWindow(parent) };
    }

    thread_local! {
        static CLICKED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    unsafe extern "system" fn record_links(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if msg == WM_NOTIFY {
            if let Some(url) = clicked_link(l) {
                CLICKED.with(|c| c.borrow_mut().push(url));
            }
        }
        DefWindowProcW(h, msg, w, l)
    }

    /// A local picture loads into the read-only control as one character, not as its alt text.
    #[test]
    fn a_local_picture_loads_into_the_control() {
        let _one = RICHEDIT.lock().unwrap_or_else(|e| e.into_inner());
        let class = wide("STATIC");
        let null = std::ptr::null_mut();
        let parent = unsafe { CreateWindowExW(0, class.as_ptr(), std::ptr::null(), WS_POPUP, 0, 0, 600, 400, null, null, null, std::ptr::null()) };
        let h = create(parent, 1);
        // Written at run time, so the test exe also runs on a PC without the source tree.
        let docs = std::env::temp_dir().join("renotepad-preview-test");
        std::fs::create_dir_all(&docs).unwrap();
        std::fs::write(docs.join("icon.png"), include_bytes!("../docs/icon.png")).unwrap();
        render(h, "a ![Logo](icon.png) b", Some(&docs), &[]);
        let t = plain_text(h);
        unsafe { DestroyWindow(parent) };
        assert_eq!(t.chars().count(), 5, "a, space, the picture, space, b: {t:?}");
        assert!(!t.contains("Logo"), "{t:?}");
    }

    /// A mouse click on a link's text reaches the parent as that link's URL.
    #[test]
    fn clicking_a_link_reports_its_url() {
        let _one = RICHEDIT.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            let class = wide("RENotepadPreviewTest");
            let wc = WNDCLASSW { lpfnWndProc: Some(record_links), lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
            RegisterClassW(&wc);
            let null = std::ptr::null_mut();
            let parent = CreateWindowExW(0, class.as_ptr(), std::ptr::null(), WS_POPUP, 0, 0, 600, 400, null, null, null, std::ptr::null());
            let h = create(parent, 1);
            SetWindowPos(h, null, 0, 0, 600, 400, SWP_NOZORDER);
            render_md(h, "[other file](docs/other.md)\n\nmore");
            let at = (12 << 16) | 20; // x 20, y 12: inside the first line's link text
            SendMessageW(h, WM_LBUTTONDOWN, 1, at);
            SendMessageW(h, WM_LBUTTONUP, 0, at);
            let got = CLICKED.with(|c| c.borrow().clone());
            DestroyWindow(parent);
            assert_eq!(got, vec!["docs/other.md".to_string()]);
        }
    }

    /// Issue #126: the padding above and under the text rect is filled again after
    /// each paint. The left and right padding is not RichEdit's to draw in.
    #[test]
    fn padding_bands_are_the_rows_above_and_under_the_text() {
        let r = |l, t, rt, b| RECT { left: l, top: t, right: rt, bottom: b };
        let key = |v: Vec<RECT>| v.iter().map(|b| (b.left, b.top, b.right, b.bottom)).collect::<Vec<_>>();
        assert_eq!(key(padding_bands(r(0, 0, 674, 492), r(32, 32, 642, 460))), vec![(0, 0, 674, 32), (0, 460, 674, 492)]);
        assert_eq!(key(padding_bands(r(0, 0, 674, 492), r(32, 0, 642, 492))), vec![]);
        // A text rect taller than the client (a tiny window) gives no inverted band.
        assert_eq!(key(padding_bands(r(0, 0, 100, 20), r(32, 32, 60, 33))), vec![(0, 0, 100, 20)]);
    }

    /// Each render keeps the background for paint_padding, and WM_NCDESTROY's forget drops it.
    #[test]
    fn render_keeps_the_background_for_the_padding() {
        let _one = RICHEDIT.lock().unwrap_or_else(|e| e.into_inner());
        let class = wide("STATIC");
        let null = std::ptr::null_mut();
        let parent = unsafe { CreateWindowExW(0, class.as_ptr(), std::ptr::null(), WS_POPUP, 0, 0, 600, 400, null, null, null, std::ptr::null()) };
        let h = create(parent, 1);
        let name = wide(BG_PROP);
        assert_eq!(unsafe { GetPropW(h, name.as_ptr()) } as usize, 0);
        render_md(h, "# Title");
        let (bg, _) = colors();
        assert_eq!(unsafe { GetPropW(h, name.as_ptr()) } as usize, bg as usize + 1);
        paint_padding(h); // a hidden control: must not fail
        forget(h);
        assert_eq!(unsafe { GetPropW(h, name.as_ptr()) } as usize, 0);
        unsafe { DestroyWindow(parent) };
    }

    /// The first word (letters and digits) at or after character `cp`.
    fn word_at(text: &[u16], cp: i32) -> String {
        let s = String::from_utf16_lossy(&text[cp.max(0) as usize..]);
        s.chars().skip_while(|c| !c.is_alphanumeric()).take_while(|c| c.is_alphanumeric()).collect()
    }

    /// The block map from to_rtf_blocks lands each source line on its own
    /// block's text in the real RichEdit: boxes, lists, quotes in quotes, code,
    /// tables, rules, links and escapes (RichEdit keeps the content characters).
    #[test]
    fn each_block_maps_to_its_own_text_in_richedit() {
        // RichEdit draws the emoji with COM: without it, the test crashes when it runs alone.
        let _com = crate::TestCom::start();
        let _one = RICHEDIT.lock().unwrap_or_else(|e| e.into_inner());
        let class = wide("STATIC");
        let null = std::ptr::null_mut();
        let parent = unsafe { CreateWindowExW(0, class.as_ptr(), std::ptr::null(), WS_POPUP, 0, 0, 600, 400, null, null, null, std::ptr::null()) };
        let h = create(parent, 1);
        unsafe { SetWindowPos(h, null, 0, 0, 600, 400, SWP_NOZORDER) };
        let md = "# Title\n\nFirst para\n\n- item one\n- item two\n\n> quoted\n>\n> > nested deep\n\n```rust\nfn main() {}\n```\n\n| Ahead | Bhead |\n|---|---|\n| c1 | c2 |\n\nAfter table\n\n---\n\nLast para\n\n> [!NOTE]\n> Alert body\n\nEnd\n\n- tight\n  ```\n  code\n  ```\n\ntail\n\n[link](https://example.com/a?b=c)\n\nEmoji 🎉 {x} \\\\ é中\n\nLast2\n";
        let map = render_anchored(h, md, None, &[], None);
        let text = text_of(h);
        let shown: String = String::from_utf16_lossy(&text).escape_debug().to_string();
        let want = [(0, "Title"), (2, "First"), (4, "item"), (5, "item"), (7, "quoted"), (9, "nested"), (11, "fn"), (15, "Ahead"), (19, "After"), (23, "Last"), (25, "ℹ"), (28, "End"), (30, "tight"), (31, "code"), (35, "tail"), (37, "HYPERLINK"), (39, "Emoji"), (41, "Last2")];
        // Each of them maps past the space above it: y is its text's top.
        for (line, word) in want {
            let i = map.iter().position(|b| b.0 == line).unwrap_or_else(|| panic!("no block for line {line}: {map:?}"));
            assert_eq!(word_at(&text, map[i].1), word, "line {line}, map {map:?}, text {shown}");
        }
        // Block tops go down the page.
        let ys: Vec<i32> = map.iter().map(|b| y_of(h, b.1)).collect();
        assert!(ys.windows(2).all(|w| w[0] <= w[1]), "{ys:?} {map:?}");
        unsafe { DestroyWindow(parent) };
    }

    /// A re-render with an anchor puts the anchor's block back at the same y,
    /// also when lines were added above it; without one the pixel position stays.
    #[test]
    fn an_anchored_render_keeps_the_top_block_in_place() {
        let _one = RICHEDIT.lock().unwrap_or_else(|e| e.into_inner());
        let class = wide("STATIC");
        let null = std::ptr::null_mut();
        let parent = unsafe { CreateWindowExW(0, class.as_ptr(), std::ptr::null(), WS_POPUP, 0, 0, 600, 400, null, null, null, std::ptr::null()) };
        let h = create(parent, 1);
        unsafe { SetWindowPos(h, null, 0, 0, 600, 400, SWP_NOZORDER) };
        let md: String = (0..120).map(|i| format!("Block {i}\n\n")).collect();
        let map = render_anchored(h, &md, None, &[], None);
        set_scroll_y(h, 1500);
        let a = top_anchor(h, &map).unwrap();
        assert!(a.line > 0, "{a:?}");
        // Three new paragraphs above: the anchor's block is 6 lines further down.
        let more = format!("New a\n\nNew b\n\nNew c\n\n{md}");
        let map2 = render_anchored(h, &more, None, &[], Some(Anchor { line: a.line + 6, y: a.y }));
        let b = top_anchor(h, &map2).unwrap();
        assert_eq!((b.line, b.y), (a.line + 6, a.y));
        let text = text_of(h);
        let i = block_for_line(&map2, b.line).unwrap();
        assert_eq!(word_at(&text, map2[i].1), "Block");
        // show_line scrolls an off-screen block into view and leaves a shown one.
        assert!(show_line(h, &map2, 200, 0.25));
        let i = block_for_line(&map2, 200).unwrap();
        let y = y_of(h, map2[i].1);
        assert!((0..400).contains(&y), "{y}");
        assert!(!show_line(h, &map2, 200, 0.25));
        // The last line of the text: the end.
        assert!(!line_shown(h, &map2, 245));
        assert!(show_line(h, &map2, 245, 0.25));
        assert!(line_shown(h, &map2, 245));
        // A line deep in a long code block: that part of the block, not its start.
        let code: String = (0..200).map(|i| format!("code {i}\n")).collect();
        let map3 = render_anchored(h, &format!("Top\n\n```\n{code}```\n\nEnd\n"), None, &[], Some(Anchor { line: 0, y: 32 }));
        assert!(show_line(h, &map3, 150, 0.25));
        assert!(y_of(h, map3[1].1) < -500, "{}", y_of(h, map3[1].1));
        assert!(line_shown(h, &map3, 150) && !line_shown(h, &map3, 3));
        unsafe { DestroyWindow(parent) };
    }

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    /// The anchor's source line after an edit: same above the edit, moved by
    /// the added or removed lines below it, the edit's line inside it.
    #[test]
    fn remap_line_follows_lines_added_and_removed_above() {
        let old = w("a\r\nb\r\nc\r\nd\r\n");
        // Two lines typed above line 2 (c).
        let new = w("a\r\nx\r\ny\r\nb\r\nc\r\nd\r\n");
        assert_eq!(remap_line(&old, &new, 0), 0);
        assert_eq!(remap_line(&old, &new, 2), 4);
        assert_eq!(remap_line(&old, &new, 3), 5);
        // A line removed above.
        let new = w("a\r\nc\r\nd\r\n");
        assert_eq!(remap_line(&old, &new, 2), 1);
        assert_eq!(remap_line(&old, &new, 3), 2);
        // Typing in the anchor line itself, or under it: it stays.
        let new = w("a\r\nb\r\ncc\r\nd\r\n");
        assert_eq!(remap_line(&old, &new, 2), 2);
        assert_eq!(remap_line(&old, &new, 1), 1);
        // A character typed at the start of the anchor line: the line starts in
        // the common start, so it keeps its number.
        let new = w("a\r\nb\r\nXc\r\nd\r\n");
        assert_eq!(remap_line(&old, &new, 2), 2);
        // The anchor line deleted: the edit's line.
        let new = w("a\r\nd\r\n");
        assert_eq!(remap_line(&old, &new, 2), 1);
        // Enter at the start of the anchor line, and a paragraph above it that
        // starts with the same letters: the line's own text moves down.
        assert_eq!(remap_line(&old, &w("a\r\nb\r\n\r\nc\r\nd\r\n"), 2), 3);
        assert_eq!(remap_line(&w("a\nThe bar\nz\n"), &w("a\nThe foo\n\nThe bar\nz\n"), 1), 3);
        // Replace all above and below: the line count is the same, so is the line.
        assert_eq!(remap_line(&w("x\nx\nx\nx\n"), &w("yy\nyy\nyy\nyy\n"), 2), 2);
        // Lone \r line ends.
        assert_eq!(remap_line(&w("a\rb\rc\r"), &w("a\rx\rb\rc\r"), 2), 3);
        assert_eq!(first_changed_line(&old, &w("a\r\nb\r\ncc\r\nd\r\n")), Some(2));
        assert_eq!(first_changed_line(&old, &old), None);
        // Same text, empty texts, a line past the end.
        assert_eq!(remap_line(&old, &old, 3), 3);
        assert_eq!(remap_line(&[], &[], 0), 0);
        assert_eq!(remap_line(&old, &w("q\n"), 9), 6);
    }

    #[test]
    fn a_line_in_a_block_is_in_proportion() {
        assert_eq!(offset_in_block(10, 20, 10, 400), 0);
        assert_eq!(offset_in_block(10, 20, 15, 400), 200);
        assert_eq!(offset_in_block(10, 20, 99, 400), 400);
        assert_eq!(offset_in_block(10, 10, 12, 400), 0);
        assert_eq!(offset_in_block(10, 12, 11, -5), 0);
    }

    #[test]
    fn block_cps_count_content_and_skip_table_marks() {
        // "ab", an empty paragraph, a row (cells "c", "d"), a bullet and "e", "f".
        let t: Vec<u16> = "ab\r\r\u{FFF9}\r\rc\u{7}d\u{7}\u{FFFB}\r\t•\te\u{a0}\rf".encode_utf16().collect();
        // Before: nothing, ab, abcd, abcd•e.
        assert_eq!(block_cps(&t, &[0, 2, 4, 6]), vec![0, 7, 13, 19]);
        assert_eq!(block_cps(&t, &[2, 2, 99]), vec![7, 7, 19]);
        assert_eq!(block_cps(&[], &[0, 3]), vec![0, 0]);
        assert_eq!(block_for_line(&[(0, 0), (4, 10), (9, 20)], 5), Some(1));
        assert_eq!(block_for_line(&[(3, 0)], 1), Some(0));
        assert_eq!(block_for_line(&[], 1), None);
    }

    #[test]
    fn picture_bytes_become_lowercase_hex_pairs() {
        assert_eq!(to_hex(&[0x00, 0x0f, 0xab, 0xff]), "000fabff");
    }
}
