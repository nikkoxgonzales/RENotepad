//! Per-tab line bookmarks (Ctrl+F2 / F2 / Shift+F2) and Undo-safe log filtering
//! (delete bookmarked lines / remove unbookmarked lines).

use crate::lines::Edit;
use std::collections::BTreeSet;

/// Per-tab set of 0-based bookmarked file line indices.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bookmarks {
    lines: BTreeSet<usize>,
}

impl Bookmarks {
    /// Toggle a bookmark on `line` (0-based). Returns `true` if now bookmarked.
    pub fn toggle(&mut self, line: usize) -> bool {
        if self.lines.contains(&line) {
            self.lines.remove(&line);
            false
        } else {
            self.lines.insert(line);
            true
        }
    }

    pub fn contains(&self, line: usize) -> bool {
        self.lines.contains(&line)
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn clear(&mut self) {
        self.lines.clear();
    }

    pub fn set_range(&mut self, count: usize) {
        self.lines.clear();
        for i in 0..count {
            self.lines.insert(i);
        }
    }

    /// The bookmarks after log filtering: every kept line is bookmarked when
    /// unbookmarked lines were removed, and none are when bookmarked lines
    /// were deleted. Kept-count is the line count after the filter.
    pub fn after_filter(keep_bookmarked: bool, kept_count: usize) -> Bookmarks {
        let mut bm = Bookmarks::default();
        if keep_bookmarked {
            bm.set_range(kept_count);
        }
        bm
    }

    /// The bookmarked lines, ascending. Undo/redo of a log filter carry
    /// these instead of a Bookmarks value, so undo::Change stays free of it.
    pub fn line_numbers(&self) -> Vec<usize> {
        self.lines.iter().copied().collect()
    }

    pub fn from_line_numbers(lines: &[usize]) -> Bookmarks {
        Bookmarks { lines: lines.iter().copied().collect() }
    }

    /// Return the next bookmarked line strictly after `current`, wrapping to the first.
    pub fn next(&self, current: usize) -> Option<usize> {
        if self.lines.is_empty() {
            return None;
        }
        self.lines
            .range((current.saturating_add(1))..)
            .next()
            .copied()
            .or_else(|| self.lines.iter().next().copied())
    }

    /// Return the previous bookmarked line strictly before `current`, wrapping to the last.
    pub fn prev(&self, current: usize) -> Option<usize> {
        if self.lines.is_empty() {
            return None;
        }
        self.lines
            .range(..current)
            .next_back()
            .copied()
            .or_else(|| self.lines.iter().next_back().copied())
    }

    /// Move the bookmarks for one captured edit: at `pos` of `before` the text `removed`
    /// became `inserted`. A bookmark follows its row: a row that is in the text before
    /// and after keeps it, and a row that goes takes only its own.
    ///
    /// The edit comes from a diff, so it can start in the middle of a row, or between a CR
    /// and its LF. The rows that it touches are compared as whole rows for that reason.
    /// With no bookmarks, or no line break in the edit, this returns before the
    /// O(prefix) newline scan, so a keystroke in a large file costs nothing here.
    pub fn adjust_for_edit_at(&mut self, before: &[u16], pos: usize, removed: &[u16], inserted: &[u16]) {
        let brk = |c: &u16| matches!(c, 10 | 13);
        let end = pos + removed.len();
        let after_cr = pos > 0 && before.get(pos - 1) == Some(&13);
        // Text that comes in or goes between a CR and a LF makes or takes a break.
        let in_break = after_cr && before.get(end) == Some(&10);
        if self.is_empty() || !(in_break || removed.iter().chain(inserted).any(brk)) {
            return;
        }
        // The whole rows around the edit, with their line breaks.
        let from = before[..pos - usize::from(after_cr)].iter().rposition(brk).map_or(0, |k| k + 1);
        let to = match before[end..].iter().position(brk).map(|k| end + k) {
            Some(k) if before[k] == 13 && before.get(k + 1) == Some(&10) => k + 2,
            Some(k) => k + 1,
            None => before.len(),
        };
        let new_block = [&before[from..pos], inserted, &before[end..to]].concat();
        let rows = |block: &'_ [u16]| -> Vec<Vec<u16>> {
            let mut v: Vec<Vec<u16>> = split_line_spans(block).into_iter().map(|(s, e, _)| block[s..e].to_vec()).collect();
            if to == before.len() && block.last().is_some_and(brk) {
                v.push(Vec::new()); // the row after the last line break of the text
            }
            v
        };
        let (old, new) = (rows(&before[from..to]), rows(&new_block));
        let first = count_newlines(&before[..from]);
        let at_row_start = pos == 0 || brk(&before[pos - 1]);
        let map = row_map(&old, &new, inserted.is_empty() && at_row_start, inserted.is_empty());
        self.lines = self
            .lines
            .iter()
            .filter_map(|&ln| match ln.checked_sub(first) {
                None => Some(ln),
                Some(i) if i < old.len() => map[i].map(|k| first + k),
                Some(_) => Some(ln + new.len() - old.len()),
            })
            .collect();
    }

