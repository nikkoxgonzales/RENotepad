//! The proofs. "Full" and "bounded", with the bound, are in README.md: keep both the same.

use crate::split::{PaneRect, SplitMode, SplitState, MAX_RATIO, MIN_RATIO};
use crate::{arrows, bookmarks, closed_tabs, lines, split, undo, whitespace};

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

/// One proof for each size: a fixed length needs far less memory than "up to N".
macro_rules! sizes {
    ($rule:ident, $unwind:literal: $($name:ident $size:tt),+) => {
        $(#[kani::proof]
        #[kani::unwind($unwind)]
        fn $name() {
            $rule::<$size>();
        })+
    };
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

/// Two texts of any characters: the change, played on the old text by hand, gives the new one.
fn change<const A: usize, const B: usize>() {
    let (old, new): ([u16; A], [u16; B]) = (kani::any(), kani::any());
    match undo::diff(&old, &new) {
        None => assert!(old.as_slice() == new.as_slice()),
        Some(c) => {
            assert!(c.pos + c.removed.len() <= A && A - c.removed.len() + c.inserted.len() == B);
            let k = len::<A>();
            if k < c.pos {
                assert!(old[k] == new[k]);
            } else if k < c.pos + c.removed.len() {
                assert!(old[k] == c.removed[k - c.pos]);
            } else if k < A {
                assert!(old[k] == new[k - c.removed.len() + c.inserted.len()]);
            }
            let k = len::<B>();
            if k >= c.pos && k < c.pos + c.inserted.len() {
                assert!(new[k] == c.inserted[k - c.pos]);
            }
        }
    }
}

macro_rules! changes {
    ($($name:ident $a:literal $b:literal),+) => {
        $(#[kani::proof]
        #[kani::unwind(12)]
        fn $name() {
            change::<$a, $b>();
        })+
    };
}

changes!(a_change_from_0_to_4_units 0 4, a_change_from_4_to_0_units 4 0, a_change_from_2_to_4_units 2 4, a_change_from_4_to_2_units 4 2, a_change_from_3_to_4_units 3 4, a_change_from_4_to_3_units 4 3, a_change_from_4_to_4_units 4 4);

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

/// N units, widths up to 64 px, a tab stop of up to 16 px.
fn marks<const N: usize>() {
    let t: [u16; N] = kani::any();
    let adv: [i32; N] = std::array::from_fn(|_| between(0, 64));
    let (x0, tab_px) = (between(-65_535, 65_535), between(-1, 16));
    let mut out = Vec::with_capacity(8);
    whitespace::marks(&t, &adv, x0, tab_px, &mut out);
    let (mut k, mut x, mut seen) = (0, x0, 0);
    while k < N {
        if t[k] == 9 || t[k] == 32 {
            assert!(seen < out.len());
            let (tab, left, right) = out[seen];
            assert!(tab == (t[k] == 9) && x <= left && left <= right);
            assert!(!tab || (left < right && (right - x0) % tab_px.max(1) == 0));
            x = right;
            seen += 1;
        }
        k += 1;
    }
    assert!(out.len() == seen);
}

sizes!(marks, 6: marks_of_1_unit_lie_side_by_side 1, marks_of_2_units_lie_side_by_side 2, marks_of_3_units_lie_side_by_side 3);
