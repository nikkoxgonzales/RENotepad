//! Line commands without windows: Tab and Shift+Tab on lines, Ctrl+D, and the
//! bracket that matches the one at the caret. Lines end at CR LF, LF or CR,
//! because the editor keeps each file's own line breaks.

/// Replace `start..end` with `with`, then select `sel`.
#[derive(Debug, PartialEq, Eq)]
pub struct Edit {
    pub start: usize,
    pub end: usize,
    pub with: Vec<u16>,
    pub sel: (usize, usize),
}

const TAB: u16 = 9;
const SPACE: u16 = 32;

fn is_break(c: u16) -> bool {
    c == 10 || c == 13
}

fn line_start(t: &[u16], i: usize) -> usize {
    t[..i].iter().rposition(|&c| is_break(c)).map_or(0, |k| k + 1)
}

fn line_end(t: &[u16], i: usize) -> usize {
    t[i..].iter().position(|&c| is_break(c)).map_or(t.len(), |k| i + k)
}

/// The whole lines that the selection `s..e` touches, without the last line
/// break. A selection that ends at the start of a line leaves that line out.
fn block(t: &[u16], s: usize, e: usize) -> (usize, usize) {
    let start = line_start(t, s);
    let mut j = e;
    if e > s && line_start(t, e) == e {
        if t[j - 1] == 10 {
            j -= 1;
        }
        if j > 0 && t[j - 1] == 13 {
            j -= 1;
        }
    }
    let j = j.max(start);
    (start, line_end(t, line_start(t, j)))
}

/// How the Tab key indents in one editor tab: tab characters, or spaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IndentStyle {
    pub spaces: bool,
    /// The space step that the text shows (2 to 8). None: the text shows no
    /// clear step, so the indent is as wide as the Tab width setting.
    pub step: Option<usize>,
}

impl IndentStyle {
    pub const TABS: IndentStyle = IndentStyle { spaces: false, step: None };
    pub const SPACES: IndentStyle = IndentStyle { spaces: true, step: None };

    /// The width of one indent level in columns. The rule (issue #123): with
    /// spaces, the step that the file shows wins; a file with no clear step
    /// follows the Tab width setting `tab`. With tabs, it is `tab`.
    pub fn width(self, tab: usize) -> usize {
        if self.spaces { self.step.unwrap_or(tab).max(1) } else { tab.max(1) }
    }

    /// What one indent level is: `width` spaces, or one tab character.
    pub fn unit(self, tab: usize) -> Vec<u16> {
        if self.spaces { vec![SPACE; self.width(tab)] } else { vec![TAB] }
    }
}

/// The indent of this text, like VS Code: tabs, or spaces with the most
/// common step between the indents of two lines next to each other. None
/// when no line is indented: the text shows nothing, and the caller uses its
/// default (tabs, like Notepad, unless the user saved spaces).
/// Ceiling: reads the first 10,000 lines only.
pub fn detect_indent(t: &[u16]) -> Option<IndentStyle> {
    let (mut tabs, mut spaced) = (0usize, 0usize);
    let mut steps = [0usize; 9];
    let mut prev: Option<usize> = None;
    for line in t.split(|&c| c == 10).take(10_000) {
        let line = line.strip_suffix(&[13]).unwrap_or(line);
        if line.iter().all(|&c| c == SPACE || c == TAB) {
            continue; // blank lines say nothing
        }
        match line[0] {
            TAB => {
                tabs += 1;
                prev = None;
            }
            _ => {
                let n = line.iter().take_while(|&&c| c == SPACE).count();
                if n > 0 {
                    spaced += 1;
                }
                if let Some(p) = prev {
                    let step = n.abs_diff(p);
                    if (2..=8).contains(&step) {
                        steps[step] += 1;
                    }
                }
                prev = Some(n);
            }
        }
    }
    if spaced > tabs {
        // On a tie the smaller step wins. No step: the Tab width setting decides.
        let step = (2..=8).rev().max_by_key(|&k| steps[k]).filter(|&k| steps[k] > 0);
        Some(IndentStyle { spaces: true, step })
    } else if tabs > 0 {
        Some(IndentStyle::TABS)
    } else {
        None
    }
}

/// The 0-based display column at the end of `line` (text from a line start):
/// a tab moves to the next multiple of `tab`, as the editor draws it. Each
/// other UTF-16 unit counts one, as the status bar always counted.
pub fn display_col(line: &[u16], tab: usize) -> usize {
    let tab = tab.max(1);
    line.iter().fold(0, |c, &u| if u == TAB { (c / tab + 1) * tab } else { c + 1 })
}

/// Convert indentation to spaces (`to_tabs` false) or to tabs, in the whole
/// text. Only the leading spaces and tabs of each line change. The old indent
/// is measured in columns, a tab reaching the next multiple of `width`. To
/// spaces: that many spaces. To tabs: one tab for each `width` columns, then
/// spaces for the rest. A caret keeps its place in the text after the indent.
/// None when no line changes.
pub fn convert_indent(t: &[u16], to_tabs: bool, width: usize, sel: (usize, usize)) -> Option<Edit> {
    let width = width.max(1);
    let sel = (sel.0.min(t.len()), sel.1.min(t.len()));
    let mut mapped = sel;
    let mut out = Vec::with_capacity(t.len());
    let mut i = 0;
    loop {
        let mut j = i;
        while j < t.len() && (t[j] == SPACE || t[j] == TAB) {
            j += 1;
        }
        let col = display_col(&t[i..j], width);
        let out_start = out.len();
        if to_tabs {
            out.extend(std::iter::repeat_n(TAB, col / width));
            out.extend(std::iter::repeat_n(SPACE, col % width));
        } else {
            out.extend(std::iter::repeat_n(SPACE, col));
        }
        let new_ind = out.len() - out_start;
        let le = line_end(t, j);
        let next = if le < t.len() && t[le] == 13 && t.get(le + 1) == Some(&10) { le + 2 } else { (le + 1).min(t.len()) };
        // A position on this line, or between its CR and LF.
        let owns = |p: usize| p >= i && (p <= le || p < next);
        let map = |p: usize| out_start + if p >= j { new_ind + (p.min(le) - j) } else { (p - i).min(new_ind) };
        if owns(sel.0) {
            mapped.0 = map(sel.0);
        }
        if owns(sel.1) {
            mapped.1 = map(sel.1);
        }
        out.extend_from_slice(&t[j..le]);
        if le >= t.len() {
            break;
        }
        out.extend_from_slice(&t[le..next]);
        i = next;
    }
    (out != t).then_some(Edit { start: 0, end: t.len(), with: out, sel: mapped })
}

/// How many spaces a Tab inserts at `col` with this unit (to the next stop),
/// or None for a tab character.
pub fn spaces_for_tab(unit: &[u16], col: usize) -> Option<usize> {
    (unit.first() == Some(&SPACE)).then(|| unit.len() - col % unit.len())
}

