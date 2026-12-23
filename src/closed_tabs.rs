//! File › Reopen closed tab (Ctrl+Shift+T): the last tabs closed in this
//! window, newest last. Pure: `app` takes a snapshot of a tab before it
//! closes it, and builds the tab again from the snapshot.

use crate::lines::IndentStyle;

/// The stack keeps this many closed tabs. The oldest goes first.
pub const CAP: usize = 10;
/// An Untitled tab keeps its text up to this many bytes (as UTF-8). A
/// larger Untitled tab is not kept.
pub const MAX_UNTITLED_BYTES: usize = 1 << 20;

/// What a closed tab needs to come back as it was.
#[derive(Clone, Debug, PartialEq)]
pub struct ClosedTab {
    /// The file of the tab. None: an Untitled tab, with `text`.
    pub path: Option<String>,
    /// The text of an Untitled tab (UTF-16, as the editor holds it).
    pub text: Option<Vec<u16>>,
    /// The place of the tab in the tab strip.
    pub index: usize,
    /// The selection: start and end, in UTF-16 units. Start = end is a caret.
    pub sel: (usize, usize),
    /// The first visible line.
    pub top_line: i32,
    /// The split pane that showed the tab (0-based), if split view was on.
    pub pane: Option<usize>,
    /// The indent that the user chose for this tab, if any.
    pub indent: Option<IndentStyle>,
    /// The zoom, bookmarks, Follow tail and Markdown preview.
    pub view: crate::session::TabState,
}

/// The UTF-8 length of UTF-16 text, without a copy.
pub fn utf8_len(text: &[u16]) -> usize {
    char::decode_utf16(text.iter().copied())
        .map(|c| c.map_or(3, char::len_utf8))
        .sum()
}

/// Whether a tab that closes goes on the stack. A tab closed because the
/// window closes does not (the session restore brings those back). An
/// Untitled tab goes on only with text, and only up to MAX_UNTITLED_BYTES.
pub fn should_keep(path: Option<&str>, text: &[u16], window_closing: bool) -> bool {
    if window_closing {
        return false;
    }
    match path {
        Some(p) => !p.is_empty(),
        None => !text.is_empty() && text.len() <= MAX_UNTITLED_BYTES && utf8_len(text) <= MAX_UNTITLED_BYTES,
    }
}

#[derive(Default, Debug)]
pub struct ClosedTabs {
    items: Vec<ClosedTab>,
}

/// Why the newest entry cannot come back.
#[derive(Debug, PartialEq)]
pub enum Reopen {
    Tab(ClosedTab),
    /// Its file is gone from disk. The entry left the stack.
    Gone(String),
    Empty,
}

impl ClosedTabs {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Put a closed tab on the stack. The oldest entry goes when the stack is full.
    pub fn push(&mut self, t: ClosedTab) {
        if self.items.len() == CAP {
            self.items.remove(0);
        }
        self.items.push(t);
    }

    /// Take the newest entry. `exists` says if a file is still on disk:
    /// an entry whose file is gone leaves the stack as `Gone`.
    pub fn pop(&mut self, exists: impl Fn(&str) -> bool) -> Reopen {
        let Some(t) = self.items.pop() else { return Reopen::Empty };
        match &t.path {
            Some(p) if !exists(p) => Reopen::Gone(p.clone()),
            _ => Reopen::Tab(t),
        }
    }
}

/// The new index of tab `t` after the tab at `from` moved to `to`.
pub fn index_after_move(t: usize, from: usize, to: usize) -> usize {
    if t == from {
        to
    } else if from < to && t > from && t <= to {
        t - 1
    } else if to < from && t >= to && t < from {
        t + 1
    } else {
        t
    }
}