    /// Drop any bookmarks past `line_count - 1`.
    #[cfg(test)]
    pub fn clamp(&mut self, line_count: usize) {
        let max_valid = line_count.max(1);
        self.lines.retain(|&ln| ln < max_valid);
    }
}

/// The new place of each old row, or None when it is gone. Equal rows at both ends
/// stay together. Between them: the same number of rows stays in order (sort, trim,
/// line breaks, Replace all), and rows that only went or only came keep the others.
/// `last`: the text from the start of a row on went, so what is left of the joined
/// rows is the last one. `joined`: text only went.
fn row_map(old: &[Vec<u16>], new: &[Vec<u16>], last: bool, joined: bool) -> Vec<Option<usize>> {
    let min = old.len().min(new.len());
    let pre = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let suf = old.iter().rev().zip(new.iter().rev()).take(min - pre).take_while(|(a, b)| a == b).count();
    let (o, n) = (&old[pre..old.len() - suf], &new[pre..new.len() - suf]);
    let mid: Vec<Option<usize>> = if o.len() == n.len() {
        (0..o.len()).map(Some).collect()
    } else if n.is_empty() {
        vec![None; o.len()]
    } else if let Some(kept) = places(n, o) {
        let mut mid = vec![None; o.len()];
        for (k, i) in kept.into_iter().enumerate() {
            mid[i] = Some(k);
        }
        mid
    } else if let Some(kept) = places(o, n) {
        kept.into_iter().map(Some).collect()
    } else if joined {
        let stays = if last { o.len() - 1 } else { 0 };
        (0..o.len()).map(|i| (i == stays).then_some(0)).collect()
    } else {
        (0..o.len()).map(|i| Some(i.min(n.len() - 1))).collect()
    };
    let head = (0..pre).map(Some);
    let tail = (0..suf).map(|k| Some(new.len() - suf + k));
    head.chain(mid.into_iter().map(|m| m.map(|k| pre + k))).chain(tail).collect()
}

/// Where each row of `few` is in `many`, in order. None: one of them is not there.
fn places(few: &[Vec<u16>], many: &[Vec<u16>]) -> Option<Vec<usize>> {
    let mut at = 0;
    few.iter()
        .map(|r| {
            let k = at + many.get(at..)?.iter().position(|m| m == r)?;
            at = k + 1;
            Some(k)
        })
        .collect()
}

/// Count logical line breaks (CRLF, LF, or CR) in a UTF-16 slice.
pub fn count_newlines(slice: &[u16]) -> usize {
    let mut count = 0usize;
    let mut i = 0usize;
    while i < slice.len() {
        match slice[i] {
            13 => {
                count += 1;
                if slice.get(i + 1) == Some(&10) {
                    i += 2;
                } else {
                    i += 1;
                }
            }
            10 => {
                count += 1;
                i += 1;
            }
            _ => i += 1,
        }
    }
    count
}

/// Return `(0-based line index, at_line_start)` for UTF-16 offset `pos` in `text`.
pub fn line_and_col_at(text: &[u16], pos: usize) -> (usize, bool) {
    let p = pos.min(text.len());
    let line = count_newlines(&text[..p]);
    let at_start = p == 0 || matches!(text[p - 1], 10 | 13);
    (line, at_start)
}

