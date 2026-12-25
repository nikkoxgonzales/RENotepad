//! Copy from the preview. A code block in the control is not its source: a box
//! drawn with text (markdown::code_block) has an empty line above and below, two
//! spaces before each line and a tab and a no-break space after it, a long line
//! is cut, and a tab is four columns. Copied as it is, the last line of a command
//! ends with a line break, and a command window runs it (issue #147). This puts
//! the code itself on the clipboard. A selection without code is left to RichEdit.

use super::{text_of, CharRange};
use windows::core::Interface;
use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::ReleaseStgMedium;
use windows::Win32::UI::Controls::RichEdit::{IRichEditOle, CHARRANGE, EM_GETOLEINTERFACE};
use windows_sys::Win32::Foundation::{GlobalFree, HWND};
use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData};
use windows_sys::Win32::System::Memory::{GlobalAlloc, GMEM_MOVEABLE};
use windows_sys::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_USER};

const CF_UNICODETEXT: u16 = 13;
const RECO_COPY: u32 = 2;
/// A line end inside a paragraph (RTF `\line`).
const VT: u16 = 0x0B;
const TAB: u16 = 0x09;
const NBSP: u16 = 0xA0;
const SP: u16 = 0x20;

/// Copy the selection of the preview `h` if it has code in it. False: it has none,
/// and RichEdit's own copy is right.
pub fn copy_code(h: HWND) -> bool {
    let mut sel = CharRange { min: 0, max: 0 };
    unsafe { SendMessageW(h, WM_USER + 52 /* EM_EXGETSEL */, 0, &mut sel as *mut CharRange as isize) };
    let text = text_of(h);
    let end = if sel.max < 0 { text.len() } else { (sel.max as usize).min(text.len()) };
    let Some((copy, only_code)) = clean(&text, sel.min.max(0) as usize, end, &|s, e| data_of(h, s, e, CF_UNICODETEXT).map(|b| utf16(&b))) else {
        return false;
    };
    if copy.is_empty() {
        return true; // only the padding of a box
    }
    let mut bytes: Vec<u8> = copy.iter().chain(&[0]).flat_map(|c| c.to_le_bytes()).collect();
    let mut formats = vec![(CF_UNICODETEXT as u32, std::mem::take(&mut bytes))];
    // Text around the code keeps its look in a word processor, as before.
    if !only_code {
        let rtf = unsafe { RegisterClipboardFormatW(crate::wide("Rich Text Format").as_ptr()) };
        formats.extend(data_of(h, sel.min.max(0) as usize, end, rtf as u16).map(|b| (rtf, b)));
    }
    put(h, &formats)
}

/// What RichEdit itself would copy from `start` to `end` in a clipboard format.
fn data_of(h: HWND, start: usize, end: usize, format: u16) -> Option<Vec<u8>> {
    unsafe {
        let mut raw = std::ptr::null_mut::<core::ffi::c_void>();
        SendMessageW(h, EM_GETOLEINTERFACE, 0, &mut raw as *mut _ as isize);
        if raw.is_null() {
            return None;
        }
        let ole = IRichEditOle::from_raw(raw);
        let mut range = CHARRANGE { cpMin: start as i32, cpMax: end as i32 };
        let mut data: Option<IDataObject> = None;
        ole.GetClipboardData(&mut range, RECO_COPY, &mut data).ok()?;
        let want = FORMATETC { cfFormat: format, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
        let mut m = data?.GetData(&want).ok()?;
        let p = GlobalLock(m.u.hGlobal) as *const u8;
        let out = (!p.is_null()).then(|| std::slice::from_raw_parts(p, GlobalSize(m.u.hGlobal)).to_vec());
        let _ = GlobalUnlock(m.u.hGlobal);
        ReleaseStgMedium(&mut m);
        out
    }
}

/// The text of CF_UNICODETEXT bytes, up to its NUL.
fn utf16(b: &[u8]) -> Vec<u16> {
    b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|&c| c != 0).collect()
}

fn put(h: HWND, formats: &[(u32, Vec<u8>)]) -> bool {
    unsafe {
        if OpenClipboard(h) == 0 {
            return false;
        }
        EmptyClipboard();
        for (format, b) in formats {
            let mem = GlobalAlloc(GMEM_MOVEABLE, b.len());
            if mem.is_null() {
                continue;
            }
            let hg = windows::Win32::Foundation::HGLOBAL(mem);
            let p = GlobalLock(hg) as *mut u8;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(b.as_ptr(), p, b.len());
                let _ = GlobalUnlock(hg);
            }
            if p.is_null() || SetClipboardData(*format, mem).is_null() {
                GlobalFree(mem);
            }
        }
        CloseClipboard();
        true
    }
}

