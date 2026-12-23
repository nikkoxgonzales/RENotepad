//! Rules of the split view, of rectangles, and of scrolling.

use super::{check, same, Case, Rule};
use crate::split::{self, PaneRect, SplitLayout, SplitMode, SplitState, MAX_PANES};
use crate::{closed_tabs, print, smooth_scroll};

const LAYOUTS: [SplitLayout; 5] = [SplitLayout::Columns, SplitLayout::Rows, SplitLayout::Grid, SplitLayout::Bsp, SplitLayout::MainStack];

/// What must be true of the split at any time: 2 to 4 panes, each with its own living tab.
fn living(s: &SplitState, tabs: usize) -> Rule {
    let SplitMode::Multi { panes, active_pane, .. } = &s.mode else { return Ok(()) };
    ensure!((2..=MAX_PANES).contains(&panes.len()), "{} panes", panes.len());
    ensure!(*active_pane < panes.len(), "active pane {active_pane} of {}", panes.len());
    for (k, t) in panes.iter().enumerate() {
        ensure!(*t < tabs, "pane {k} shows tab {t} of {tabs}");
        ensure!(!panes[..k].contains(t), "tab {t} is in two panes: {panes:?}");
    }
    Ok(())
}

/// Judge: a list of tabs. Each step opens, closes, moves, shows or reopens one, as the app does.
#[test]
fn prop_panes_show_living_tabs_after_any_step() {
    check(0x4000_0000, 3000, &[], 0, 40, |c| {
        let (mut s, mut tabs, mut cur) = (SplitState::default(), 1usize, 0usize);
        for step in c.nums.chunks(2) {
            let (op, arg) = (step[0], step.get(1).copied().unwrap_or(0));
            match op % 8 {
                0 | 1 => {
                    // Display in split view, in a pane or in a new one.
                    tabs += 1;
                    let start = if s.is_multi() { s.panes().to_vec() } else { vec![cur] };
                    let slot = (arg % 5 < 4).then_some(arg % 5);
                    let (panes, at) = split::place_in_pane(start, tabs - 1, slot, tabs, cur);
                    same("the pane of the new tab", &panes.get(at), &Some(&(tabs - 1)))?;
                    s.set_multi_layout(LAYOUTS[op / 8 % 5], panes, at);
                    cur = tabs - 1;
                }
                2 | 3 if tabs > 1 => {
                    let gone = arg % tabs;
                    tabs -= 1;
                    let next = if cur > gone { cur - 1 } else { cur.min(tabs - 1) };
                    s.on_tab_closed(gone, tabs, next);
                    s.on_active_tab_changed(cur, next, tabs);
                    cur = next;
                }
                4 => {
                    let next = arg % tabs;
                    s.on_active_tab_changed(cur, next, tabs);
                    cur = next;
                }
                5 => {
                    if let Some(t) = s.close_pane(arg % MAX_PANES) {
                        cur = t;
                    }
                }
                6 => {
                    s.toggle_tab_split(cur, tabs);
                }
                _ if s.is_multi() => {
                    let (from, to) = (arg % tabs, op / 8 % tabs);
                    let map = |t: usize| closed_tabs::index_after_move(t, from, to);
                    let panes = s.panes().iter().map(|&t| map(t)).collect();
                    s.set_multi_layout(s.layout_kind().unwrap(), panes, s.active_pane());
                    cur = map(cur);
                }
                _ => {}
            }
            living(&s, tabs)?;
            if s.is_multi() {
                same("the active pane shows the active tab", &s.panes()[s.active_pane()], &cur)?;
            }
        }
        Ok(())
    });
}

fn inside(a: &PaneRect, b: &PaneRect) -> bool {
    a.left >= b.left && a.top >= b.top && a.right <= b.right && a.bottom <= b.bottom && a.left <= a.right && a.top <= a.bottom
}

