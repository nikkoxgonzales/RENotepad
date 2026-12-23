//! Rules of the text commands: lines, undo, bookmarks, JSON, marks and headings.

use super::{apply_line_edit, check, rows, same, w, whole, with_eol, Case, EOLS};
use crate::{arrows, bookmarks, json, lines, org, outline, undo, whitespace};

const TEXT: &[&str] = &[
    "a", "b", "Wort", "_x9", " ", "  ", "\t", "\r\n", "\n", "\r", "\r\n", "\u{1F600}", "\u{E9}", "(", ")", "[", "]", "{", "}",
    "\u{65E5}\u{672C}", "* ", "TODO ", "DONE", "a", "\n",
];

/// The text of the case with one kind of line break, as almost every file has.
fn one_eol(c: &Case, k: usize) -> (Vec<u16>, &'static [u16]) {
    let eol = EOLS[c.n(k) % 3];
    (with_eol(&c.units(), eol), eol)
}

type Named = (&'static str, Option<lines::Edit>);

fn edits(t: &[u16], sel: (usize, usize), n: usize) -> Vec<Named> {
    let (s, e) = sel;
    let unit: &[u16] = if n.is_multiple_of(2) { &[32, 32, 32, 32] } else { &[9] };
    vec![
        ("indent", lines::indent(t, s, e, unit, false, 4)),
        ("outdent", lines::indent(t, s, e, unit, true, 4)),
        ("duplicate", Some(lines::duplicate(t, s, e))),
        ("move down", lines::move_lines(t, s, e, true)),
        ("move up", lines::move_lines(t, s, e, false)),
        ("indent to spaces", lines::convert_indent(t, false, 1 + n % 8, sel)),
        ("indent to tabs", lines::convert_indent(t, true, 1 + n % 8, sel)),
        ("line breaks", lines::convert_eol(t, EOLS[n % 3], sel)),
        ("remove empty lines", lines::remove_empty_lines(t, sel)),
        ("remove blank lines", lines::remove_blank_lines(t, sel)),
        ("remove duplicate lines", lines::remove_duplicate_lines(t, sel)),
        ("sort", lines::sort_lines(t, n % 2 == 1, sel)),
        ("trim", lines::trim_trailing_whitespace(t, sel)),
        ("save fixups", lines::save_fixups(t, sel, true, n % 2 == 1, Some(EOLS[n % 3]))),
    ]
}

#[test]
fn prop_an_edit_command_leaves_the_selection_on_whole_characters() {
    check(0x1000_0000, 1500, TEXT, 24, 4, |c| {
        let (t, _) = one_eol(c, 3);
        let sel = c.sel(&t);
        for (name, edit) in edits(&t, sel, c.n(2)) {
            let Some(e) = edit else { continue };
            ensure!(e.start <= e.end && e.end <= t.len(), "{name}: range {}..{} of {}", e.start, e.end, t.len());
            let out = apply_line_edit(&t, &e);
            ensure!(e.sel.0 <= e.sel.1, "{name}: selection {:?}", e.sel);
            ensure!(whole(&out, e.sel.0) && whole(&out, e.sel.1), "{name}: selection {:?} in {out:?}", e.sel);
        }
        Ok(())
    });
}

fn result(t: &[u16], e: Option<lines::Edit>) -> Vec<u16> {
    e.map_or(t.to_vec(), |e| apply_line_edit(t, &e))
}

/// Judge: the same command on a list of rows.
#[test]
fn prop_line_filters_equal_the_same_filter_on_a_list_of_rows() {
    check(0x1001_0000, 1500, &["a", "b", "aa", " ", "\t", "\n", "\n", "\n", "\u{1F600}"], 24, 4, |c| {
        let (t, eol) = one_eol(c, 3);
        if t.is_empty() {
            return Ok(());
        }
        let sel = c.sel(&t);
        let mut list: Vec<Vec<u16>> = rows(&t).into_iter().map(|r| r.0).collect();
        let ends = list.last().is_some_and(Vec::is_empty);
        if ends {
            list.pop();
        }
        let text = |kept: Vec<Vec<u16>>| {
            let end: &[u16] = if ends && !kept.is_empty() { eol } else { &[] };
            [kept.join(eol).as_slice(), end].concat()
        };
        let space = |c: &u16| *c == 32 || *c == 9;
        same("remove empty", &result(&t, lines::remove_empty_lines(&t, sel)), &text(list.iter().filter(|r| !r.is_empty()).cloned().collect()))?;
        same("remove blank", &result(&t, lines::remove_blank_lines(&t, sel)), &text(list.iter().filter(|r| !r.iter().all(space)).cloned().collect()))?;
        let mut first: Vec<Vec<u16>> = Vec::new();
        for r in &list {
            if !first.contains(r) {
                first.push(r.clone());
            }
        }
        same("remove duplicates", &result(&t, lines::remove_duplicate_lines(&t, sel)), &text(first))?;
        let trimmed = list.iter().map(|r| r[..r.iter().rposition(|c| !space(c)).map_or(0, |k| k + 1)].to_vec()).collect();
        same("trim", &result(&t, lines::trim_trailing_whitespace(&t, sel)), &text(trimmed))?;
        let mut sorted = list.clone();
        sorted.sort();
        same("sort", &result(&t, lines::sort_lines(&t, false, sel)), &text(sorted.clone()))?;
        sorted.reverse();
        same("sort down", &result(&t, lines::sort_lines(&t, true, sel)), &text(sorted))
    });
}

#[test]
fn prop_moving_lines_down_then_up_gives_the_text_back() {
    check(0x1002_0000, 1500, TEXT, 24, 4, |c| {
        let (t, _) = one_eol(c, 3);
        let (s, e) = c.sel(&t);
        let Some(down) = lines::move_lines(&t, s, e, true) else { return Ok(()) };
        let there = apply_line_edit(&t, &down);
        same("rows", &rows(&there).len(), &rows(&t).len())?;
        // An empty row that moved to the end of the text has no break of its own, so the
        // selection ends at the start of it, and that leaves the row out.
        if down.sel.0 < down.sel.1 && down.sel.1 == there.len() && there.last().is_some_and(|c| matches!(c, 10 | 13)) {
            return Ok(());
        }
        let Some(up) = lines::move_lines(&there, down.sel.0, down.sel.1, false) else { return Err("no way back".into()) };
        same("text", &apply_line_edit(&there, &up), &t)
    });
}

#[test]
fn prop_convert_indentation_keeps_columns_and_content() {
    check(0x1003_0000, 1500, &["a", " ", "   ", "\t", "\t", "\n", "b\t", "\u{E9}"], 24, 4, |c| {
        let (t, _) = one_eol(c, 3);
        let width = 1 + c.n(2) % 8;
        let cut = |r: &[u16]| r.iter().position(|&u| u != 32 && u != 9).unwrap_or(r.len());
        for tabs in [false, true] {
            let out = result(&t, lines::convert_indent(&t, tabs, width, c.sel(&t)));
            let (before, after) = (rows(&t), rows(&out));
            same("rows", &after.len(), &before.len())?;
            for (a, b) in before.iter().zip(&after) {
                let (i, j) = (cut(&a.0), cut(&b.0));
                same("content", &b.0[j..], &a.0[i..])?;
                same("column", &lines::display_col(&b.0[..j], width), &lines::display_col(&a.0[..i], width))?;
                ensure!(tabs || !b.0[..j].contains(&9), "a tab stays in the indent");
            }
            same("again", &lines::convert_indent(&out, tabs, width, (0, 0)), &None)?;
        }
        Ok(())
    });
}

#[test]
fn prop_line_break_conversion_changes_only_the_breaks() {
    check(0x1004_0000, 1500, TEXT, 24, 3, |c| {
        let t = c.units();
        let eol = EOLS[c.n(2) % 3];
        let out = result(&t, lines::convert_eol(&t, eol, c.sel(&t)));
        same("text", &out, &with_eol(&t, eol))?;
        same("newlines", &bookmarks::count_newlines(&t), &(rows(&t).len() - 1))
    });
}

#[test]
fn prop_word_delete_takes_whole_characters_and_at_most_one_break() {
    check(0x1005_0000, 2000, TEXT, 24, 3, |c| {
        let t = c.units();
        let caret = c.pos(0, &t);
        // The stop comes from Windows: any place in the text.
        let stop = c.n(1) % (t.len() + 1);
        for forward in [false, true] {
            let Some((a, b)) = lines::word_range(&t, caret, stop, forward) else {
                same("at the edge", &caret, &if forward { t.len() } else { 0 })?;
                continue;
            };
            ensure!(a < b && b <= t.len(), "{a}..{b} of {}", t.len());
            same("caret", &if forward { a } else { b }, &caret)?;
            ensure!(whole(&t, a) && whole(&t, b), "{a}..{b} cuts a character");
            let cut = rows(&t[a..b]);
            ensure!(cut.len() == 1 || (cut.len() == 2 && cut[0].0.is_empty() && cut[1].0.is_empty()), "{a}..{b} takes text and a line break");
        }
        Ok(())
    });
}

#[test]
fn prop_brackets_match_both_ways() {
    check(0x1006_0000, 2000, &["(", ")", "[", "]", "{", "}", "a", "\r\n"], 24, 1, |c| {
        let t = c.units();
        let caret = c.pos(0, &t);
        let Some((i, m)) = lines::match_bracket(&t, caret) else { return Ok(()) };
        ensure!(i == caret || i + 1 == caret, "bracket {i} is not at the caret {caret}");
        let pair = String::from_utf16_lossy(&[t[i.min(m)], t[i.max(m)]]);
        ensure!(["()", "[]", "{}"].contains(&pair.as_str()), "{pair} is no pair");
        same("back", &lines::match_bracket(&t, m + 1), &Some((m, i)))
    });
}

/// Judge: the text cut at each character that is no letter, digit or underscore.
#[test]
fn prop_smart_word_hits_are_the_whole_words() {
    check(0x1007_0000, 1500, &["ab", "abab", "ab", " ", "-", "_", "\u{E9}", "\r\n", "\u{1F600}"], 24, 1, |c| {
        let t = c.units();
        let words: Vec<&[u16]> = t.split(|&u| !lines::is_word_u16(u)).filter(|x| x.len() >= 2).collect();
        let Some(word) = words.get(c.n(0) % words.len().max(1)) else { return Ok(()) };
        let want = words.iter().filter(|x| x == &word).count();
        same("count", &lines::count_word_occurrences(&t, word), &want)?;
        let mut hits = Vec::new();
        lines::find_word_occurrences_in_range(&t, word, 0, t.len(), (usize::MAX, usize::MAX), usize::MAX, &mut hits);
        same("hits", &hits.len(), &want)?;
        for (k, &(a, b)) in hits.iter().enumerate() {
            ensure!(k == 0 || hits[k - 1].1 <= a, "hits overlap or are not sorted: {hits:?}");
            same("selected", &lines::selected_smart_word(&t, a, b), &Some(*word))?;
        }
        Ok(())
    });
}

#[test]
fn prop_indent_detection_is_the_same_for_lf_and_crlf() {
    check(0x1008_0000, 800, &["a", "  ", "    ", "\t", "\n", "\n", "b"], 30, 0, |c| {
        let t = c.units();
        same("indent", &lines::detect_indent(&with_eol(&t, &[13, 10])), &lines::detect_indent(&t))
    });
}

#[test]
fn prop_a_diff_is_small_and_gives_the_new_text() {
    check(0x1009_0000, 2000, TEXT, 30, 3, |c| {
        let new = c.units();
        let mut old = new.clone();
        let (a, b) = (c.n(0) % (new.len() + 1), c.n(1) % (new.len() + 1));
        old.splice(a.min(b)..a.max(b), w(["", "a", "zz", "\r\n"][c.n(2) % 4]));
        let Some(d) = undo::diff(&old, &new) else { return same("equal", &old, &new) };
        let mut got = old.clone();
        undo::apply(&mut got, &d);
        same("text", &got, &new)?;
        ensure!(d.removed.is_empty() || d.removed.first() != d.inserted.first(), "a shared start stays in {d:?}");
        ensure!(d.removed.is_empty() || d.removed.last() != d.inserted.last(), "a shared end stays in {d:?}");
        Ok(())
    });
}

/// The bookmarks after `old` became `new`, by the diff that the editor uses.
fn moved(old: &[u16], new: &[u16], marks: &[usize]) -> Vec<usize> {
    let mut bm = bookmarks::Bookmarks::from_line_numbers(marks);
    if let Some(d) = undo::diff(old, new) {
        bm.adjust_for_edit_at(old, d.pos, &d.removed, &d.inserted);
    }
    bm.line_numbers()
}

/// Judge: a list of rows, each with its own mark. A bookmark stays with its row when rows
/// come in or go, when each row changes (Replace all) and when the line breaks change.
/// Undo and redo give each row that is in both texts its bookmark back.
#[test]
fn prop_a_bookmark_follows_its_row() {
    check(0x100A_0000, 1500, &[], 0, 31, |c| {
        // Rows of a log start with the same text, so a diff can start inside a row.
        let lead = ["", "2026-12-23 10:15 "][c.n(30) % 2];
        let mut next = 0;
        let mut row = || {
            next += 1;
            (format!("{lead}{next}"), false)
        };
        let mut doc = vec![row(), row(), row()];
        let mut eol = 0;
        let text = |d: &[(String, bool)], eol: usize| w(&d.iter().map(|r| r.0.as_str()).collect::<Vec<_>>().join(["\r\n", "\n", "\r"][eol]));
        let marks = |d: &[(String, bool)]| (0..d.len()).filter(|&i| d[i].1).collect::<Vec<usize>>();
        for op in c.nums.chunks(2) {
            let arg = op.get(1).copied().unwrap_or(0);
            let at = arg % doc.len();
            let (before, old_eol) = (doc.clone(), eol);
            match op[0] % 5 {
                0 => {
                    doc[at].1 = !doc[at].1;
                    continue;
                }
                1 => (0..1 + arg / 64 % 3).for_each(|_| doc.insert(at, row())),
                2 if doc.len() > 1 => {
                    let end = (at + 1 + arg / 64 % 3).min(doc.len());
                    doc.drain(at..end.min(at + doc.len() - 1));
                }
                3 => doc.iter_mut().for_each(|r| r.0.push('x')),
                _ => eol = arg % 3,
            }
            let (old, new) = (text(&before, old_eol), text(&doc, eol));
            same("bookmarks", &moved(&old, &new, &marks(&before)), &marks(&doc))?;
            // Undo: a row that was gone has no bookmark, each other one is on its row.
            let back = moved(&new, &old, &marks(&doc));
            let key = |r: &(String, bool)| r.0.trim_end_matches('x').to_string();
            let want: Vec<usize> = (0..before.len()).filter(|&i| before[i].1 && doc.iter().any(|d| key(d) == key(&before[i]))).collect();
            same("undo", &back, &want)?;
            same("redo", &moved(&old, &new, &back), &marks(&doc))?;
        }
        let bm = bookmarks::Bookmarks::from_line_numbers(&marks(&doc));
        let (at, all) = (c.n(29) % doc.len(), marks(&doc));
        same("next", &bm.next(at), &all.iter().find(|&&l| l > at).or(all.first()).copied())?;
        same("previous", &bm.prev(at), &all.iter().rfind(|&&l| l < at).or(all.last()).copied())
    });
}

/// Any edit at any place, also between a CR and its LF: a bookmark on a row outside
/// the edit is on the same row after it, and no bookmark is past the last row.
#[test]
fn prop_bookmarks_survive_any_edit() {
    check(0x1012_0000, 3000, TEXT, 24, 6, |c| {
        let old = c.units();
        let (a, b) = (c.n(0) % (old.len() + 1), c.n(1) % (old.len() + 1));
        let with = w(["", "z", "\r", "\n", "\r\n", "z\nz"][c.n(2) % 6]);
        let mut new = old.clone();
        new.splice(a.min(b)..a.max(b), with);
        let (o, n) = (rows(&old), rows(&new));
        let pre = o.iter().zip(&n).take_while(|(x, y)| x == y).count();
        let suf = o.iter().rev().zip(n.iter().rev()).take(o.len().min(n.len()) - pre).take_while(|(x, y)| x == y).count();
        let mark = c.n(3) % o.len();
        let got = moved(&old, &new, &[mark]);
        ensure!(got.iter().all(|&l| l < n.len()), "{got:?} of {} rows", n.len());
        // Of two equal rows, one empty and one new, nothing says which is the old one.
        let same_rows = |x: usize| o.iter().filter(|r| r.0 == o[x].0).count() == 1 && n.iter().filter(|r| r.0 == o[x].0).count() == 1;
        if same_rows(mark) && mark < pre {
            same("above", &got, &vec![mark])?;
        } else if same_rows(mark) && mark >= o.len() - suf {
            same("below", &got, &vec![mark + n.len() - o.len()])?;
        }
        Ok(())
    });
}

#[test]
fn prop_a_log_filter_keeps_exactly_the_chosen_rows() {
    check(0x100B_0000, 1500, &["a", "b", "\n", "\n", "\u{1F600}"], 24, 6, |c| {
        let (t, eol) = one_eol(c, 5);
        let mut list: Vec<Vec<u16>> = rows(&t).into_iter().map(|r| r.0).collect();
        let ends = list.len() > 1 && list.last().is_some_and(Vec::is_empty);
        if ends {
            list.pop();
        }
        let marks: Vec<usize> = (0..4).map(|k| c.n(k) % list.len()).collect();
        let bm = bookmarks::Bookmarks::from_line_numbers(&marks);
        for keep in [false, true] {
            let kept: Vec<Vec<u16>> = list.iter().enumerate().filter(|(i, _)| marks.contains(i) == keep).map(|(_, r)| r.clone()).collect();
            let Some((e, n)) = bookmarks::filter_lines(&t, &bm, keep) else {
                same("nothing goes", &kept.len(), &list.len())?;
                continue;
            };
            same("count", &n, &kept.len())?;
            let end: &[u16] = if ends && !kept.is_empty() { eol } else { &[] };
            same("text", &apply_line_edit(&t, &e), &[kept.join(eol).as_slice(), end].concat())?;
        }
        Ok(())
    });
}

/// One JSON value in two forms: `raw` with odd white space, `nice` as it must look.
fn json_value(n: &mut std::vec::IntoIter<usize>, depth: usize, raw: &mut String, nice: &mut String) {
    const LEAF: [&str; 8] = ["0", "-12.5e+3", "true", "false", "null", "\"\"", "\"a, {\\\"}: \\u00e9\"", "\"\u{65E5}\u{1F600}\""];
    let k = n.next().unwrap_or(0);
    let gap = ["", " ", "\n", "\t "][k / 32 % 4];
    raw.push_str(gap);
    if k % 4 < 2 && depth < 6 {
        let (open, close) = if k.is_multiple_of(4) { ('{', '}') } else { ('[', ']') };
        raw.push(open);
        nice.push(open);
        let count = k / 4 % 4;
        for i in 0..count {
            if i > 0 {
                raw.push(',');
                nice.push(',');
            }
            nice.push_str("\r\n");
            nice.push_str(&"  ".repeat(depth + 1));
            if open == '{' {
                raw.push_str(&format!("{gap}\"k{i}\"{gap}:"));
                nice.push_str(&format!("\"k{i}\": "));
            }
            json_value(n, depth + 1, raw, nice);
        }
        if count > 0 {
            nice.push_str("\r\n");
            nice.push_str(&"  ".repeat(depth));
        } else {
            raw.push_str(gap);
        }
        raw.push(close);
        nice.push(close);
    } else {
        raw.push_str(LEAF[k / 4 % 8]);
        nice.push_str(LEAF[k / 4 % 8]);
    }
    raw.push_str(gap);
}

#[test]
fn prop_json_format_equals_a_second_printer() {
    check(0x100C_0000, 1500, &[], 0, 40, |c| {
        let (mut raw, mut nice) = (String::new(), String::new());
        json_value(&mut c.nums.clone().into_iter(), 0, &mut raw, &mut nice);
        if raw.ends_with('\n') {
            nice.push_str("\r\n");
        }
        let got = json::format(&w(&raw), &[13, 10]).map_err(|e| format!("{e:?} in {raw:?}"))?;
        same("format", &String::from_utf16_lossy(&got), &nice)
    });
}

#[test]
fn prop_line_and_column_agree_with_the_rows() {
    check(0x100D_0000, 1500, TEXT, 24, 1, |c| {
        let t = c.units();
        let at = c.pos(0, &t);
        let before = rows(&t[..at]);
        let col = before.last().map_or(0, |r| r.0.len());
        same("json", &json::line_col(&t, at), &(before.len(), col + 1))?;
        same("bookmark", &bookmarks::count_newlines(&t[..at]), &(before.len() - 1))
    });
}

/// Judge: cut the text into full runs of - < = > and look each one up.
#[test]
fn prop_arrows_are_full_runs_only() {
    const TABLE: [(&str, u16); 9] = [
        ("->", 0x2192), ("<-", 0x2190), ("=>", 0x21D2), ("<->", 0x2194), ("<=>", 0x21D4), ("-->", 0x27F6), ("<--", 0x27F5), ("==>", 0x27F9), ("<==>", 0x27FA),
    ];
    check(0x100E_0000, 3000, &["-", "<", "=", ">", "->", "<-", "=>", "-->", "a", " ", "\r\n"], 16, 1, |c| {
        let (text, t) = (c.text(), c.units());
        for comment_end in [false, true] {
            let mut want = Vec::new();
            let mut at = 0;
            for run in text.split_inclusive(|c: char| !"-<=>".contains(c)) {
                let run_end = run.trim_end_matches(|c: char| !"-<=>".contains(c));
                if let Some(&(_, glyph)) = TABLE.iter().find(|(a, _)| *a == run_end && !(comment_end && run_end == "-->")) {
                    want.push((at, at + run_end.len(), glyph));
                }
                at += run.len();
            }
            let mut got = Vec::new();
            let mut from = 0;
            while let Some(a) = arrows::next(&t, from, t.len(), comment_end) {
                got.push((a.start, a.end, a.glyph));
                ensure!(a.index < arrows::COUNT && a.end > from, "{a:?}");
                from = a.end;
            }
            same("arrows", &got, &want)?;
            let caret = c.pos(0, &t);
            let touched = arrows::touching(&t, caret, comment_end).map(|a| (a.start, a.end, a.glyph));
            // Two runs never touch, so at most one arrow has the caret in it or at its edge.
            same("touching", &touched, &want.iter().find(|a| (a.0..=a.1).contains(&caret)).copied())?;
        }
        Ok(())
    });
}

#[test]
fn prop_whitespace_marks_lie_side_by_side() {
    check(0x100F_0000, 1000, &["a", " ", "\t", "\u{65E5}"], 24, 3, |c| {
        let t = c.units();
        let (x0, tab) = (c.n(0) as i32 % 2000 - 1000, 1 + c.n(1) as i32 % 200);
        let adv: Vec<i32> = t.iter().map(|&u| (u as usize * 7 + c.n(2)) as i32 % 30).collect();
        let mut marks = Vec::new();
        whitespace::marks(&t, &adv, x0, tab, &mut marks);
        same("kinds", &marks.iter().map(|m| m.0).collect(), &t.iter().filter(|u| [9, 32].contains(*u)).map(|&u| u == 9).collect::<Vec<_>>())?;
        let mut x = x0;
        for &(is_tab, l, r) in &marks {
            ensure!(l >= x && r >= l, "mark {l}..{r} after {x}");
            ensure!(!is_tab || (r > l && r - l <= tab && (r - x0) % tab == 0), "tab {l}..{r} with stops of {tab} from {x0}");
            x = r;
        }
        Ok(())
    });
}

#[test]
fn prop_org_commands_go_round_and_keep_the_caret_in_the_line() {
    check(0x1010_0000, 1500, &["* ", "** ", "TODO ", "DONE ", "TODO", "DONE", "x", " ", "\r\n", "\u{1F600}"], 12, 1, |c| {
        let t = c.units();
        // A title that starts with a second keyword is not the same after a round.
        if c.text().matches("TODO").count() + c.text().matches("DONE").count() > 1 {
            return Ok(());
        }
        let start = c.pos(0, &t);
        type Step = Option<(usize, usize, Vec<u16>, usize)>;
        let put = |t: &[u16], step: Step| -> Result<Option<(Vec<u16>, usize)>, String> {
            let Some((ls, le, with, caret)) = step else { return Ok(None) };
            let out = [&t[..ls], &with, &t[le..]].concat();
            ensure!((ls..=ls + with.len()).contains(&caret), "caret {caret} outside {ls}..={}", ls + with.len());
            Ok(Some((out, caret)))
        };
        let (mut now, mut caret) = (t.clone(), start);
        for _ in 0..3 {
            match put(&now, org::cycle_todo(&now, caret))? {
                Some((n, k)) => (now, caret) = (n, k),
                None => break,
            }
        }
        // The space after a keyword with no title goes with the keyword.
        let trimmed = |t: &[u16]| String::from_utf16_lossy(t).split("\r\n").map(|l| l.trim_end().to_string()).collect::<Vec<_>>();
        same("three TODO steps", &trimmed(&now), &trimmed(&t))?;
        if let Some((deep, k)) = put(&t, org::promote_demote_heading(&t, start, true))? {
            let (back, _) = put(&deep, org::promote_demote_heading(&deep, k, false))?.ok_or("no way back")?;
            same("demote and promote", &back, &t)?;
        }
        Ok(())
    });
}

#[test]
fn prop_a_heading_of_the_outline_is_on_its_line() {
    check(0x1011_0000, 1500, &["# ", "## ", "* ", "x", "\r\n", "\n", "\r", "```\n", "#+begin_src\n", "#+end_src\n", "#", "\u{E9}"], 24, 1, |c| {
        let mode = [outline::OutlineMode::Markdown, outline::OutlineMode::Org, outline::OutlineMode::Auto][c.n(0) % 3];
        let list = rows(&c.units());
        let mut last = 0;
        for h in outline::extract_headings(&c.text(), mode) {
            ensure!(h.line > last && h.line <= list.len(), "line {} after {last} of {}", h.line, list.len());
            last = h.line;
            let line = String::from_utf16_lossy(&list[h.line - 1].0);
            ensure!(line.trim_start().starts_with(['#', '*']) && line.contains(h.title.trim()), "{:?} is not on line {}: {line:?}", h.title, h.line);
            ensure!(h.level >= 1, "level {}", h.level);
        }
        Ok(())
    });
}