/// The code boxes in the control's text: from the empty line above the code to
/// the end of the one below it. The paragraph end is outside.
fn boxes(text: &[u16]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut at = 0;
    for para in text.split(|&c| c == 0x0D || c == 0x07) {
        // A list marker can stand before the box.
        if let Some(i) = para.windows(3).position(|w| w == [TAB, NBSP, VT]) {
            if para.len() >= i + 6 && para.ends_with(&[VT, TAB, NBSP]) {
                out.push((at + i, at + para.len()));
            }
        }
        at += para.len() + 1;
    }
    out
}

/// What each character of a box copies as: None for one that is not in the code.
fn decode(shown: &[u16]) -> Vec<Option<u16>> {
    let mut out = vec![None; shown.len()];
    let last = shown.len().saturating_sub(3); // the empty line below
    let mut i = 2;
    while i < last && shown[i] == VT {
        if i > 2 && shown.get(i + 1) == Some(&SP) {
            out[i] = Some(b'\n' as u16); // not where the box wrapped a line
        }
        i += 3;
        while i < last && shown[i] != TAB {
            out[i] = Some(shown[i]);
            i += 1;
        }
        i += 2;
    }
    // Tabs, also those that a wrap cut.
    let kept: Vec<usize> = (0..out.len()).filter(|&i| out[i].is_some()).collect();
    let mut k = 0;
    while k + 4 <= kept.len() {
        if [0, 1, 2, 3].map(|d| shown[kept[k + d]]) == [NBSP, SP, SP, NBSP] {
            out[kept[k]] = Some(TAB);
            (1..4).for_each(|d| out[kept[k + d]] = None);
            k += 4;
        } else {
            k += 1;
        }
    }
    out
}

fn is_break(c: &u16) -> bool {
    matches!(*c, 0x0A | 0x0D)
}

