//! Where Kani needs too much memory and the states are few, try each one. A pass is a proof
//! for that bound, as in proofs.rs, but it needs no Kani: `cargo test --release`.

use crate::json;
use crate::split::{place_in_pane, SplitLayout, SplitMode, SplitState, MAX_PANES};

const TABS: usize = 6;

/// No tab is in two panes, and each one is a living tab.
fn living(panes: &[usize], tabs: usize) -> bool {
    panes.len() <= MAX_PANES && panes.iter().enumerate().all(|(k, t)| *t < tabs && !panes[..k].contains(t))
}

/// Each list of 0 to 4 numbers from 0 to `top`.
fn lists(top: usize) -> Vec<Vec<usize>> {
    let mut all = vec![vec![]];
    let mut from = 0;
    for _ in 0..MAX_PANES {
        let to = all.len();
        for k in from..to {
            for t in 0..=top {
                all.push([all[k].as_slice(), &[t]].concat());
            }
        }
        from = to;
    }
    all
}

/// The start list can also name a tab two times, or a tab that is gone.
#[test]
fn a_tab_put_in_a_pane_is_there_one_time() {
    let mut tried = 0u64;
    for tabs in 1..=TABS {
        for start in lists(tabs) {
            for opened in 0..tabs {
                for slot in [None, Some(0), Some(1), Some(2), Some(3), Some(4), Some(usize::MAX)] {
                    for prefer in 0..=tabs {
                        let (panes, at) = place_in_pane(start.clone(), opened, slot, tabs, prefer);
                        assert!(living(&panes, tabs) && panes.get(at) == Some(&opened), "{start:?} {opened} {slot:?} {tabs} {prefer}: {panes:?} {at}");
                        tried += 1;
                    }
                }
            }
        }
    }
    println!("{tried} states");
}

/// Any tab closes, and any tab is next.
#[test]
fn a_closed_tab_leaves_living_panes() {
    const LAYOUTS: [SplitLayout; 5] = [SplitLayout::Columns, SplitLayout::Rows, SplitLayout::Grid, SplitLayout::Bsp, SplitLayout::MainStack];
    let mut tried = 0u64;
    for tabs in 2..=TABS {
        for panes in lists(tabs - 1).into_iter().filter(|p| p.len() >= 2 && living(p, tabs)) {
            for (layout, active, gone) in LAYOUTS.iter().flat_map(|&l| (0..panes.len()).flat_map(move |a| (0..tabs).map(move |g| (l, a, g)))) {
                for next in 0..tabs - 1 {
                    let mode = SplitMode::Multi { layout, panes: panes.clone(), active_pane: active };
                    let mut s = SplitState { mode, ..SplitState::default() };
                    s.on_tab_closed(gone, tabs - 1, next);
                    s.on_active_tab_changed(panes[active], next, tabs - 1);
                    if s.is_multi() {
                        assert!(s.panes().len() >= 2 && living(s.panes(), tabs - 1), "{panes:?} {active} {gone} {next}: {s:?}");
                        assert!(s.panes()[s.active_pane()] == next, "{panes:?} {active} {gone} {next}: {s:?}");
                    }
                    tried += 1;
                }
            }
        }
    }
    println!("{tried} states");
}

/// One of each character that json.rs names, and one of each other kind.
const LETTERS: [u16; 34] = [
    9, 10, 13, 32, 0x1F, 0xD800, b'x' as u16, b'"' as u16, b'\\' as u16, b'/' as u16, b'{' as u16, b'}' as u16, b'[' as u16, b']' as u16, b':' as u16, b',' as u16, b'0' as u16,
    b'7' as u16, b'-' as u16, b'+' as u16, b'.' as u16, b'e' as u16, b'E' as u16, b't' as u16, b'r' as u16, b'u' as u16, b'f' as u16, b'a' as u16, b'l' as u16, b's' as u16, b'n' as u16,
    b'b' as u16, 0, 0xFFFF,
];

/// Format JSON changes only white space, on each text of 0 to 5 of these characters.
#[test]
fn format_json_changes_only_white_space() {
    let ink = |c: &u16| !matches!(*c, 9 | 10 | 13 | 32);
    let (mut tried, mut good) = (0u64, 0u64);
    for len in 0..=5 {
        for mut n in 0..LETTERS.len().pow(len) {
            let mut t = [0u16; 5];
            for c in &mut t[..len as usize] {
                *c = LETTERS[n % LETTERS.len()];
                n /= LETTERS.len();
            }
            let t = &t[..len as usize];
            match json::format(t, &[10]) {
                Ok(out) => {
                    assert!(out.iter().copied().filter(ink).eq(t.iter().copied().filter(ink)), "{t:?} became {out:?}");
                    good += 1;
                }
                Err(json::Error::At(at)) => assert!(at <= t.len(), "{t:?}: {at}"),
                Err(json::Error::TooBig) => panic!("{t:?}"),
            }
            tried += 1;
        }
    }
    println!("{tried} texts, {good} are JSON");
}
