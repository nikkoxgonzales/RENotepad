//! The proofs. "Full" and "bounded", with the bound, are in README.md: keep both the same.

use crate::split::{PaneRect, SplitLayout, SplitMode, SplitState, MAX_PANES, MAX_RATIO, MIN_RATIO};
use crate::{arrows, bookmarks, closed_tabs, json, lines, split, undo, whitespace};

/// Any length from 0 to N.
fn len<const N: usize>() -> usize {
    let n: usize = kani::any();
    kani::assume(n <= N);
    n
}

fn between(lo: i32, hi: i32) -> i32 {
    let v: i32 = kani::any();
    kani::assume(lo <= v && v <= hi);
    v
}

/// `p` is not inside a surrogate pair or a CR LF.
fn whole(t: &[u16], p: usize) -> bool {
    p == 0 || p >= t.len() || !((t[p - 1] == 13 && t[p] == 10) || ((0xD800..0xDC00).contains(&t[p - 1]) && (0xDC00..0xE000).contains(&t[p])))
}

fn is_break(c: u16) -> bool {
    c == 10 || c == 13
}

// ---------------------------------------------------------------- full

#[kani::proof]
fn a_moved_tab_goes_back_to_its_place() {
    let (t, from, to): (usize, usize, usize) = (kani::any(), kani::any(), kani::any());
    let there = closed_tabs::index_after_move(t, from, to);
    assert!(closed_tabs::index_after_move(there, to, from) == t);
}

#[kani::proof]
fn a_move_keeps_each_tab_in_the_strip_and_apart() {
    let (a, b, from, to, tabs): (usize, usize, usize, usize, usize) = (kani::any(), kani::any(), kani::any(), kani::any(), kani::any());
    kani::assume(a < tabs && b < tabs && from < tabs && to < tabs && a != b);
    let (x, y) = (closed_tabs::index_after_move(a, from, to), closed_tabs::index_after_move(b, from, to));
    assert!(x < tabs && y < tabs && x != y);
}

#[kani::proof]
fn a_ratio_is_always_between_its_limits() {
    let r = SplitState::clamp_ratio(kani::any());
    assert!((MIN_RATIO..=MAX_RATIO).contains(&r));
}

/// Window sizes: positions and sizes up to 65,535 px.
#[kani::proof]
fn two_panes_and_the_splitter_fill_the_width() {
    let s = SplitState { mode: SplitMode::MarkdownLive, ratio: kani::any(), ..SplitState::default() };
    let (left, width) = (between(-65_535, 65_535), between(0, 65_535));
    let (bar, least) = (between(-1, 65_535), between(-1, 65_535));
    let (sw, min) = (bar.max(1), least.max(1));
    match s.compute_layout(left, width, bar, least) {
        Some(g) => {
            assert!(g.left.0 == left && g.left.1 >= min && g.right.1 >= min && g.splitter.1 == sw);
            assert!(g.splitter.0 == g.left.0 + g.left.1);
            assert!(g.right.0 == g.splitter.0 + g.splitter.1);
            assert!(g.right.0 + g.right.1 == left + width);
        }
        None => assert!(width < 2 * min + sw),
    }
}

fn inside(a: &PaneRect, b: &PaneRect) -> bool {
    a.left >= b.left && a.top >= b.top && a.right <= b.right && a.bottom <= b.bottom && a.left <= a.right && a.top <= a.bottom
}

/// Window sizes: positions and sizes up to 65,535 px.
#[kani::proof]
fn the_parts_of_a_pane_stay_in_it() {
    let (left, top) = (between(-65_535, 65_535), between(-65_535, 65_535));
    let pane = PaneRect::new(left, top, left + between(0, 65_535), top + between(0, 65_535));
    let p = split::pane_chrome(pane, between(-65_535, 65_535), between(-65_535, 65_535), between(-65_535, 65_535));
    assert!(inside(&p.header, &pane) && inside(&p.content, &pane) && inside(&p.close, &p.header));
    assert!(p.header.bottom <= p.content.top);
}

// ---------------------------------------------------------------- bounded

const TABS: usize = 6;

/// No tab is in two panes, and each one is a living tab.
fn living(panes: &[usize], tabs: usize) -> bool {
    let mut k = 0;
    while k < panes.len() {
        let mut j = 0;
        while j < k {
            if panes[j] == panes[k] {
                return false;
            }
            j += 1;
        }
        if panes[k] >= tabs {
            return false;
        }
        k += 1;
    }
    panes.len() <= MAX_PANES
}

/// Any list of up to 4 panes, 1 to 6 tabs.
#[kani::proof]
#[kani::unwind(8)]
fn a_tab_put_in_a_pane_is_there_one_time() {
    let start: [usize; MAX_PANES] = kani::any();
    let n = len::<MAX_PANES>();
    let (tabs, opened) = (len::<TABS>(), len::<TABS>());
    kani::assume(opened < tabs);
    let (panes, at) = split::place_in_pane(start[..n].to_vec(), opened, kani::any(), tabs, kani::any());
    assert!(living(&panes, tabs));
    assert!(at < panes.len() && panes[at] == opened);
}

/// Any 2 to 4 panes, 2 to 6 tabs, any tab closes, any tab is next.
#[kani::proof]
#[kani::unwind(8)]
fn a_closed_tab_leaves_living_panes() {
    let start: [usize; MAX_PANES] = kani::any();
    let (n, tabs, gone, next, active) = (len::<MAX_PANES>(), len::<TABS>(), len::<TABS>(), len::<TABS>(), len::<MAX_PANES>());
    kani::assume(n >= 2 && active < n && gone < tabs && next < tabs - 1 && living(&start[..n], tabs));
    let mode = SplitMode::Multi { layout: SplitLayout::Columns, panes: start[..n].to_vec(), active_pane: active };
    let mut s = SplitState { mode, ..SplitState::default() };
    s.on_tab_closed(gone, tabs - 1, next);
    s.on_active_tab_changed(start[active], next, tabs - 1);
    if s.is_multi() {
        assert!(s.panes().len() >= 2 && living(s.panes(), tabs - 1));
        assert!(s.panes()[s.active_pane()] == next);
    }
}