/// Split UTF-16 `text` into logical lines `(content_start, content_end, full_end)`
/// where `full_end` includes the trailing CRLF/LF/CR if present.
fn split_line_spans(text: &[u16]) -> Vec<(usize, usize, usize)> {
    let mut spans = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < text.len() {
        if text[i] == 13 {
            let full_end = if text.get(i + 1) == Some(&10) { i + 2 } else { i + 1 };
            spans.push((start, i, full_end));
            i = full_end;
            start = i;
        } else if text[i] == 10 {
            let full_end = i + 1;
            spans.push((start, i, full_end));
            i = full_end;
            start = i;
        } else {
            i += 1;
        }
    }
    // Always include trailing content (or final empty line if text is empty or ended with EOL).
    if start < text.len() || spans.is_empty() {
        spans.push((start, text.len(), text.len()));
    }
    spans
}

/// Build an Undo-safe `lines::Edit` that either deletes bookmarked lines
/// (`keep_bookmarked = false`) or removes unbookmarked lines (`keep_bookmarked = true`).
/// Returns `None` when no lines would change.
pub fn filter_lines(text: &[u16], bookmarks: &Bookmarks, keep_bookmarked: bool) -> Option<(Edit, usize)> {
    if bookmarks.is_empty() {
        return None;
    }
    let spans = split_line_spans(text);
    let had_trailing_eol = text.last().is_some_and(|&c| c == 10 || c == 13);

    let mut kept: Vec<(usize, usize, usize)> = Vec::with_capacity(spans.len());
    for (idx, span) in spans.iter().copied().enumerate() {
        let is_bm = bookmarks.contains(idx);
        if is_bm == keep_bookmarked {
            kept.push(span);
        }
    }
    if kept.len() == spans.len() {
        return None;
    }

    let mut out = Vec::with_capacity(text.len());
    let last_idx = kept.len().saturating_sub(1);
    for (k, &(s, content_end, full_end)) in kept.iter().enumerate() {
        if k == last_idx && !had_trailing_eol {
            out.extend_from_slice(&text[s..content_end]);
        } else {
            out.extend_from_slice(&text[s..full_end]);
        }
    }
    let kept_count = kept.len();
    Some((
        Edit {
            start: 0,
            end: text.len(),
            with: out,
            sel: (0, 0),
        },
        kept_count,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u16s(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn from_u16s(v: &[u16]) -> String {
        String::from_utf16_lossy(v)
    }

    #[test]
    fn toggle_and_wrap_navigation() {
        let mut bm = Bookmarks::default();
        assert!(bm.is_empty());
        assert_eq!(bm.next(0), None);
        assert_eq!(bm.prev(0), None);

        assert!(bm.toggle(2));
        assert!(bm.toggle(7));
        assert!(bm.toggle(12));
        assert_eq!(bm.len(), 3);

        assert_eq!(bm.next(0), Some(2));
        assert_eq!(bm.next(2), Some(7));
        assert_eq!(bm.next(7), Some(12));
        assert_eq!(bm.next(12), Some(2)); // wrap forward

        assert_eq!(bm.prev(15), Some(12));
        assert_eq!(bm.prev(12), Some(7));
        assert_eq!(bm.prev(7), Some(2));
        assert_eq!(bm.prev(2), Some(12)); // wrap backward

        assert!(!bm.toggle(7));
        assert!(!bm.contains(7));
        assert_eq!(bm.next(2), Some(12));

        bm.clear();
        assert!(bm.is_empty());
    }

    /// The bookmarks on `marks` after `old` became `new`, by the diff that the app uses.
    fn moved(old: &str, new: &str, marks: &[usize]) -> Vec<usize> {
        let (old, new) = (u16s(old), u16s(new));
        let mut bm = Bookmarks::from_line_numbers(marks);
        if let Some(d) = crate::undo::diff(&old, &new) {
            bm.adjust_for_edit_at(&old, d.pos, &d.removed, &d.inserted);
        }
        bm.line_numbers()
    }

    #[test]
    fn rows_that_come_in_or_go_shift_the_rest() {
        assert_eq!(moved("a\nb\nc\nd", "a\nx\ny\nb\nc\nd", &[0, 1, 3]), [0, 3, 5]);
        // Enter in the middle of a row: the bookmark stays on its first part.
        assert_eq!(moved("a\nbcd\ne", "a\nb\ncd\ne", &[1, 2]), [1, 3]);
        assert_eq!(moved("a\nb\nc\nd", "a\nd", &[0, 1, 2, 3]), [0, 1]);
        // Joined rows: the bookmark of the first one stays.
        assert_eq!(moved("a\nb\nc", "ab\nc", &[0, 1, 2]), [0, 1]);
        assert_eq!(moved("ab\nc", "a\nb\nc", &[0, 1]), [0, 2]);
        let mut bm = Bookmarks::from_line_numbers(&[4, 8]);
        bm.clamp(6);
        assert_eq!(bm.line_numbers(), [4]);
    }

    #[test]
    fn delete_bookmarked_and_remove_unbookmarked_lines() {
        let doc = u16s("INFO a\r\nERROR b\r\nINFO c\r\nERROR d\r\nINFO e");
        let mut bm = Bookmarks::default();
        bm.toggle(1); // ERROR b
        bm.toggle(3); // ERROR d

        let (ed_del, kept_del) = filter_lines(&doc, &bm, false).unwrap();
        assert_eq!(kept_del, 3);
        assert_eq!(from_u16s(&ed_del.with), "INFO a\r\nINFO c\r\nINFO e");

        let (ed_keep, kept_keep) = filter_lines(&doc, &bm, true).unwrap();
        assert_eq!(kept_keep, 2);
        assert_eq!(from_u16s(&ed_keep.with), "ERROR b\r\nERROR d");
    }

    #[test]
    fn filter_preserves_trailing_eol_when_present() {
        let doc = u16s("line1\nline2\nline3\n");
        let mut bm = Bookmarks::default();
        bm.toggle(1);

        let (ed_keep, _) = filter_lines(&doc, &bm, true).unwrap();
        assert_eq!(from_u16s(&ed_keep.with), "line2\n");

        let (ed_del, _) = filter_lines(&doc, &bm, false).unwrap();
        assert_eq!(from_u16s(&ed_del.with), "line1\nline3\n");
    }

    #[test]
    fn count_newlines_and_line_col_handle_crlf_lf_cr() {
        let t = u16s("a\r\nb\nc\rd");
        assert_eq!(count_newlines(&t), 3);
        assert_eq!(line_and_col_at(&t, 0), (0, true));
        assert_eq!(line_and_col_at(&t, 1), (0, false));
        assert_eq!(line_and_col_at(&t, 3), (1, true));
        assert_eq!(line_and_col_at(&t, 5), (2, true));
        assert_eq!(line_and_col_at(&t, 7), (3, true));
    }

    #[test]
    fn eol_conversion_and_equal_count_replace_preserve_bookmarks() {
        assert_eq!(moved("a\r\nb\r\nc\r\nd\r\ne", "a\nb\nc\nd\ne", &[0, 1, 3]), [0, 1, 3]);
        assert_eq!(moved("a\nb\nc\nd", "a\nxx\nyy\nd", &[1, 2, 3]), [1, 2, 3]);
    }

    #[test]
    fn unequal_replace_clamps_interior_bookmarks_and_shifts_the_rest() {
        assert_eq!(moved("a\nb\nc\nd\ne\nf", "a\nX\nY\ne\nf", &[1, 2, 3, 5]), [1, 2, 4]);
        // A command that takes rows out keeps the bookmarks of the rows that stay.
        assert_eq!(moved("a\n\nb\n\nc\n", "a\nb\nc\n", &[0, 1, 2, 4]), [0, 1, 2]);
    }

    #[test]
    fn adjust_for_edit_at_skips_empty_and_adjusts_non_empty() {
        let text = u16s("a\nb\nc\nd\ne");
        // Empty: deleting line 1 leaves nothing to adjust.
        let mut bm = Bookmarks::default();
        bm.adjust_for_edit_at(&text, 2, &u16s("b\n"), &[]);
        assert!(bm.is_empty());

        // Non-empty: the bookmark on line 3 shifts to line 2.
        bm.toggle(3);
        bm.adjust_for_edit_at(&text, 2, &u16s("b\n"), &[]);
        assert!(bm.contains(2) && !bm.contains(3));

        // Typing a plain character (no line break either side) leaves it put.
        bm.adjust_for_edit_at(&text, 4, &u16s("c"), &u16s("x"));
        assert!(bm.contains(2));
    }

    #[test]
    fn after_filter_sets_the_post_filter_bookmarks() {
        let keep = Bookmarks::after_filter(true, 3);
        assert_eq!(keep.len(), 3);
        assert!(keep.contains(0) && keep.contains(2));
        assert!(Bookmarks::after_filter(false, 3).is_empty());
    }
}