/// The text to copy for `start..end` of the control's text, and whether it is only
/// code. `rich` gives RichEdit's own copy of a range. None: no code in the range.
fn clean(text: &[u16], start: usize, end: usize, rich: &dyn Fn(usize, usize) -> Option<Vec<u16>>) -> Option<(Vec<u16>, bool)> {
    let hit: Vec<(usize, usize)> = boxes(text).into_iter().filter(|b| b.0 < end && b.1 > start).collect();
    if hit.is_empty() {
        return None;
    }
    let whole = rich(start, end)?;
    let (mut out, mut at, mut only_code) = (Vec::new(), 0, true);
    let mut add_text = |out: &mut Vec<u16>, t: &[u16]| {
        only_code &= t.iter().all(is_break);
        // No line break before the first text.
        let skip = if out.is_empty() { t.iter().take_while(|c| is_break(c)).count() } else { 0 };
        out.extend(&t[skip..]);
    };
    for &(b, e) in &hit {
        let (s, t) = (b.max(start), e.min(end));
        // The box as RichEdit copies it, to find it in RichEdit's copy of all.
        let part = rich(s, t)?;
        let rest = &whole[at..];
        let i = if b <= start && rest.starts_with(&part) {
            0
        } else if e >= end && rest.ends_with(&part) {
            rest.len() - part.len()
        } else {
            rest.windows(part.len().max(1)).position(|w| w == part)?
        };
        add_text(&mut out, &rest[..i]);
        at += i + part.len();
        for c in decode(&text[b..e])[s - b..t - b].iter().flatten() {
            if *c == b'\n' as u16 {
                out.push(b'\r' as u16);
            }
            out.push(*c);
        }
    }
    let tail = &whole[at..];
    if tail.iter().all(is_break) {
        // The code is the end: no line break after it.
        out.truncate(out.iter().rposition(|c| !is_break(c)).map_or(0, |i| i + 1));
    } else {
        add_text(&mut out, tail);
    }
    Some((out, only_code))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview::{create, render, tests::RICHEDIT};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    /// Issue #147: what a copy gives for each (from, to, more before, more after):
    /// from the first `from` to the end of the next `to` in a rendered document, from the real RichEdit. The
    /// clipboard is not touched.
    fn copied(md: &str, cases: &[(&str, &str, i32, i32)]) -> Vec<Option<(String, bool)>> {
        let _com = crate::TestCom::start();
        let _one = RICHEDIT.lock().unwrap_or_else(|e| e.into_inner());
        let null = std::ptr::null_mut();
        unsafe {
            let parent = CreateWindowExW(0, crate::wide("STATIC").as_ptr(), std::ptr::null(), WS_POPUP, 0, 0, 600, 400, null, null, null, std::ptr::null());
            let h = create(parent, 1);
            SetWindowPos(h, null, 0, 0, 600, 400, SWP_NOZORDER);
            render(h, md, None, &[]);
            let text = text_of(h);
            let find = |s: &str, from: usize| {
                let w: Vec<u16> = s.encode_utf16().collect();
                from + text[from..].windows(w.len()).position(|x| x == w).unwrap_or_else(|| panic!("{s:?} not in {:?}", String::from_utf16_lossy(&text)))
            };
            let out = cases
                .iter()
                .map(|&(from, to, before, after)| {
                    let s = find(from, 0);
                    let e = find(to, s) + to.encode_utf16().count();
                    clean(&text, (s as i32 - before) as usize, (e as i32 + after) as usize, &|s, e| data_of(h, s, e, CF_UNICODETEXT).map(|b| utf16(&b))).map(|(t, code)| (String::from_utf16_lossy(&t), code))
                })
                .collect();
            DestroyWindow(parent);
            out
        }
    }

    fn some(s: &str, only_code: bool) -> Option<(String, bool)> {
        Some((s.to_string(), only_code))
    }

    #[test]
    fn copied_code_is_the_code_of_the_file() {
        let md = "Intro with `npm test` here.\n\n```\nls -la\n```\n\nMiddle.\n\n```rust\nfn main() {\n\tlet a = 1;\n    b();\n\n}\n```\n\nEnd.\n";
        let many = "fn main() {\r\n\tlet a = 1;\r\n    b();\r\n\r\n}";
        let got = copied(
            md,
            &[
                ("ls -la", "ls -la", 0, 0),
                ("ls -la", "ls -la", 6, 6),  // the whole box and the lines around it
                ("ls -la", "ls -la", 0, 5),  // into the padding below
                ("fn main", "}", 5, 5),
                ("main() {", "b();", 0, 0),
                ("fn main", "{", 0, 5),      // one line, and into the padding of the next
                ("Middle.", "}", 0, 0),
                ("ls -la", "Middle.", 0, 0),
                ("Intro", "End.", 0, 0),
            ],
        );
        let want = [
            some("ls -la", true),
            some("ls -la", true),
            some("ls -la", true),
            some(many, true),
            some("main() {\r\n\tlet a = 1;\r\n    b();", true),
            some("fn main() {", true),
            some(&format!("Middle.\r\n\r\n{many}"), false),
            some("ls -la\r\n\r\nMiddle.", false),
            some(&format!("Intro with npm test here.\r\n\r\nls -la\r\n\r\nMiddle.\r\n\r\n{many}\r\n\r\nEnd."), false),
        ];
        assert_eq!(got, want);
    }

    /// A wrapped line is one line again, in a list and in a quote too, and
    /// blocks of code between tables and links keep the text around them.
    #[test]
    fn a_wrapped_line_and_code_in_boxes_copy_as_in_the_file() {
        let long = format!("echo {}\tend", "abcdefghi ".repeat(30));
        let md = format!("| A | B |\n|---|---|\n| 1 | 2 |\n\nSee [a](b.md):\n\n```\n{long}\nnext\n```\n\n- item\n\n  ```\n  cargo run\n  ```\n\n> Quoted\n>\n> ```\n> git status\n> ```\n\nTail\n");
        let got = copied(&md, &[("echo", "next", 0, 0), ("cargo run", "cargo run", 5, 5), ("git status", "git status", 2, 5), ("See", "next", 0, 0)]);
        assert_eq!(got, [some(&format!("{long}\r\nnext"), true), some("cargo run", true), some("git status", true), some(&format!("See a:\r\n\r\n{long}\r\nnext"), false)]);
    }

    /// Text without a code block, also with inline code, stays RichEdit's copy.
    #[test]
    fn a_copy_without_a_code_block_is_not_ours() {
        let md = "Intro with `npm test` here.\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n- item\n\n```\nls\n```\n";
        assert_eq!(copied(md, &[("npm test", "npm test", 0, 0), ("Intro", "item", 0, 1)]), [None, None]);
    }
}