/// Up to 6 units, a Tab width of 0 to 16.
#[kani::proof]
#[kani::unwind(8)]
fn a_tab_always_moves_to_the_next_stop() {
    let t: [u16; 6] = kani::any();
    let (n, tab) = (len::<5>(), len::<16>());
    let (before, after) = (lines::display_col(&t[..n], tab), lines::display_col(&t[..n + 1], tab));
    let stop = tab.max(1);
    if t[n] == 9 {
        assert!(after > before && after - before <= stop && after % stop == 0);
    } else {
        assert!(after == before + 1);
    }
}

/// Up to 5 units, any caret between whole characters, any stop.
#[kani::proof]
#[kani::unwind(7)]
fn word_delete_takes_whole_characters_of_one_line() {
    let t: [u16; 5] = kani::any();
    let n = len::<5>();
    let (t, caret, forward): (&[u16], usize, bool) = (&t[..n], len::<5>(), kani::any());
    kani::assume(caret <= n && whole(t, caret));
    match lines::word_range(t, caret, kani::any(), forward) {
        Some((a, b)) => {
            assert!(a < b && b <= n && whole(t, a) && whole(t, b));
            assert!(if forward { a == caret } else { b == caret });
            // One line break alone, or no break at all.
            let one = b - a == 1 || (b - a == 2 && t[a] == 13 && t[a + 1] == 10);
            let mut k = a;
            while k < b {
                assert!(one || !is_break(t[k]));
                k += 1;
            }
        }
        None => assert!(if forward { caret == n } else { caret == 0 }),
    }
}

/// Two texts of up to 4 units each.
#[kani::proof]
#[kani::unwind(12)]
fn a_change_gives_the_new_text_and_goes_back() {
    let (old, new): ([u16; 4], [u16; 4]) = (kani::any(), kani::any());
    let (old, new) = (&old[..len::<4>()], &new[..len::<4>()]);
    match undo::diff(old, new) {
        None => assert!(old == new),
        Some(c) => {
            let mut text = old.to_vec();
            undo::apply(&mut text, &c);
            assert!(text == new);
            let back = undo::Change { pos: c.pos, removed: c.inserted, inserted: c.removed, bm_before: None, bm_after: None, sel: None };
            undo::apply(&mut text, &back);
            assert!(text == old);
        }
    }
}

/// Up to 6 units, cut at any place that is not in a CR LF.
#[kani::proof]
#[kani::unwind(8)]
fn line_breaks_of_two_parts_add_up() {
    let t: [u16; 6] = kani::any();
    let n = len::<6>();
    let (t, p) = (&t[..n], len::<6>());
    kani::assume(p <= n && !(p > 0 && p < n && t[p - 1] == 13 && t[p] == 10));
    assert!(bookmarks::count_newlines(&t[..p]) + bookmarks::count_newlines(&t[p..]) == bookmarks::count_newlines(t));
}

/// Up to 6 units, any range.
#[kani::proof]
#[kani::unwind(8)]
fn an_arrow_is_a_whole_run_in_the_range() {
    let t: [u16; 6] = kani::any();
    let n = len::<6>();
    let (t, from, to): (&[u16], usize, usize) = (&t[..n], kani::any(), kani::any());
    let part = |k: usize| matches!(t[k], 0x2D | 0x3C..=0x3E);
    if let Some(a) = arrows::next(t, from, to, kani::any()) {
        assert!(from <= a.start && a.start + 2 <= a.end && a.end <= to && a.end <= n && a.index < arrows::COUNT);
        assert!((a.start == 0 || !part(a.start - 1)) && (a.end == n || !part(a.end)));
        let mut k = a.start;
        while k < a.end {
            assert!(part(k));
            k += 1;
        }
    }
}

/// Up to 5 units, widths up to 64 px, a tab stop of up to 64 px.
#[kani::proof]
#[kani::unwind(7)]
fn whitespace_marks_lie_side_by_side() {
    let t: [u16; 5] = kani::any();
    let n = len::<5>();
    let adv: [i32; 5] = [between(0, 64), between(0, 64), between(0, 64), between(0, 64), between(0, 64)];
    let (x0, tab_px) = (between(-65_535, 65_535), between(-1, 64));
    let mut out = Vec::new();
    whitespace::marks(&t[..n], &adv, x0, tab_px, &mut out);
    let (mut k, mut want) = (0, 0);
    while k < n {
        want += usize::from(t[k] == 9 || t[k] == 32);
        k += 1;
    }
    assert!(out.len() == want);
    let (mut k, mut x) = (0, x0);
    while k < out.len() {
        let (tab, left, right) = out[k];
        assert!(x <= left && left <= right);
        assert!(!tab || (left < right && (right - x0) % tab_px.max(1) == 0));
        x = right;
        k += 1;
    }
}

/// Up to 4 units.
#[kani::proof]
#[kani::unwind(12)]
fn format_json_changes_only_white_space() {
    let t: [u16; 4] = kani::any();
    let t = &t[..len::<4>()];
    let ink = |c: &&u16| !matches!(**c, 9 | 10 | 13 | 32);
    match json::format(t, &[10]) {
        Ok(out) => assert!(out.iter().filter(ink).eq(t.iter().filter(ink))),
        Err(json::Error::At(at)) => assert!(at <= t.len()),
        Err(json::Error::TooBig) => assert!(false),
    }
}