/// A split state with handles that the user moved, from the numbers.
fn layout(c: &Case) -> (SplitState, PaneRect, i32) {
    let mut s = SplitState::default();
    s.set_multi_layout(LAYOUTS[c.n(0) % 5], (0..2 + c.n(1) % 3).collect(), 0);
    for k in 0..4 {
        if !c.n(2 + k).is_multiple_of(3) {
            s.set_handle_ratio(k, c.n(2 + k) as f32 / 65536.0);
        }
    }
    let (l, t) = (c.n(6) as i32 % 900 - 100, c.n(7) as i32 % 300);
    (s, PaneRect::new(l, t, l + 1 + c.n(8) as i32 % 4000, t + 1 + c.n(9) as i32 % 2400), 1 + c.n(10) as i32 % 16)
}

/// Each point of the area is in one pane, or on a splitter: nothing overlaps, nothing is bare.
#[test]
fn prop_panes_and_splitters_tile_the_area() {
    check(0x4001_0000, 3000, &[], 0, 30, |c| {
        let (s, area, sw) = layout(c);
        let Some(g) = s.compute_multi_layout(area, sw, 160) else { return Ok(()) };
        same("panes", &g.panes.len(), &s.pane_count())?;
        for p in &g.panes {
            ensure!(inside(p, &area) && p.width() > 0 && p.height() > 0, "pane {p:?} in {area:?}");
        }
        for h in &g.handles {
            ensure!(inside(&h.rect, &area) && h.ratio_index < 4, "splitter {h:?} in {area:?}");
            let r = SplitState::ratio_from_handle(h, sw, 160, c.n(11) as i32 - 9000, c.n(12) as i32 - 9000);
            ensure!((split::MIN_RATIO..=split::MAX_RATIO).contains(&r), "ratio {r}");
        }
        let mut points: Vec<(i32, i32)> = (13..29).map(|k| (area.left + c.n(k) as i32 % area.width(), area.top + c.n(k + 1) as i32 % area.height())).collect();
        // The corners of each pane are where a wrong pixel shows.
        points.extend(g.panes.iter().flat_map(|p| [(p.left, p.top), (p.right - 1, p.bottom - 1)]));
        for (x, y) in points {
            let panes = g.panes.iter().filter(|p| p.contains(x, y)).count();
            let bars = g.handles.iter().filter(|h| h.rect.contains(x, y)).count();
            ensure!(panes + bars.min(1) == 1, "({x}, {y}) is in {panes} panes and {bars} splitters of {g:?}");
        }
        Ok(())
    });
}

#[test]
fn prop_pane_header_parts_stay_in_the_pane() {
    check(0x4002_0000, 3000, &[], 0, 7, |c| {
        let n = |k: usize, m: i32| c.n(k) as i32 % m;
        let pane = PaneRect::new(n(0, 500) - 50, n(1, 500), n(0, 500) - 50 + n(2, 900), n(1, 500) + n(3, 700));
        let p = split::pane_chrome(pane, n(4, 60) - 5, n(5, 8) - 1, n(6, 60) - 5);
        ensure!(inside(&p.header, &pane) && inside(&p.content, &pane), "{p:?}");
        ensure!(inside(&p.close, &p.header), "{p:?}");
        ensure!(p.header.bottom <= p.content.top, "{p:?}");
        let (x, y) = (pane.left + n(4, 900), pane.top + n(5, 700));
        match split::drop_target(x, y, &[pane], 0, pane, pane.right.max(1)) {
            Some(split::DropTarget::Pane(0)) => ensure!(pane.contains(x, y) || (0..pane.top).contains(&y), "({x}, {y}) is not in {pane:?}"),
            Some(t) => return Err(format!("{t:?}")),
            None => ensure!(!pane.contains(x, y), "({x}, {y}) is in {pane:?}"),
        }
        Ok(())
    });
}