/// Tab (indent) or Shift+Tab (outdent) on each line that `s..e` touches.
/// Indent skips empty lines. Outdent takes off one tab, or up to one unit of
/// spaces (`tab` spaces, the Tab width, when the unit is a tab). None when no
/// line changes.
pub fn indent(t: &[u16], s: usize, e: usize, unit: &[u16], outdent: bool, tab: usize) -> Option<Edit> {
    let (start, end) = block(t, s, e);
    let width = if unit.first() == Some(&SPACE) { unit.len() } else { tab.max(1) };
    // Per line: its start in `t`, and what goes in or out there.
    let mut lines: Vec<(usize, usize)> = Vec::new();
    let mut with = Vec::with_capacity(end - start + unit.len());
    let mut i = start;
    loop {
        let le = line_end(t, i);
        let line = &t[i..le];
        let n = if outdent {
            match line.first() {
                Some(&TAB) => 1,
                _ => line.iter().take(width).take_while(|&&c| c == SPACE).count(),
            }
        } else if line.is_empty() {
            0
        } else {
            unit.len()
        };
        if outdent {
            with.extend_from_slice(&line[n..]);
        } else {
            if n > 0 {
                with.extend_from_slice(unit);
            }
            with.extend_from_slice(line);
        }
        lines.push((i, n));
        if le >= end {
            break;
        }
        // The line break: CR LF, LF or CR.
        let next = if t[le] == 13 && t.get(le + 1) == Some(&10) { le + 2 } else { le + 1 };
        with.extend_from_slice(&t[le..next]);
        i = next;
    }
    if lines.iter().all(|&(_, n)| n == 0) {
        return None;
    }
    let map = |p: usize| -> usize {
        let mut shift: isize = 0;
        for &(ls, n) in &lines {
            if p < ls {
                break;
            }
            let own = if outdent { -((n.min(p - ls)) as isize) } else if p > ls { n as isize } else { 0 };
            let full = if outdent { -(n as isize) } else { n as isize };
            // Lines that end before p move it by their full change.
            let le = line_end(t, ls);
            shift += if p > le { full } else { own };
        }
        (p as isize + shift) as usize
    };
    Some(Edit { start, end, sel: (map(s), map(e)), with })
}

/// Ctrl+D: a copy of the lines that `s..e` touches goes below them, and the
/// selection moves into the copy. The copy uses the line break of the text.
pub fn duplicate(t: &[u16], s: usize, e: usize) -> Edit {
    let (start, end) = block(t, s, e);
    let at = if end < t.len() { end } else { t.iter().position(|&c| is_break(c)).unwrap_or(t.len()) };
    let brk: Vec<u16> = match t.get(at) {
        Some(13) if t.get(at + 1) == Some(&10) => vec![13, 10],
        Some(&c) => vec![c],
        None => vec![13, 10],
    };
    let shift = brk.len() + end - start;
    let mut with = brk;
    with.extend_from_slice(&t[start..end]);
    Edit { start: end, end, with, sel: (s + shift, e + shift) }
}

/// The length of the line break at `i`: CR LF, LF or CR. 0: no break there.
fn break_len(t: &[u16], i: usize) -> usize {
    match t.get(i) {
        Some(13) if t.get(i + 1) == Some(&10) => 2,
        Some(&c) if is_break(c) => 1,
        _ => 0,
    }
}

/// The length of the line break that ends at `i`. 0: no break there.
fn break_len_before(t: &[u16], i: usize) -> usize {
    match t[..i] {
        [.., 13, 10] => 2,
        [.., c] if is_break(c) => 1,
        _ => 0,
    }
}

/// Alt+Up and Alt+Down: the lines that `s..e` touches change places with the
/// line above or below, and the selection stays on them. None: no line there.
pub fn move_lines(t: &[u16], s: usize, e: usize, down: bool) -> Option<Edit> {
    let (s, e) = (s.min(t.len()), e.min(t.len()));
    let (start, end) = block(t, s, e);
    let block = &t[start..end];
    // The other line and the break between the two. The break stays between them.
    let (from, to, with, new_start) = if down {
        let brk = break_len(t, end);
        if brk == 0 {
            return None;
        }
        let to = line_end(t, end + brk);
        let with = [&t[end + brk..to], &t[end..end + brk], block].concat();
        (start, to, with, to - block.len())
    } else {
        let brk = break_len_before(t, start);
        if brk == 0 {
            return None;
        }
        let from = line_start(t, start - brk);
        let with = [block, &t[start - brk..start], &t[from..start - brk]].concat();
        (from, end, with, from)
    };
    // A selection that ended after the block's line break ends after it again.
    let new_end = new_start + block.len();
    let sel_end = if e <= end {
        new_start + (e - start)
    } else if down {
        new_end + break_len(t, to)
    } else {
        new_end + break_len_before(t, start)
    };
    Some(Edit { start: from, end: to, with, sel: (new_start + (s - start), sel_end) })
}

/// What Ctrl+Backspace and Ctrl+Delete (`forward`) take away at `caret`.
/// `stop` is where Ctrl+Left or Ctrl+Right goes from there. Inside a line the
/// range ends at the line's edge at most, and at the edge it is the line break.
/// None at the start or the end of the text.
pub fn word_range(t: &[u16], caret: usize, stop: usize, forward: bool) -> Option<(usize, usize)> {
    let c = caret.min(t.len());
    // A stop inside a surrogate pair moves to the far side of the pair.
    let in_pair = |i: usize| i > 0 && i < t.len() && (0xD800..0xDC00).contains(&t[i - 1]) && (0xDC00..0xE000).contains(&t[i]);
    if forward {
        if c == t.len() {
            return None;
        }
        let brk = break_len(t, c);
        let end = if brk > 0 { c + brk } else { stop.clamp(c + 1, line_end(t, c)) };
        Some((c, end + in_pair(end) as usize))
    } else {
        if c == 0 {
            return None;
        }
        let brk = break_len_before(t, c);
        let start = if brk > 0 { c - brk } else { stop.clamp(line_start(t, c), c - 1) };
        Some((start - in_pair(start) as usize, c))
    }
}