/// Put tab `opened` back in split pane `slot` of `panes`: a new pane at
/// that place, or at the end when there are fewer panes. With `max` panes
/// already, it takes the place of the tab in that pane. Returns the panes and
/// the pane that shows `opened`.
pub fn reinsert_pane(mut panes: Vec<usize>, opened: usize, slot: usize, max: usize) -> (Vec<usize>, usize) {
    panes.retain(|&t| t != opened);
    let at = slot.min(panes.len());
    if panes.len() < max {
        panes.insert(at, opened);
        (panes, at)
    } else {
        let at = at.min(panes.len() - 1);
        panes[at] = opened;
        (panes, at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(p: &str, index: usize) -> ClosedTab {
        ClosedTab { path: Some(p.into()), text: None, index, sel: (0, 0), top_line: 0, pane: None, indent: None, view: Default::default() }
    }

    #[test]
    fn the_stack_keeps_the_last_ten_and_drops_the_oldest() {
        let mut s = ClosedTabs::default();
        for i in 0..12 {
            s.push(file(&format!("f{i}"), i));
        }
        assert_eq!(s.len(), CAP);
        let mut got = Vec::new();
        while let Reopen::Tab(t) = s.pop(|_| true) {
            got.push(t.path.unwrap());
        }
        let want: Vec<String> = (2..12).rev().map(|i| format!("f{i}")).collect();
        assert_eq!(got, want, "newest first, f0 and f1 dropped");
        assert_eq!(s.pop(|_| true), Reopen::Empty);
    }

    #[test]
    fn a_gone_file_leaves_the_stack_and_the_next_entry_stays() {
        let mut s = ClosedTabs::default();
        s.push(file("a.txt", 0));
        s.push(file("gone.txt", 1));
        assert_eq!(s.pop(|p| p != "gone.txt"), Reopen::Gone("gone.txt".into()));
        assert_eq!(s.len(), 1);
        match s.pop(|p| p != "gone.txt") {
            Reopen::Tab(t) => assert_eq!(t.path.as_deref(), Some("a.txt")),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn untitled_text_is_kept_up_to_one_megabyte() {
        let small: Vec<u16> = "scratch".encode_utf16().collect();
        assert!(should_keep(None, &small, false));
        assert!(!should_keep(None, &[], false), "an empty Untitled tab is not kept");
        let exact: Vec<u16> = vec![b'a' as u16; MAX_UNTITLED_BYTES];
        assert!(should_keep(None, &exact, false));
        let big: Vec<u16> = vec![b'a' as u16; MAX_UNTITLED_BYTES + 1];
        assert!(!should_keep(None, &big, false));
        // 3 bytes each in UTF-8: the cap counts bytes, not characters.
        let cjk: Vec<u16> = vec![0x4E2D; MAX_UNTITLED_BYTES / 3 + 1];
        assert!(!should_keep(None, &cjk, false));
        assert_eq!(utf8_len(&"a\u{4E2D}\u{1F600}".encode_utf16().collect::<Vec<_>>()), 1 + 3 + 4);
    }

    #[test]
    fn a_tab_closed_by_closing_the_window_is_not_kept() {
        assert!(should_keep(Some("C:\\a.txt"), &[], false));
        assert!(!should_keep(Some("C:\\a.txt"), &[], true));
        let t: Vec<u16> = "x".encode_utf16().collect();
        assert!(!should_keep(None, &t, true));
    }

    #[test]
    fn moving_a_tab_shifts_the_tabs_between() {
        // [a b c d], move 3 (d) to 1: [a d b c].
        assert_eq!((0..4).map(|t| index_after_move(t, 3, 1)).collect::<Vec<_>>(), vec![0, 2, 3, 1]);
        // move 0 to 2: [b c a d].
        assert_eq!((0..4).map(|t| index_after_move(t, 0, 2)).collect::<Vec<_>>(), vec![2, 0, 1, 3]);
        assert_eq!(index_after_move(2, 2, 2), 2);
    }

    #[test]
    fn a_reopened_tab_goes_back_to_its_pane() {
        assert_eq!(reinsert_pane(vec![0, 2], 1, 1, 4), (vec![0, 1, 2], 1));
        assert_eq!(reinsert_pane(vec![0, 2], 5, 9, 4), (vec![0, 2, 5], 2), "past the end: the last pane");
        assert_eq!(reinsert_pane(vec![0, 1, 2, 3], 4, 1, 4), (vec![0, 4, 2, 3], 1), "full: takes the place");
        assert_eq!(reinsert_pane(vec![0, 4, 2], 4, 0, 4), (vec![4, 0, 2], 0), "never two panes for one tab");
    }
}