#[test]
fn prop_splitter_places_come_back_from_the_session() {
    check(0x4003_0000, 1500, &[], 0, 11, |c| {
        let (s, ..) = layout(c);
        let kept = s.snapshot().ok_or("no split")?;
        let mut back = SplitState { mode: s.mode.clone(), ..Default::default() };
        back.restore_ratios(&kept.ratios);
        same("session", &back.snapshot(), &Some(kept.clone()))?;
        same("layout", &SplitLayout::from_name(&kept.mode), &s.layout_kind())
    });
}

#[test]
fn prop_a_printed_picture_fits_and_keeps_its_shape() {
    check(0x4004_0000, 4000, &[], 0, 4, |c| {
        let n = |k: usize| 1 + c.n(k) as i32 % 9000;
        let (sw, sh, dw, dh) = (n(0), n(1), n(2), n(3));
        let (x, y, w, h) = print::fit_rect(sw, sh, dw, dh);
        ensure!(x >= 0 && y >= 0 && w > 0 && h > 0 && x + w <= dw && y + h <= dh, "{x} {y} {w} {h} in {dw} {dh}");
        ensure!((dw - w - 2 * x).abs() <= 1 && (dh - h - 2 * y).abs() <= 1, "not in the middle");
        ensure!(w == dw || h == dh, "{w} x {h} does not fill {dw} x {dh}");
        let off = (f64::from(w) - f64::from(h) * f64::from(sw) / f64::from(sh)).abs();
        ensure!(off <= 1.0 + f64::from(sw) / f64::from(sh), "{w} x {h} from {sw} x {sh}");
        Ok(())
    });
}

/// Small wheel steps: what a step does not show stays for the next one, so nothing is lost.
#[test]
fn prop_the_wheel_remainder_is_never_lost() {
    check(0x4005_0000, 2000, &[], 0, 40, |c| {
        let (mut rest, mut shown, mut sum) = (0.0f64, 0i64, 0.0f64);
        for &n in &c.nums {
            let steps = smooth_scroll::wheel_delta_to_steps((n as i32 - 32768) as i16, 3, 18.0, false);
            sum += steps;
            let (lines, left) = smooth_scroll::shown_and_rest(rest + steps);
            ensure!(left.abs() <= 0.5, "a rest of {left}");
            shown += i64::from(lines);
            rest = left;
        }
        ensure!((shown as f64 + rest - sum).abs() < 1e-6, "{shown} lines and {rest} of {sum}");
        Ok(())
    });
}

#[test]
fn prop_a_scroll_stays_in_the_document_and_ends_at_its_goal() {
    check(0x4006_0000, 2000, &[], 0, 24, |c| {
        let max = c.n(0) as f64 / 7.0;
        let mut a = smooth_scroll::ScrollAnim::new(150.0);
        let mut pos = (c.n(1) as f64).min(max);
        for pair in c.nums[2.min(c.nums.len())..].chunks(2) {
            let v = pair.get(1).copied().unwrap_or(0);
            if pair[0] % 2 == 0 {
                a.start_or_accumulate(pos, pair[0] as f64 / 9.0 - 3600.0, 0.0, max);
            } else {
                a.glide_to(pos, v as f64 / 9.0 - 500.0, 0.0, max);
            }
            for dt in [v % 40, v / 40 % 40] {
                let goal = a.target_pos();
                if let Some(p) = a.step(dt as f64) {
                    ensure!((0.0..=max).contains(&p), "{p} outside 0..={max}");
                    ensure!((goal - p).abs() <= (goal - pos).abs() + 1e-6, "{pos} went to {p}, away from {goal}");
                    pos = p;
                }
            }
        }
        for _ in 0..100 {
            match a.step(16.0) {
                Some(p) => pos = p,
                None => break,
            }
        }
        ensure!(!a.is_active(), "still active after 1.6 s");
        ensure!(a.current_pos() == pos || a.current_pos() == 0.0, "{} and {pos}", a.current_pos());
        Ok(())
    });
}
