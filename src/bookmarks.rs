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

    /// Shift or drop bookmarks when an edit at `start_line` removes `removed_lines`
    /// line breaks and inserts `inserted_lines` line breaks.
    pub fn adjust_for_edit(
        &mut self,
        start_line: usize,
        at_line_start: bool,
        removed_lines: usize,
        inserted_lines: usize,
    ) {
        if self.lines.is_empty() || (removed_lines == 0 && inserted_lines == 0) {
            return;
        }
        let delta = inserted_lines as isize - removed_lines as isize;
        let mut updated = BTreeSet::new();
        for &ln in &self.lines {
            if ln < start_line {
                updated.insert(ln);
            } else if removed_lines == 0 {
                // Pure line insertion
                if ln > start_line || (ln == start_line && at_line_start) {
                    updated.insert(ln.saturating_add(inserted_lines));
                } else {
                    updated.insert(ln);
                }
            } else {
                // Line breaks were removed spanning start_line..=(start_line + removed_lines).
                // The removed text touched lines start_line..=end_removed.
                let end_removed = start_line.saturating_add(removed_lines);
                if ln > end_removed {
                    let shifted = (ln as isize + delta).max(0) as usize;
                    updated.insert(shifted);
                } else if inserted_lines == 0 {
                    // Pure deletion: the touched lines merged into start_line.
                    // Only a bookmark on that surviving line (not deleted from
                    // its column 0) stays; the rest were on deleted lines.
                    if ln == start_line && !at_line_start {
                        updated.insert(ln);
                    }
                } else {
                    // Replacement: map each touched line onto the inserted
                    // span, clamped. An equal line count (EOL conversion,
                    // Sort lines, multiline Replace All) keeps every
                    // bookmark on its own line; a shorter replacement lands
                    // interior bookmarks on its last line instead of
                    // dropping them.
                    let offset = (ln - start_line).min(inserted_lines);
                    updated.insert(start_line.saturating_add(offset));
                }
            }
        }
        self.lines = updated;
    }

    /// Adjust for one captured edit: `text_before` is the text before the
    /// edit, `pos` the offset the edit starts at. With no bookmarks this
    /// returns before the O(prefix) newline scan, so a keystroke near the
    /// end of a large file costs nothing here.
    pub fn adjust_for_edit_at(&mut self, text_before: &[u16], pos: usize, removed: &[u16], inserted: &[u16]) {
        if self.is_empty() {
            return;
        }
        let (start_line, at_start) = line_and_col_at(text_before, pos);
        let removed_lines = count_newlines(removed);
        let inserted_lines = count_newlines(inserted);
        if removed_lines != 0 || inserted_lines != 0 {
            self.adjust_for_edit(start_line, at_start, removed_lines, inserted_lines);
        }
    }

    /// Drop any bookmarks past `line_count - 1`.
    #[cfg(test)]
    pub fn clamp(&mut self, line_count: usize) {
        let max_valid = line_count.max(1);
        self.lines.retain(|&ln| ln < max_valid);
    }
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

    #[test]
    fn adjust_shifts_on_insert_and_delete() {
        let mut bm = Bookmarks::default();
        bm.toggle(2);
        bm.toggle(5);
        bm.toggle(8);

        // Insert 2 lines at start of line 2 -> all >= 2 shift down by 2
        bm.adjust_for_edit(2, true, 0, 2);
        assert!(bm.contains(4));
        assert!(bm.contains(7));
        assert!(bm.contains(10));
        assert!(!bm.contains(2));

        // Split inside line 4 (at_line_start = false) -> line 4 stays, 7 & 10 shift to 8 & 11
        bm.adjust_for_edit(4, false, 0, 1);
        assert!(bm.contains(4));
        assert!(bm.contains(8));
        assert!(bm.contains(11));

        // Delete 3 lines starting at line 6 (removes line 8, shifts 11 -> 8)
        bm.adjust_for_edit(6, true, 3, 0);
        assert!(bm.contains(4));
        assert!(!bm.contains(7));
        assert!(bm.contains(8));
        assert_eq!(bm.len(), 2);

        bm.clamp(6);
        assert!(bm.contains(4));
        assert!(!bm.contains(8));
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
        // CRLF -> LF over the whole document: same line count, so every
        // bookmark stays on its line, including line 0.
        let removed = count_newlines(&u16s("a\r\nb\r\nc\r\nd\r\ne"));
        let inserted = count_newlines(&u16s("a\nb\nc\nd\ne"));
        assert_eq!(removed, inserted);
        let mut bm = Bookmarks::default();
        bm.toggle(0);
        bm.toggle(1);
        bm.toggle(3);
        bm.adjust_for_edit(0, false, removed, inserted);
        assert!(bm.contains(0));
        assert!(bm.contains(1));
        assert!(bm.contains(3));
        assert_eq!(bm.len(), 3);

        // Equal-count replacement in the middle (Sort lines, Replace All).
        let mut bm = Bookmarks::default();
        bm.toggle(1);
        bm.toggle(2);
        bm.toggle(5);
        bm.adjust_for_edit(1, true, 2, 2);
        assert!(bm.contains(1));
        assert!(bm.contains(2));
        assert!(bm.contains(5));
        assert_eq!(bm.len(), 3);
    }

    #[test]
    fn unequal_replace_clamps_interior_bookmarks_and_shifts_the_rest() {
        // Lines 1..=3 replaced by 2 lines (1 line break): interior
        // bookmarks land on the inserted span, line 5 shifts up by one.
        let mut bm = Bookmarks::default();
        bm.toggle(1);
        bm.toggle(2);
        bm.toggle(3);
        bm.toggle(5);
        bm.adjust_for_edit(1, true, 2, 1);
        assert!(bm.contains(1));
        assert!(bm.contains(2));
        assert!(bm.contains(4));
        assert_eq!(bm.len(), 3);

        // Pure deletion still drops bookmarks on deleted lines: lines 1
        // and 2 go, and the bookmark on line 4 shifts to line 2.
        let mut bm = Bookmarks::default();
        bm.toggle(1);
        bm.toggle(2);
        bm.toggle(4);
        bm.adjust_for_edit(1, true, 2, 0);
        assert_eq!(bm.len(), 1);
        assert!(bm.contains(2));
        assert!(!bm.contains(1));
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