/// The bracket beside the caret and its partner: the one before the caret
/// first, then the one after it. Brackets in strings count too.
/// Ceiling: looks 1M characters far at most, so an unmatched bracket in a big
/// file costs about 1 ms.
pub fn match_bracket(t: &[u16], caret: usize) -> Option<(usize, usize)> {
    const LIMIT: usize = 1 << 20;
    let pair = |c: u16| -> Option<(u16, u16, bool)> {
        Some(match c {
            0x28 => (0x28, 0x29, true),
            0x5B => (0x5B, 0x5D, true),
            0x7B => (0x7B, 0x7D, true),
            0x29 => (0x28, 0x29, false),
            0x5D => (0x5B, 0x5D, false),
            0x7D => (0x7B, 0x7D, false),
            _ => return None,
        })
    };
    for i in [caret.checked_sub(1), Some(caret)].into_iter().flatten() {
        let Some((open, close, forward)) = t.get(i).and_then(|&c| pair(c)) else { continue };
        let mut depth = 0usize;
        let found = if forward {
            t[i + 1..t.len().min(i + 1 + LIMIT)].iter().position(|&c| {
                if c == open {
                    depth += 1;
                } else if c == close {
                    if depth == 0 {
                        return true;
                    }
                    depth -= 1;
                }
                false
            }).map(|k| i + 1 + k)
        } else {
            t[i.saturating_sub(LIMIT)..i].iter().rposition(|&c| {
                if c == close {
                    depth += 1;
                } else if c == open {
                    if depth == 0 {
                        return true;
                    }
                    depth -= 1;
                }
                false
            }).map(|k| i.saturating_sub(LIMIT) + k)
        };
        if let Some(m) = found {
            return Some((i, m));
        }
    }
    None
}


use std::collections::HashSet;

/// Split UTF-16 text into (line_content, line_ending) slices preserving CRLF, LF, and CR.
fn split_lines_with_eol(t: &[u16]) -> Vec<(&[u16], &[u16])> {
    let mut out = Vec::new();
    if t.is_empty() {
        return out;
    }
    let mut i = 0;
    while i < t.len() {
        let start = i;
        while i < t.len() && !is_break(t[i]) {
            i += 1;
        }
        let end = i;
        let eol_start = i;
        if i < t.len() {
            if t[i] == 13 && i + 1 < t.len() && t[i + 1] == 10 {
                i += 2;
            } else {
                i += 1;
            }
        }
        out.push((&t[start..end], &t[eol_start..i]));
    }
    out
}

fn dominant_eol(t: &[u16]) -> &'static [u16] {
    let mut i = 0;
    while i < t.len() {
        if t[i] == 13 {
            if i + 1 < t.len() && t[i + 1] == 10 {
                return &[13, 10];
            }
            return &[13];
        }
        if t[i] == 10 {
            return &[10];
        }
        i += 1;
    }
    &[13, 10]
}

/// Don't leave a caret between CR and LF or inside a surrogate pair.
fn snap_safe(t: &[u16], pos: usize) -> usize {
    let pos = pos.min(t.len());
    if pos == 0 || pos >= t.len() {
        return pos;
    }
    if t[pos - 1] == 13 && t[pos] == 10 {
        return pos - 1;
    }
    if (0xD800..0xDC00).contains(&t[pos - 1]) && (0xDC00..0xE000).contains(&t[pos]) {
        return pos - 1;
    }
    pos
}

/// (0-based line, column in UTF-16 units) of `pos` in `t`. A position
/// between CR and LF counts as the end of the line it ends, never as the
/// start of the next.
fn line_col_of(t: &[u16], pos: usize) -> (usize, usize) {
    let pos = pos.min(t.len());
    let (mut line, mut start, mut i) = (0usize, 0usize, 0usize);
    while i < pos {
        match t[i] {
            13 => {
                if i + 1 < t.len() && t[i + 1] == 10 {
                    if pos == i + 1 {
                        return (line, i - start);
                    }
                    i += 2;
                } else {
                    i += 1;
                }
                line += 1;
                start = i;
            }
            10 => {
                i += 1;
                line += 1;
                start = i;
            }
            _ => i += 1,
        }
    }
    (line, pos - start)
}

/// Offset of (line, col) in `t`, clamped to the last line and that line's
/// length, and snapped off CRLF / surrogate boundaries.
fn offset_for_line_col(t: &[u16], line: usize, col: usize) -> usize {
    let (mut cur, mut start, mut i) = (0usize, 0usize, 0usize);
    while cur < line && i < t.len() {
        match t[i] {
            13 => {
                i += if i + 1 < t.len() && t[i + 1] == 10 { 2 } else { 1 };
                cur += 1;
                start = i;
            }
            10 => {
                i += 1;
                cur += 1;
                start = i;
            }
            _ => i += 1,
        }
    }
    let mut end = start;
    while end < t.len() && !is_break(t[end]) {
        end += 1;
    }
    snap_safe(t, (start + col).min(end))
}

fn map_pos(old: &[u16], new: &[u16], pos: usize) -> usize {
    let (line, col) = line_col_of(old, pos.min(old.len()));
    offset_for_line_col(new, line, col)
}

fn whole_doc_edit(t: &[u16], out: Vec<u16>, sel: (usize, usize)) -> Option<Edit> {
    if out == t {
        return None;
    }
    let mapped = (map_pos(t, &out, sel.0), map_pos(t, &out, sel.1));
    let mapped = if mapped.0 <= mapped.1 { mapped } else { (mapped.1, mapped.0) };
    Some(Edit { start: 0, end: t.len(), with: out, sel: mapped })
}


/// Convert every line ending in `t` to `eol` (&[13, 10], &[10], or &[13]).
pub fn convert_eol(t: &[u16], eol: &[u16], sel: (usize, usize)) -> Option<Edit> {
    if t.is_empty() {
        return None;
    }
    let lines = split_lines_with_eol(t);
    let mut out = Vec::with_capacity(t.len() + 16);
    for (content, brk) in lines {
        out.extend_from_slice(content);
        if !brk.is_empty() {
            out.extend_from_slice(eol);
        }
    }
    whole_doc_edit(t, out, sel)
}

/// Remove lines that have zero characters (empty lines).
pub fn remove_empty_lines(t: &[u16], sel: (usize, usize)) -> Option<Edit> {
    if t.is_empty() {
        return None;
    }
    let lines = split_lines_with_eol(t);
    let trailing_eol = lines.last().is_some_and(|(_, brk)| !brk.is_empty());
    let kept: Vec<(&[u16], &[u16])> = lines.into_iter().filter(|(c, _)| !c.is_empty()).collect();
    let mut out = Vec::with_capacity(t.len());
    for (idx, (content, brk)) in kept.iter().enumerate() {
        out.extend_from_slice(content);
        if idx + 1 < kept.len() {
            out.extend_from_slice(if brk.is_empty() { dominant_eol(t) } else { brk });
        } else if trailing_eol && !brk.is_empty() {
            out.extend_from_slice(brk);
        }
    }
    whole_doc_edit(t, out, sel)
}

/// Remove lines that are empty or contain only whitespace.
pub fn remove_blank_lines(t: &[u16], sel: (usize, usize)) -> Option<Edit> {
    if t.is_empty() {
        return None;
    }
    let is_blank = |line: &[u16]| {
        line.iter().all(|&c| c == SPACE || c == TAB || char::from_u32(c as u32).is_some_and(char::is_whitespace))
    };
    let lines = split_lines_with_eol(t);
    let trailing_eol = lines.last().is_some_and(|(_, brk)| !brk.is_empty());
    let kept: Vec<(&[u16], &[u16])> = lines.into_iter().filter(|(c, _)| !is_blank(c)).collect();
    let mut out = Vec::with_capacity(t.len());
    for (idx, (content, brk)) in kept.iter().enumerate() {
        out.extend_from_slice(content);
        if idx + 1 < kept.len() {
            out.extend_from_slice(if brk.is_empty() { dominant_eol(t) } else { brk });
        } else if trailing_eol && !brk.is_empty() {
            out.extend_from_slice(brk);
        }
    }
    whole_doc_edit(t, out, sel)
}

/// Remove duplicate lines while preserving first-seen order.
pub fn remove_duplicate_lines(t: &[u16], sel: (usize, usize)) -> Option<Edit> {
    if t.is_empty() {
        return None;
    }
    let lines = split_lines_with_eol(t);
    let trailing_eol = lines.last().is_some_and(|(_, brk)| !brk.is_empty());
    let mut seen: HashSet<&[u16]> = HashSet::with_capacity(lines.len());
    let kept: Vec<(&[u16], &[u16])> = lines.into_iter().filter(|(c, _)| seen.insert(*c)).collect();
    let mut out = Vec::with_capacity(t.len());
    for (idx, (content, brk)) in kept.iter().enumerate() {
        out.extend_from_slice(content);
        if idx + 1 < kept.len() {
            out.extend_from_slice(if brk.is_empty() { dominant_eol(t) } else { brk });
        } else if trailing_eol && !brk.is_empty() {
            out.extend_from_slice(brk);
        }
    }
    whole_doc_edit(t, out, sel)
}

/// Sort lines lexicographically (ascending or descending), preserving line endings.
pub fn sort_lines(t: &[u16], descending: bool, sel: (usize, usize)) -> Option<Edit> {
    if t.is_empty() {
        return None;
    }
    let lines = split_lines_with_eol(t);
    if lines.len() <= 1 {
        return None;
    }
    let eol = dominant_eol(t);
    let trailing_eol = lines.last().is_some_and(|(_, brk)| !brk.is_empty());
    let mut contents: Vec<&[u16]> = lines.into_iter().map(|(c, _)| c).collect();
    if descending {
        contents.sort_by(|a, b| b.cmp(a));
    } else {
        contents.sort();
    }
    let mut out = Vec::with_capacity(t.len());
    for (idx, content) in contents.iter().enumerate() {
        out.extend_from_slice(content);
        if idx + 1 < contents.len() || trailing_eol {
            out.extend_from_slice(eol);
        }
    }
    whole_doc_edit(t, out, sel)
}

/// Trim trailing spaces and tabs from every line, preserving line endings.
pub fn trim_trailing_whitespace(t: &[u16], sel: (usize, usize)) -> Option<Edit> {
    if t.is_empty() {
        return None;
    }
    let lines = split_lines_with_eol(t);
    let mut out = Vec::with_capacity(t.len());
    for (content, brk) in lines {
        let mut end = content.len();
        while end > 0 && (content[end - 1] == SPACE || content[end - 1] == TAB) {
            end -= 1;
        }
        out.extend_from_slice(&content[..end]);
        out.extend_from_slice(brk);
    }
    whole_doc_edit(t, out, sel)
}

/// The fixes that Save makes, as one narrow edit (None: nothing changes).
/// `trim`: remove the spaces and tabs at each line end, but in Markdown
/// (`markdown`) keep a line with text that ends in two or more spaces: that is
/// a hard line break. `final_eol`: a text that has characters and does not end
/// in a line break gets this one. The selection keeps its lines and columns,
/// clamped to the new line ends.
pub fn save_fixups(t: &[u16], sel: (usize, usize), trim: bool, markdown: bool, final_eol: Option<&[u16]>) -> Option<Edit> {
    let mut out = Vec::with_capacity(t.len() + 2);
    for (content, brk) in split_lines_with_eol(t) {
        let mut end = content.len();
        if trim {
            while end > 0 && (content[end - 1] == SPACE || content[end - 1] == TAB) {
                end -= 1;
            }
            if markdown && end > 0 && content.ends_with(&[SPACE, SPACE]) {
                end = content.len(); // a hard line break
            }
        }
        out.extend_from_slice(&content[..end]);
        out.extend_from_slice(brk);
    }
    if let Some(eol) = final_eol {
        if out.last().is_some_and(|&c| !is_break(c)) {
            out.extend_from_slice(eol);
        }
    }
    if out == t {
        return None;
    }
    let mapped = (map_pos(t, &out, sel.0), map_pos(t, &out, sel.1));
    let sel = if mapped.0 <= mapped.1 { mapped } else { (mapped.1, mapped.0) };
    // Only the changed middle goes into the editor and the undo step.
    let pre = t.iter().zip(&out).take_while(|(a, b)| a == b).count();
    let max_suf = t.len().min(out.len()) - pre;
    let suf = t.iter().rev().zip(out.iter().rev()).take(max_suf).take_while(|(a, b)| a == b).count();
    Some(Edit { start: pre, end: t.len() - suf, with: out[pre..out.len() - suf].to_vec(), sel })
}

/// True if UTF-16 code unit `c` is a word character (alphanumeric or underscore).
pub fn is_word_u16(c: u16) -> bool {
    if c < 128 {
        let b = c as u8;
        b.is_ascii_alphanumeric() || b == b'_'
    } else {
        char::from_u32(c as u32).is_some_and(char::is_alphanumeric)
    }
}

/// If `s..e` selects a single whole word (length >= 2, <= 128, all word chars,
/// bounded by non-word chars), return that word slice.
pub fn selected_smart_word(t: &[u16], s: usize, e: usize) -> Option<&[u16]> {
    if e <= s || e > t.len() {
        return None;
    }
    let len = e - s;
    if !(2..=128).contains(&len) {
        return None;
    }
    let word = &t[s..e];
    if !word.iter().all(|&c| is_word_u16(c)) {
        return None;
    }
    let left_ok = s == 0 || !is_word_u16(t[s - 1]);
    let right_ok = e == t.len() || !is_word_u16(t[e]);
    (left_ok && right_ok).then_some(word)
}

/// Count all whole-word occurrences of `word` in `t` (zero allocation).
pub fn count_word_occurrences(t: &[u16], word: &[u16]) -> usize {
    let wlen = word.len();
    if wlen == 0 || t.len() < wlen {
        return 0;
    }
    let first = word[0];
    let mut count = 0usize;
    let mut i = 0usize;
    let limit = t.len() - wlen;
    while i <= limit {
        if t[i] == first && &t[i..i + wlen] == word {
            let left_ok = i == 0 || !is_word_u16(t[i - 1]);
            let right_ok = i + wlen == t.len() || !is_word_u16(t[i + wlen]);
            if left_ok && right_ok {
                count += 1;
                i += wlen;
                continue;
            }
        }
        i += 1;
    }
    count
}

/// Append all whole-word occurrences of `word` inside `range_start..range_end`
/// (excluding `skip_sel`) into `out`, capped at `max_hits`.
pub fn find_word_occurrences_in_range(
    t: &[u16],
    word: &[u16],
    range_start: usize,
    range_end: usize,
    skip_sel: (usize, usize),
    max_hits: usize,
    out: &mut Vec<(usize, usize)>,
) {
    out.clear();
    let wlen = word.len();
    if wlen == 0 || t.len() < wlen {
        return;
    }
    let start = range_start.min(t.len());
    let end = range_end.min(t.len());
    if end < start + wlen {
        return;
    }
    let first = word[0];
    let mut i = start;
    let limit = end - wlen;
    while i <= limit && out.len() < max_hits {
        if t[i] == first && &t[i..i + wlen] == word {
            let left_ok = i == 0 || !is_word_u16(t[i - 1]);
            let right_ok = i + wlen == t.len() || !is_word_u16(t[i + wlen]);
            if left_ok && right_ok {
                let hit = (i, i + wlen);
                if hit != skip_sel {
                    out.push(hit);
                }
                i += wlen;
                continue;
            }
        }
        i += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn run(t: &str, e: &Edit) -> String {
        let mut v = w(t);
        v.splice(e.start..e.end, e.with.iter().copied());
        String::from_utf16(&v).unwrap()
    }

    /// Move the lines at `s..e`: the new text, and the text that is selected then.
    fn moved(t: &str, s: usize, e: usize, down: bool) -> Option<(String, String, usize)> {
        let ed = move_lines(&w(t), s, e, down)?;
        let out = run(t, &ed);
        let sel = String::from_utf16(&w(&out)[ed.sel.0..ed.sel.1]).unwrap();
        Some((out, sel, ed.sel.0))
    }

    #[test]
    fn a_moved_line_keeps_the_caret_and_the_line_breaks() {
        let t = "* First\r\n* Second\r\n* Third";
        assert_eq!(moved(t, 11, 11, false), Some(("* Second\r\n* First\r\n* Third".into(), "".into(), 2)));
        assert_eq!(moved(t, 2, 2, true), Some(("* Second\r\n* First\r\n* Third".into(), "".into(), 12)));
        // Mixed line breaks: each break stays at its place.
        assert_eq!(moved("a\r\nb\nc", 0, 0, true), Some(("b\r\na\nc".into(), "".into(), 3)));
    }

    #[test]
    fn the_last_line_without_a_line_break_moves() {
        assert_eq!(moved("one\r\ntwo", 7, 7, false), Some(("two\r\none".into(), "".into(), 2)));
        assert_eq!(moved("one\r\ntwo", 1, 1, true), Some(("two\r\none".into(), "".into(), 6)));
        // The empty line after a last line break is a line too.
        assert_eq!(moved("a\nb\n", 2, 2, true), Some(("a\n\nb".into(), "".into(), 3)));
    }

    #[test]
    fn no_line_to_move_past_changes_nothing() {
        assert_eq!(moved("a\nb", 0, 0, false), None);
        assert_eq!(moved("a\nb", 3, 3, true), None);
        assert_eq!(moved("", 0, 0, true), None);
    }

    #[test]
    fn a_selection_moves_all_its_lines_and_stays_on_them() {
        let t = "a\r\nbb\r\ncc\r\nd";
        assert_eq!(moved(t, 4, 8, false), Some(("bb\r\ncc\r\na\r\nd".into(), "b\r\nc".into(), 1)));
        assert_eq!(moved(t, 4, 8, true), Some(("a\r\nd\r\nbb\r\ncc".into(), "b\r\nc".into(), 7)));
        // A selection that ends at a line start leaves that line out.
        assert_eq!(moved(t, 3, 7, false), Some(("bb\r\na\r\ncc\r\nd".into(), "bb\r\n".into(), 0)));
        assert_eq!(moved(t, 3, 7, true), Some(("a\r\ncc\r\nbb\r\nd".into(), "bb\r\n".into(), 7)));
        // It ends at the end of the text when no line break is left after it.
        assert_eq!(moved("a\nb", 0, 2, true), Some(("b\na".into(), "a".into(), 2)));
    }

    #[test]
    fn a_word_delete_stops_at_the_line_edge() {
        let t = w("ab  cd\r\n  ef");
        assert_eq!(word_range(&t, 6, 4, false), Some((4, 6)));
        assert_eq!(word_range(&t, 0, 4, true), Some((0, 4)));
        // Ctrl+Left in the indent of line 2 goes to line 1, Ctrl+Right from "cd" to line 2.
        assert_eq!(word_range(&t, 9, 4, false), Some((8, 9)));
        assert_eq!(word_range(&t, 4, 8, true), Some((4, 6)));
    }

    #[test]
    fn a_word_delete_at_the_line_edge_takes_the_whole_line_break() {
        let t = w("a\r\nb\nc");
        assert_eq!(word_range(&t, 3, 0, false), Some((1, 3)));
        assert_eq!(word_range(&t, 1, 3, true), Some((1, 3)));
        assert_eq!(word_range(&t, 5, 3, false), Some((4, 5)));
        assert_eq!(word_range(&t, 4, 5, true), Some((4, 5)));
    }

    #[test]
    fn a_word_delete_at_the_end_of_the_text_does_nothing() {
        let t = w("ab");
        assert_eq!(word_range(&t, 0, 0, false), None);
        assert_eq!(word_range(&t, 2, 2, true), None);
    }

    #[test]
    fn a_word_delete_never_splits_a_surrogate_pair() {
        let t = w("x\u{1F600}y"); // x, high, low, y
        assert_eq!(word_range(&t, 3, 2, false), Some((1, 3)));
        assert_eq!(word_range(&t, 1, 2, true), Some((1, 3)));
        assert_eq!(word_range(&t, 3, 3, false), Some((1, 3))); // the control did not move
    }

    #[test]
    fn indent_unit_follows_the_text() {
        let unit = |t: &str| detect_indent(&w(t)).unwrap_or(IndentStyle::TABS).unit(8);
        assert_eq!(unit("{\n  \"a\": {\n    \"b\": 1\n  }\n}"), w("  "));
        assert_eq!(unit("{\r\n    \"a\": 1,\r\n    \"b\": 2\r\n}"), w("    "));
        assert_eq!(unit("{\n\t\"a\": 1\n}"), w("\t"));
        assert_eq!(unit("KEY=1\nOTHER=2"), w("\t"));
        assert_eq!(detect_indent(&w("KEY=1\nOTHER=2")), None, "no indented line: no evidence");
    }

    /// Issue #123: spaces with no clear step follow the Tab width setting;
    /// a file with a clear step keeps it at every setting.
    #[test]
    fn a_spaces_file_with_no_clear_step_follows_the_tab_width() {
        // Space-indented lines, but no step of 2 to 8 between two lines.
        let st = detect_indent(&w("a\n b\n c")).unwrap();
        assert_eq!(st, IndentStyle { spaces: true, step: None });
        for tab in [2, 4, 8] {
            assert_eq!(st.width(tab), tab);
            assert_eq!(st.unit(tab), vec![SPACE; tab]);
        }
        let clear = detect_indent(&w("a\n  b\n    c")).unwrap();
        assert_eq!(clear.step, Some(2));
        for tab in [2, 4, 8] {
            assert_eq!(clear.width(tab), 2);
        }
        for tab in [2, 4, 8] {
            assert_eq!(IndentStyle::TABS.width(tab), tab);
            assert_eq!(IndentStyle::TABS.unit(tab), w("\t"));
        }
    }

    #[test]
    fn display_col_counts_a_tab_to_the_next_stop() {
        for (tab, want) in [(2usize, [0usize, 2, 3, 4, 4, 6]), (4, [0, 4, 5, 8, 8, 12]), (8, [0, 8, 9, 16, 16, 24])] {
            assert_eq!(display_col(&w(""), tab), want[0]);
            assert_eq!(display_col(&w("\t"), tab), want[1]);
            assert_eq!(display_col(&w("\tx"), tab), want[2]);
            assert_eq!(display_col(&w("\tx\t"), tab), want[3]);
            assert_eq!(display_col(&w("\t\t"), tab), want[4]);
            assert_eq!(display_col(&w("\t\t\t"), tab), want[5]);
        }
        // A tab after text that ends on a stop goes to the next stop.
        assert_eq!(display_col(&w("abcd\t"), 4), 8);
        assert_eq!(display_col(&w("ab\t"), 4), 4);
        assert_eq!(display_col(&w("ab\t"), 2), 4);
        assert_eq!(display_col(&w("abc"), 4), 3);
    }

    #[test]
    fn convert_indentation_to_spaces_and_back_with_mixed_indents() {
        // Mixed: a tab, spaces then a tab, a tab then spaces, a blank line, text with a tab inside.
        let t = "\ta\r\n  \tb\n\t  c\n\n  \nd\te";
        let e = convert_indent(&w(t), false, 4, (0, 0)).unwrap();
        assert_eq!(run(t, &e), "    a\r\n    b\n      c\n\n  \nd\te", "only leading whitespace changes");
        let spaced = run(t, &e);
        let back = convert_indent(&w(&spaced), true, 4, (0, 0)).unwrap();
        assert_eq!(run(&spaced, &back), "\ta\r\n\tb\n\t  c\n\n  \nd\te");
        // Width 2: a tab is two columns; 6 spaces become 3 tabs.
        let e = convert_indent(&w("      x\n   y"), true, 2, (0, 0)).unwrap();
        assert_eq!(run("      x\n   y", &e), "\t\t\tx\n\t y");
        let e = convert_indent(&w("\t\tx"), false, 8, (0, 0)).unwrap();
        assert_eq!(run("\t\tx", &e), format!("{}x", " ".repeat(16)));
        // Nothing to change.
        assert_eq!(convert_indent(&w("a\n    b"), false, 4, (0, 0)), None);
        assert_eq!(convert_indent(&w(""), true, 4, (0, 0)), None);
    }

    #[test]
    fn convert_indentation_keeps_the_caret_after_the_indent() {
        let t = "x\n\tabc";
        // Caret before "b" (offset 4), selection end at the text end.
        let e = convert_indent(&w(t), false, 4, (4, 6)).unwrap();
        assert_eq!(run(t, &e), "x\n    abc");
        assert_eq!(e.sel, (7, 9));
        // A caret inside the old indent stays inside the new one.
        let t = "        y";
        let e = convert_indent(&w(t), true, 4, (6, 9)).unwrap();
        assert_eq!(run(t, &e), "\t\ty");
        assert_eq!(e.sel, (2, 3));
    }

    #[test]
    fn tab_goes_to_the_next_stop() {
        assert_eq!(spaces_for_tab(&w("    "), 0), Some(4));
        assert_eq!(spaces_for_tab(&w("    "), 5), Some(3));
        assert_eq!(spaces_for_tab(&w("\t"), 3), None);
    }

    #[test]
    fn indent_each_selected_line_but_empty_ones() {
        let t = "a\r\n\r\nb\r\nc";
        // From inside "a" to the end of "b".
        let e = indent(&w(t), 1, 6, &w("  "), false, 8).unwrap();
        assert_eq!(run(t, &e), "  a\r\n\r\n  b\r\nc");
        assert_eq!(e.sel, (3, 10));
    }

    #[test]
    fn a_selection_that_ends_at_a_line_start_leaves_that_line() {
        let t = "a\nb\nc";
        let e = indent(&w(t), 0, 4, &w("\t"), false, 8).unwrap();
        assert_eq!(run(t, &e), "\ta\n\tb\nc");
        // The start at column 0 stays at column 0; the end moves with the text.
        assert_eq!(e.sel, (0, 6));
    }

    #[test]
    fn outdent_takes_a_tab_or_one_unit_of_spaces() {
        let t = "\ta\n      b\n c\nd";
        let e = indent(&w(t), 0, t.len(), &w("    "), true, 8).unwrap();
        assert_eq!(run(t, &e), "a\n  b\nc\nd");
        assert_eq!(e.sel, (0, 9));
        assert_eq!(indent(&w("a\nb"), 0, 3, &w("  "), true, 8), None);
    }

    /// Shift+Tab on lines indented less than one unit takes off what is there.
    #[test]
    fn outdent_with_short_indents_takes_what_is_there() {
        let t = " a\n  b\n   c\n\td\ne";
        let e = indent(&w(t), 0, t.len(), &w("    "), true, 8).unwrap();
        assert_eq!(run(t, &e), "a\nb\nc\nd\ne");
        // A tab unit outdents up to Tab width spaces.
        for (tab, want) in [(2usize, "    x\ny"), (4, "  x\ny"), (8, "x\ny")] {
            let t = "      x\n y";
            let e = indent(&w(t), 0, t.len(), &w("\t"), true, tab).unwrap();
            assert_eq!(run(t, &e), want, "tab width {tab}");
        }
    }

    #[test]
    fn outdent_moves_a_caret_inside_the_removed_spaces_to_the_line_start() {
        let t = "x\n    y";
        let e = indent(&w(t), 4, 4, &w("    "), true, 8).unwrap();
        assert_eq!(run(t, &e), "x\ny");
        assert_eq!(e.sel, (2, 2));
    }

    #[test]
    fn duplicate_copies_the_line_below_and_moves_the_caret() {
        let t = "one\r\ntwo\r\nthree";
        let e = duplicate(&w(t), 6, 6); // in "two"
        assert_eq!(run(t, &e), "one\r\ntwo\r\ntwo\r\nthree");
        assert_eq!(e.sel, (11, 11));
    }

    #[test]
    fn duplicate_the_last_line_uses_the_text_line_break() {
        let t = "a\nlast";
        let e = duplicate(&w(t), 6, 6);
        assert_eq!(run(t, &e), "a\nlast\nlast");
        assert_eq!(e.sel, (11, 11));
        let e = duplicate(&w("solo"), 0, 0);
        assert_eq!(run("solo", &e), "solo\r\nsolo");
    }

    #[test]
    fn duplicate_a_selection_of_lines() {
        let t = "a\nb\nc";
        let e = duplicate(&w(t), 0, 3); // "a\nb"
        assert_eq!(run(t, &e), "a\nb\na\nb\nc");
        assert_eq!(e.sel, (4, 7));
    }

    #[test]
    fn match_bracket_finds_the_partner() {
        let t = w("{\"a\": [1, (2)], \"b\": {}}");
        assert_eq!(match_bracket(&t, 0), Some((0, 23)));
        assert_eq!(match_bracket(&t, 24), Some((23, 0)));
        assert_eq!(match_bracket(&t, 6), Some((6, 13))); // before "["
        assert_eq!(match_bracket(&t, 14), Some((13, 6))); // after "]"
        assert_eq!(match_bracket(&t, 3), None);
        assert_eq!(match_bracket(&w("(()"), 0), None);
    }

    #[test]
    fn match_bracket_handles_parentheses() {
        let t = w("fn(a, (b))");
        assert_eq!(match_bracket(&t, 2), Some((2, 9)));   // before outer '('
        assert_eq!(match_bracket(&t, 10), Some((9, 2)));  // after outer ')'
        assert_eq!(match_bracket(&t, 6), Some((6, 8)));   // before inner '('
        assert_eq!(match_bracket(&t, 9), Some((8, 6)));   // after inner ')'
    }

    #[test]
    fn indent_unit_ignores_whitespace_blank_lines_and_counts_tabs() {
        // Blank lines with spaces/tabs must not affect indent detection.
        assert_eq!(detect_indent(&w("{\n  \n\t\n  a\n    b\n}")).unwrap().unit(8), w("  "));
        // Multiple tab-indented lines outvote a single space-indented line.
        assert_eq!(detect_indent(&w("{\n\ta\n\tb\n  c\n}")), Some(IndentStyle::TABS));
    }

    #[test]
    fn spaces_for_tab_wraps_across_multiple_stops() {
        assert_eq!(spaces_for_tab(&w("    "), 6), Some(2));
        assert_eq!(spaces_for_tab(&w("    "), 8), Some(4));
    }

    #[test]
    fn indent_and_outdent_crlf_cr_and_tab_unit_boundaries() {
        // Selection ending at a line start in CRLF excludes the next line.
        let crlf = "a\r\nb\r\nc";
        let e = indent(&w(crlf), 0, 3, &w("  "), false, 8).unwrap();
        assert_eq!(run(crlf, &e), "  a\r\nb\r\nc");
        assert_eq!(e.sel, (0, 5));

        // Selection ending at a line start in CR-only excludes the next line.
        let cr = "a\rb\rc";
        let e = indent(&w(cr), 0, 2, &w("  "), false, 8).unwrap();
        assert_eq!(run(cr, &e), "  a\rb\rc");
        assert_eq!(e.sel, (0, 4));

        // Multi-line CR-only indent preserves CR breaks.
        let e = indent(&w(cr), 0, 5, &w("  "), false, 8).unwrap();
        assert_eq!(run(cr, &e), "  a\r  b\r  c");

        // Selection covering a leading CRLF exercises j == 0 boundary in block().
        let leading = "\r\na";
        assert_eq!(indent(&w(leading), 0, 2, &w("  "), false, 8), None);

        // Outdent with a tab unit strips up to Tab width (here 4) spaces.
        let spaces = "      x\n  y";
        let e = indent(&w(spaces), 0, spaces.len(), &w("\t"), true, 4).unwrap();
        assert_eq!(run(spaces, &e), "  x\ny");
    }

    #[test]
    fn duplicate_uses_current_line_eol_on_mixed_endings() {
        let mixed = "a\nb\r\nc";
        let e = duplicate(&w(mixed), 2, 2); // on "b" whose own break is CRLF
        assert_eq!(run(mixed, &e), "a\nb\r\nb\r\nc");
    }

    #[test]
    fn line_ops_remove_empty_and_blank_lines() {
        let crlf = "a\r\n\r\n   \r\nb\r\n\t\r\n";
        assert_eq!(run(crlf, &remove_empty_lines(&w(crlf), (0, 0)).unwrap()), "a\r\n   \r\nb\r\n\t\r\n");
        assert_eq!(run(crlf, &remove_blank_lines(&w(crlf), (0, 0)).unwrap()), "a\r\nb\r\n");

        let lf = "x\n\ny";
        assert_eq!(run(lf, &remove_empty_lines(&w(lf), (0, 0)).unwrap()), "x\ny");
        assert_eq!(remove_empty_lines(&w(""), (0, 0)), None);
        assert_eq!(remove_blank_lines(&w("a\nb"), (0, 0)), None);
    }

    #[test]
    fn line_ops_remove_duplicates_preserves_order_and_unicode() {
        let s = "beta\r\nalpha\r\nbeta\r\n中文\r\nalpha\r\n中文";
        let e = remove_duplicate_lines(&w(s), (0, 0)).unwrap();
        assert_eq!(run(s, &e), "beta\r\nalpha\r\n中文");
        assert_eq!(remove_duplicate_lines(&w("a\nb\nc"), (0, 0)), None);
        assert_eq!(remove_duplicate_lines(&w(""), (0, 0)), None);
    }

    #[test]
    fn line_ops_sort_asc_and_desc_with_lf_and_crlf() {
        let crlf = "cherry\r\napple\r\nbanana\r\n";
        assert_eq!(run(crlf, &sort_lines(&w(crlf), false, (0, 0)).unwrap()), "apple\r\nbanana\r\ncherry\r\n");
        assert_eq!(run(crlf, &sort_lines(&w(crlf), true, (0, 0)).unwrap()), "cherry\r\nbanana\r\napple\r\n");

        let lf = "b\na\nc";
        assert_eq!(run(lf, &sort_lines(&w(lf), false, (0, 0)).unwrap()), "a\nb\nc");
        assert_eq!(sort_lines(&w("single"), false, (0, 0)), None);
        assert_eq!(sort_lines(&w(""), false, (0, 0)), None);
    }

    #[test]
    fn line_ops_trim_trailing_whitespace_and_convert_eol() {
        let s = "hello   \r\nworld\t \r\nclean";
        let e = trim_trailing_whitespace(&w(s), (0, 0)).unwrap();
        assert_eq!(run(s, &e), "hello\r\nworld\r\nclean");
        assert_eq!(trim_trailing_whitespace(&w("clean\r\nlines"), (0, 0)), None);

        let conv = convert_eol(&w("a\r\nb\rc\n"), &[10], (0, 0)).unwrap();
        assert_eq!(run("a\r\nb\rc\n", &conv), "a\nb\nc\n");
        assert_eq!(convert_eol(&w("a\nb\n"), &[10], (0, 0)), None);
    }

    #[test]
    fn whole_doc_ops_preserve_line_and_column() {
        let crlf = "a\r\nbb\r\nccc";
        let e = convert_eol(&w(crlf), &[10], (4, 4)).unwrap();
        assert_eq!(run(crlf, &e), "a\nbb\nccc");
        assert_eq!(e.sel, (3, 3));
        let lf = "a\nbb\nccc";
        let e = convert_eol(&w(lf), &[13, 10], (3, 3)).unwrap();
        assert_eq!(run(lf, &e), "a\r\nbb\r\nccc");
        assert_eq!(e.sel, (4, 4));
        let e = convert_eol(&w(crlf), &[10], (4, 6)).unwrap();
        assert_eq!(e.sel, (3, 4));
    }

    #[test]
    fn whole_doc_trim_clamps_caret_inside_trimmed_spaces() {
        let t = "hello   \r\nworld\t \r\nclean";
        let e = trim_trailing_whitespace(&w(t), (7, 7)).unwrap();
        assert_eq!(e.sel, (5, 5));
        let e = trim_trailing_whitespace(&w(t), (w(t).len() - 2, w(t).len() - 2)).unwrap();
        assert_eq!(line_col_of(&w("hello\r\nworld\r\nclean"), e.sel.0), (2, 3));
    }

    #[test]
    fn whole_doc_shrink_clamps_to_last_line() {
        let t = "b\na\nb\na";
        let e = remove_duplicate_lines(&w(t), (6, 6)).unwrap();
        assert_eq!(run(t, &e), "b\na");
        assert_eq!(e.sel, (2, 2));
        let t2 = "longline\r\n\r\n\r\n";
        let e = remove_empty_lines(&w(t2), (20, 20)).unwrap();
        assert_eq!(run(t2, &e), "longline\r\n");
        assert_eq!(e.sel, (10, 10));
    }

    #[test]
    fn whole_doc_sort_preserves_logical_line_and_col() {
        let t = "cherry\r\napple\r\nbanana";
        let e = sort_lines(&w(t), false, (10, 10)).unwrap();
        assert_eq!(run(t, &e), "apple\r\nbanana\r\ncherry");
        assert_eq!(line_col_of(&w("apple\r\nbanana\r\ncherry"), e.sel.0), (1, 2));
    }

    #[test]
    fn whole_doc_mapping_never_splits_crlf_or_surrogate() {
        let crlf = w("a\r\nb\r\nc");
        assert_eq!(line_col_of(&crlf, 2), (0, 1));
        let e = convert_eol(&crlf, &[10], (2, 2)).unwrap();
        assert_eq!(e.sel, (1, 1));
        let emoji = w("\u{1F600}x\ny");
        assert_eq!(offset_for_line_col(&emoji, 0, 1), 0);
        assert_eq!(offset_for_line_col(&emoji, 0, 2), 2);
        let t = "\u{1F600}x\r\ny";
        let e = convert_eol(&w(t), &[10], (3, 3)).unwrap();
        assert_eq!(run(t, &e), "\u{1F600}x\ny");
        assert_eq!(e.sel, (3, 3));
    }

    #[test]
    fn smart_word_detection_counting_and_range_matching() {
        let doc = w("foo bar foo_bar foo baz foo");
        assert_eq!(selected_smart_word(&doc, 0, 3), Some(&w("foo")[..]));
        // Partial word or single char is ignored.
        assert_eq!(selected_smart_word(&doc, 0, 2), None);
        assert_eq!(selected_smart_word(&doc, 0, 1), None);
        // Count skips "foo_bar" because '_' is a word char.
        assert_eq!(count_word_occurrences(&doc, &w("foo")), 3);
        let mut hits = Vec::new();
        find_word_occurrences_in_range(&doc, &w("foo"), 0, doc.len(), (0, 3), 64, &mut hits);
        assert_eq!(hits, vec![(16, 19), (24, 27)]);
    }

    fn apply_edit(t: &[u16], e: &Edit) -> Vec<u16> {
        let mut v = t[..e.start].to_vec();
        v.extend_from_slice(&e.with);
        v.extend_from_slice(&t[e.end..]);
        v
    }

    #[test]
    fn save_fixups_trim_keeps_the_caret_line_and_column() {
        let t = w("a  \r\nbb\t \r\nc");
        // Caret after "bb\t " (line 1, col 4): the column clamps to the new end.
        let e = save_fixups(&t, (9, 9), true, false, None).unwrap();
        assert_eq!(apply_edit(&t, &e), w("a\r\nbb\r\nc"));
        assert_eq!(e.sel, (5, 5));
        // Caret after "c" on the last line keeps its column.
        let e = save_fixups(&t, (12, 12), true, false, None).unwrap();
        assert_eq!(e.sel, (8, 8));
        // A selection across lines keeps both ends.
        let e = save_fixups(&t, (1, 12), true, false, None).unwrap();
        assert_eq!(e.sel, (1, 8));
        assert_eq!(save_fixups(&w("clean\nlines"), (0, 0), true, false, None), None);
        assert_eq!(save_fixups(&[], (0, 0), true, true, Some(&[10])), None);
    }

    #[test]
    fn save_fixups_keep_a_markdown_hard_break() {
        let t = w("line one  \nline two \n   \nx\t  \n  \n");
        let md = save_fixups(&t, (0, 0), true, true, None).unwrap();
        assert_eq!(apply_edit(&t, &md), w("line one  \nline two\n\nx\t  \n\n"), "two spaces after text stay; a blank line is trimmed");
        let txt = save_fixups(&t, (0, 0), true, false, None).unwrap();
        assert_eq!(apply_edit(&t, &txt), w("line one\nline two\n\nx\n\n"));
    }

    #[test]
    fn save_fixups_final_newline_and_a_narrow_edit() {
        let e = save_fixups(&w("a"), (1, 1), false, false, Some(&[10])).unwrap();
        assert_eq!((e.start, e.end, e.with.clone(), e.sel), (1, 1, w("\n"), (1, 1)));
        assert_eq!(save_fixups(&w("a\r\n"), (0, 0), false, false, Some(&[13, 10])), None);
        let t = w("a  ");
        let e = save_fixups(&t, (3, 3), true, false, Some(&[13, 10])).unwrap();
        assert_eq!(apply_edit(&t, &e), w("a\r\n"));
        let t = w("keep\nx  \nkeep");
        let e = save_fixups(&t, (0, 0), true, false, None).unwrap();
        assert_eq!((e.start, e.end, e.with.len()), (6, 8, 0), "only the trimmed spaces are replaced");
    }
}
