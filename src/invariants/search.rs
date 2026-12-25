//! Rules of find, replace, find in files, globs, names and versions.

use super::{check, rows, same, w};
use crate::text::{self, SearchMode, SearchOpts};
use crate::{commands, editorconfig, explorer, file_search, update};
use std::path::{Path, PathBuf};

const LETTERS: &[&str] = &["a", "b", "ab", "ba", "aa", "c", " ", "1", "\r\n"];
const PATTERNS: [&str; 5] = ["a", "ab", "aa", "b", "aba"];

fn opts(mode: SearchMode) -> SearchOpts {
    SearchOpts { match_case: true, wrap: false, mode, dot_matches_newline: false, whole_word: false }
}

/// Judge: `match_indices` and `replace` of the standard library.
#[test]
fn prop_plain_find_count_and_replace_equal_the_standard_library() {
    check(0x2000_0000, 1200, LETTERS, 24, 1, |c| {
        let (text, t) = (c.text(), c.units());
        let pat = PATTERNS[c.n(0) % 5];
        let want: Vec<usize> = text.match_indices(pat).map(|(i, _)| i).collect();
        for mode in [SearchMode::Normal, SearchMode::Extended] {
            same("count", &text::count_matches(&t, pat, opts(mode), None)?, &want.len())?;
            let (out, n) = text::replace_all_with_mode(&t, pat, "<x>", opts(mode), None)?;
            same("replaced", &n, &want.len())?;
            same("new text", &String::from_utf16_lossy(&out), &text.replace(pat, "<x>"))?;
            // Find next from the top gives the same places, in the same order.
            let (mut sel, mut got) = ((0, 0), Vec::new());
            while let Some(h) = text::find_with_mode(&t, pat, sel, true, opts(mode), None)? {
                ensure!(h.start >= sel.1 && h.len > 0 && h.start + h.len <= t.len(), "{h:?} after {sel:?}");
                sel = (h.start, h.start + h.len);
                got.push(h.start);
            }
            same("find next", &got, &want)?;
            let upward: Vec<usize> = text.rmatch_indices(pat).map(|(i, _)| i).collect();
            let (mut sel, mut got) = ((t.len(), t.len()), Vec::new());
            while let Some(h) = text::find_with_mode(&t, pat, sel, false, opts(mode), None)? {
                ensure!(h.start + h.len <= sel.0, "{h:?} before {sel:?}");
                sel = (h.start, h.start + h.len);
                got.push(h.start);
            }
            same("find previous", &got, &upward)?;
        }
        Ok(())
    });
}

/// With wrap around, Find next finds a match exactly when the text has one.
#[test]
fn prop_wrap_around_finds_a_match_from_each_place() {
    check(0x2001_0000, 1200, LETTERS, 12, 3, |c| {
        let (text, t) = (c.text(), c.units());
        let pat = PATTERNS[c.n(2) % 5];
        for mode in [SearchMode::Normal, SearchMode::Regex] {
            for down in [true, false] {
                let hit = text::find_with_mode(&t, pat, c.sel(&t), down, SearchOpts { wrap: true, ..opts(mode) }, None)?;
                same("found", &hit.is_some(), &text.contains(pat))?;
                if let Some(h) = hit {
                    same("text of the hit", &String::from_utf16_lossy(&t[h.start..h.start + h.len]).as_str(), &pat)?;
                }
            }
        }
        Ok(())
    });
}

/// Judge: `replace_all` and `find_iter` of the regex library, for patterns that match some text.
#[test]
fn prop_regex_count_and_replace_equal_the_library() {
    const RE: [(&str, &str); 6] = [("a+", "x"), ("[ab]", "$0$0"), ("(a)(b)", "$2$1"), ("ab?", "\u{1F600}"), ("a|bb", ""), ("\\d", "\\n")];
    check(0x2002_0000, 1200, &["a", "b", "ab", "1", " ", "\u{1F600}", "\u{E9}", "\r\n"], 24, 1, |c| {
        let (text, t) = (c.text(), c.units());
        let (pat, with) = RE[c.n(0) % 6];
        let re = regex_lite::Regex::new(pat).unwrap();
        let count = re.find_iter(&text).count();
        same("count", &text::count_matches(&t, pat, opts(SearchMode::Regex), None)?, &count)?;
        let (out, n) = text::replace_all_with_mode(&t, pat, with, opts(SearchMode::Regex), None)?;
        same("replaced", &n, &count)?;
        same("new text", &String::from_utf16_lossy(&out), &re.replace_all(&text, with.replace("\\n", "\n").as_str()).into_owned())?;
        let (mut sel, mut found) = ((0, 0), 0);
        while let Some(h) = text::find_with_mode(&t, pat, sel, true, opts(SearchMode::Regex), None)? {
            ensure!(h.start >= sel.1 && h.start + h.len <= t.len(), "{h:?} after {sel:?}");
            sel = (h.start, h.start + h.len);
            found += 1;
        }
        same("find next", &found, &count)
    });
}

/// In a CR LF file "." took the CR and "$" was between CR and LF, so a regex
/// Replace all turned CR LF into LF. Judge: the same command on each row.
#[test]
fn prop_a_regex_knows_the_line_ends_of_each_file() {
    type Row = fn(&str) -> String;
    let rules: [(&str, &str, Row); 6] = [
        ("a.*", "x", |r| r.find('a').map_or(r.to_string(), |k| format!("{}x", &r[..k]))),
        ("$", ";", |r| format!("{r};")),
        ("^", "> ", |r| format!("> {r}")),
        ("b$", "x", |r| r.strip_suffix('b').map_or(r.to_string(), |r| format!("{r}x"))),
        ("^a", "", |r| r.strip_prefix('a').unwrap_or(r).to_string()),
        (".", "", |_| String::new()),
    ];
    check(0x200F_0000, 1500, &["a", "b", "\n", "\u{1F600}", " "], 14, 2, |c| {
        for eol in ["\r\n", "\n", "\r"] {
            let text = c.text().replace('\n', eol);
            let (pat, with, row) = rules[c.n(0) % 6];
            let (out, _) = text::replace_all_with_mode(&w(&text), pat, with, opts(SearchMode::Regex), None)?;
            let want = c.text().split('\n').map(row).collect::<Vec<_>>().join(eol);
            same(&format!("{pat} with {eol:?}"), &String::from_utf16_lossy(&out), &want)?;
            // A pattern that names the break finds each one.
            let named = eol.replace('\r', "\\r").replace('\n', "\\n");
            let breaks = c.text().matches('\n').count();
            same("breaks", &text::count_matches(&w(&text), &named, opts(SearchMode::Regex), None)?, &breaks)?;
            // Find next, Find in files and Replace see the same match.
            let ends: Vec<usize> = c.text().split('\n').scan(0, |at, r| {
                *at += w(r).len();
                let end = *at;
                *at += eol.len();
                Some((end, r.ends_with('b')))
            }).filter(|e| e.1).map(|e| e.0 - 1).collect();
            let t = w(&text);
            let first = text::find_with_mode(&t, "b$", (0, 0), true, opts(SearchMode::Regex), None)?;
            same("find next", &first.map(|h| (h.start, h.len)), &ends.first().map(|&s| (s, 1)))?;
            let q = file_search::Query { text: "b$".into(), match_case: true, regex: true, ..Default::default() };
            for (nth, &s) in ends.iter().enumerate() {
                same("find in files", &file_search::locate(&q, &t, rows(&t[..s]).len(), nth, ends.len()), &Some((s, s + 1)))?;
            }
            same("no file match", &file_search::locate(&q, &t, 1, 0, 0).is_none(), &ends.is_empty())?;
            same("replace", &text::replace_selection_with_mode(&w("ab"), (0, 2), "a.$", "x", opts(SearchMode::Regex))?, &Some(w("x")))?;
        }
        Ok(())
    });
}

/// No empty match lies between a CR and its LF, in either direction.
#[test]
fn prop_an_empty_match_never_cuts_a_line_break() {
    check(0x2010_0000, 1500, &["a", "x", "\r\n", "\r", "\n"], 12, 1, |c| {
        let t = c.units();
        let (out, _) = text::replace_all_with_mode(&t, "x*", "", opts(SearchMode::Regex), None)?;
        same("text", &String::from_utf16_lossy(&out), &c.text().replace('x', ""))?;
        let (out, _) = text::replace_all_with_mode(&t, "x*", "-", opts(SearchMode::Regex), None)?;
        ensure!(!String::from_utf16_lossy(&out).contains("\r-\n") || c.text().contains("\rx"), "a cut break");
        for down in [true, false] {
            if let Some(h) = text::find_with_mode(&t, "x*", (c.pos(0, &t), c.pos(0, &t)), down, SearchOpts { wrap: true, ..opts(SearchMode::Regex) }, None)? {
                ensure!(super::whole(&t, h.start) && super::whole(&t, h.start + h.len), "{h:?} cuts a break");
            }
        }
        Ok(())
    });
}

/// Bug class of 0.22.0: a search in the selection sees the true line edges, and
/// it changes nothing outside.
#[test]
fn prop_a_search_in_the_selection_counts_what_lies_in_it() {
    check(0x2003_0000, 1200, &["a", "b", "\n", " "], 24, 2, |c| {
        let (text, t) = (c.text(), c.units());
        let (s, e) = c.sel(&t);
        let b = text.as_bytes();
        for (pat, at_start) in [("a", false), ("^a", true)] {
            let want = (s..e).filter(|&i| b[i] == b'a' && (!at_start || i == 0 || b[i - 1] == b'\n')).count();
            same(pat, &text::count_matches(&t, pat, opts(SearchMode::Regex), Some((s, e)))?, &want)?;
            let (out, n) = text::replace_all_with_mode(&t, pat, "<>", opts(SearchMode::Regex), Some((s, e)))?;
            same("replaced", &n, &want)?;
            same("length", &out.len(), &(e - s + n))?;
        }
        Ok(())
    });
}

/// Replace all in the selection closed the app when a match started in the selection
/// and ended after it. Such a match does not count now, and Count gives the same number.
#[test]
fn prop_a_match_that_leaves_the_selection_is_not_replaced() {
    check(0x200E_0000, 2000, &["a", "b", "ab", "\r\n", "\u{1F600}"], 12, 3, |c| {
        let t = c.units();
        let (s, e) = c.sel(&t);
        let pat = ["a+", "ab|a", "a.*", "b*", "[\\s\\S]+", "(a)(b)?"][c.n(2) % 6];
        let (out, n) = text::replace_all_with_mode(&t, pat, "", opts(SearchMode::Regex), Some((s, e)))?;
        same("count", &text::count_matches(&t, pat, opts(SearchMode::Regex), Some((s, e)))?, &n)?;
        ensure!(out.len() <= e - s, "{} characters from {}", out.len(), e - s);
        ensure!(n > 0 || out == t[s..e], "no match, but another text");
        Ok(())
    });
    // The run from 0 to 5 leaves the selection 0..4. The "b" inside it still fits.
    let (out, n) = text::replace_all_with_mode(&w("aabaa"), "a+$|b", "x", opts(SearchMode::Regex), Some((0, 4))).unwrap();
    assert_eq!((String::from_utf16_lossy(&out).as_str(), n), ("aaxa", 1));
}

/// Judge: try each place of the selection, one by one, on the whole text. The long tail
/// makes the app cut the text behind the selection: the judge does not.
#[test]
fn prop_a_selection_search_equals_a_try_at_each_place() {
    const RE: [&str; 13] = [
        "a+", "ab|a", "a.*", "b*", "[\\s\\S]+", "(a)(b)?", "a..$|a", "abab|a", "\\bab?\\b", "^a|b$", "a[^b]*", "(a+)+$", "\\Bb|$",
    ];
    check(0x2011_0000, 500, &["a", "b", "ab", " ", "\r\n", "\n", "\u{E9}", "\u{1F600}"], 12, 4, |c| {
        let (t, pat) = (c.units(), RE[c.n(2) % RE.len()]);
        let (s, e) = c.sel(&t);
        if s == e {
            return Ok(()); // no selection
        }
        let o = SearchOpts { dot_matches_newline: c.n(3) % 2 == 1, ..opts(SearchMode::Regex) };
        for tail in [String::new(), "a c\r\n".repeat(1200)] {
            let text = c.text() + &tail;
            let re = text::build_regex(pat, o)?;
            let (mut p, hi) = (String::from_utf16_lossy(&t[..s]).len(), String::from_utf16_lossy(&t[..e]).len());
            let (mut count, mut want) = (0, String::new());
            while p < hi || (p == hi && hi == text.len()) {
                let in_break = p > 0 && text[..p].ends_with('\r') && text[p..].starts_with('\n');
                let hit = re.find_at(&text, p).filter(|m| m.start() == p && m.end() <= hi && !(in_break && m.is_empty()));
                if hit.is_some() {
                    count += 1;
                    want.push('#');
                }
                let end = hit.map_or(p, |m| m.end());
                let next = if end > p { end } else { p + text[p..].chars().next().map_or(1, char::len_utf8) };
                if end == p {
                    want.push_str(text.get(p..next).unwrap_or(""));
                }
                p = next;
            }
            let units = w(&text);
            same(&format!("count of {pat}"), &text::count_matches(&units, pat, o, Some((s, e)))?, &count)?;
            let (out, n) = text::replace_all_with_mode(&units, pat, "#", o, Some((s, e)))?;
            same("replaced", &n, &count)?;
            same(&format!("text after {pat}"), &String::from_utf16_lossy(&out), &want)?;
        }
        Ok(())
    });
}

/// A match that leaves the selection made the search read the rest of the file again from
/// each character: a dead window. The time counts in a release build only.
#[test]
fn prop_a_regex_that_leaves_the_selection_ends_fast() {
    let t = vec![97u16; 5 << 20];
    let o = SearchOpts { dot_matches_newline: true, ..opts(SearchMode::Regex) };
    for (pat, chars) in [(".*", 1 << 20), ("a[^b]*", 1 << 20), ("(a+)+$", 1 << 20), (".*", 10_000), ("(a+)+$", 10_000), ("(a+)+$", 1)] {
        let sel = Some((1000, 1000 + chars));
        let start = std::time::Instant::now();
        let count = text::count_matches(&t, pat, o, sel).unwrap();
        let counted = start.elapsed();
        let (out, n) = text::replace_all_with_mode(&t, pat, "", o, sel).unwrap();
        println!("{pat} in {chars}: count {counted:?}, replace {:?}", start.elapsed() - counted);
        assert_eq!((count, n, out.len()), (0, 0, chars), "{pat}");
        // The goal is 0.2 s on the dev PC. The rest is for a slow build machine.
        assert!(cfg!(debug_assertions) || counted.as_millis() < 1500, "{pat} in {chars}: {counted:?}");
    }
}

/// Bug 8: Find next with a pattern that matches nothing at all, such as x*, stayed at the
/// end of the text and never went on from the top.
#[test]
fn prop_find_next_with_an_empty_match_moves_on() {
    check(0x9005_0000, 500, &["a", "b", " "], 8, 1, |c| {
        let t = c.units();
        let at = c.pos(0, &t);
        if t.is_empty() {
            return Ok(());
        }
        let Some(h) = text::find_with_mode(&t, "x*", (at, at), true, SearchOpts { wrap: true, ..opts(SearchMode::Regex) }, None)? else { return Err("not found".into()) };
        ensure!(h.start != at, "the caret stays at {at} of {}", t.len());
        Ok(())
    });
}

/// Bug 9: Replace looked at the selected text alone. A pattern that looks at the text
/// beside it (^ or \B) then replaced a wrong place, or never replaced.
#[test]
fn prop_replace_changes_what_find_selects_and_nothing_else() {
    check(0x9006_0000, 500, &["a", "b", " ", "\n"], 8, 0, |c| {
        let t = c.units();
        for pat in ["^b", "\\Bb"] {
            let hits: Vec<usize> = regex_lite::RegexBuilder::new(pat).multi_line(true).build().unwrap().find_iter(&c.text()).map(|m| m.end() - 1).collect();
            for i in (0..t.len()).filter(|&i| t[i] == 98) {
                let changes = text::replace_selection_with_mode(&t, (i, i + 1), pat, "x", opts(SearchMode::Regex))?.is_some();
                same(&format!("{pat} at {i}"), &changes, &hits.contains(&i))?;
            }
        }
        Ok(())
    });
}

/// Judge: try each place, one by one, and look at the letter on each side. Find next,
/// Find previous, Count, Replace and Replace all give the same whole words in each mode.
#[test]
fn prop_whole_word_takes_the_words_that_stand_alone() {
    const TEXT: &[&str] = &["a", "b", "ab", "_", "1", " ", ".", "\u{E9}", "\u{4E2D}", "\u{1F600}", "\r\n"];
    const WORDS: [&str; 6] = ["a", "ab", "\u{E9}", "a.", ".a", "\u{4E2D}"];
    let letter = |c: Option<char>| c.is_some_and(|c| c == '_' || c.is_alphanumeric());
    check(0x2012_0000, 3000, TEXT, 16, 3, |c| {
        let (text, t) = (c.text(), c.units());
        let word = WORDS[c.n(0) % WORDS.len()];
        let edge = |i: usize| !(letter(text[..i].chars().next_back()) && letter(text[i..].chars().next()));
        let unit = |b: usize| w(&text[..b]).len();
        let (mut want, mut parts) = (Vec::new(), Vec::new());
        for (i, m) in text.match_indices(word) {
            let e = i + m.len();
            if edge(i) && edge(e) { &mut want } else { &mut parts }.push((unit(i), unit(e)));
        }
        for (mode, pat) in [(SearchMode::Normal, word.to_string()), (SearchMode::Extended, word.to_string()), (SearchMode::Regex, word.replace('.', "\\."))] {
            let o = SearchOpts { whole_word: true, ..opts(mode) };
            same("count", &text::count_matches(&t, &pat, o, None)?, &want.len())?;
            let (s, e) = c.sel(&t);
            let in_sel = want.iter().filter(|m| s <= m.0 && m.1 <= e).count();
            same("count in the selection", &text::count_matches(&t, &pat, o, Some((s, e)))?, &in_sel)?;
            let mut out = t.clone();
            for &(s, e) in want.iter().rev() {
                out.splice(s..e, w("<>"));
            }
            same("replace all", &text::replace_all_with_mode(&t, &pat, "<>", o, None)?, &(out, want.len()))?;
            for down in [true, false] {
                let (mut sel, mut got) = (if down { (0, 0) } else { (t.len(), t.len()) }, Vec::new());
                while let Some(h) = text::find_with_mode(&t, &pat, sel, down, o, None)? {
                    sel = (h.start, h.start + h.len);
                    got.push(sel);
                }
                if !down {
                    got.reverse();
                }
                same(&format!("find in {mode:?}, down {down}"), &got, &want)?;
            }
            for (places, is) in [(&want, true), (&parts, false)] {
                for &p in places {
                    same("replace", &text::replace_selection_with_mode(&t, p, &pat, "", o)?.is_some(), &is)?;
                }
            }
        }
        Ok(())
    });
}

/// With Whole word, a choice of the regex takes the word that stands alone.
#[test]
fn a_whole_word_regex_tries_each_choice() {
    let o = SearchOpts { whole_word: true, ..opts(SearchMode::Regex) };
    let count = |t: &str, pat: &str| text::count_matches(&w(t), pat, o, None);
    assert_eq!(count("foobar foo xfoo", "foo|foobar"), Ok(2));
    let (out, n) = text::replace_all_with_mode(&w("ab abc"), "(a)(b)", "$2$1", o, None).unwrap();
    assert_eq!((String::from_utf16_lossy(&out).as_str(), n), ("ba abc", 1));
    // The error of the pattern itself, also when the added part would hide it.
    assert!(count("a", "a)(b").is_err());
    // A comment to the end of the line does not take the added part away.
    assert_eq!(count("cat cats", "(?x) cat # c"), Ok(1));
}

/// Judge: the matches that lie in the range, from the property of Count above. Find next
/// and Find previous go through them and never leave the range, and with wrap around they
/// find one from each place.
#[test]
fn prop_find_next_in_the_selection_stays_in_it() {
    check(0x2014_0000, 2000, &["a", "b", "ab", " ", "\u{1F600}", "\r\n"], 14, 5, |c| {
        let t = c.units();
        let word = ["a", "ab", "b"][c.n(0) % 3];
        let (lo, hi) = c.sel(&t);
        let at = c.pos(3, &t);
        for mode in [SearchMode::Normal, SearchMode::Regex] {
            let want: Vec<(usize, usize)> = (lo..hi).filter(|&i| i + word.len() <= hi && t[i..].starts_with(&w(word))).map(|i| (i, i + word.len())).collect();
            for down in [true, false] {
                let (mut sel, mut got) = (if down { (0, 0) } else { (t.len(), t.len()) }, Vec::new());
                while let Some(h) = text::find_with_mode(&t, word, sel, down, opts(mode), Some((lo, hi)))? {
                    sel = (h.start, h.start + h.len);
                    got.push(sel);
                }
                if !down {
                    got.reverse();
                }
                same(&format!("matches in {lo}..{hi}, down {down}"), &got, &want)?;
                let hit = text::find_with_mode(&t, word, (at, at), down, SearchOpts { wrap: true, ..opts(mode) }, Some((lo, hi)))?;
                same("found from each place", &hit.is_some(), &!want.is_empty())?;
                ensure!(hit.is_none_or(|h| want.contains(&(h.start, h.start + h.len))), "{hit:?} is not in {lo}..{hi}");
            }
            same("place", &text::place(&t, word, (0, 0), true, opts(mode), Some((lo, hi)), &|| true)?.map(|p| p.count), &Some(want.len()))?;
        }
        Ok(())
    });
}

/// Judge: the list of the matches. The place is the match that is selected, or else the one
/// that Find next takes, and the count is the one of Count.
#[test]
fn prop_the_place_is_the_match_that_find_next_takes() {
    check(0x2013_0000, 2000, &["a", "b", "ab", " ", "\u{1F600}", "\r\n"], 14, 3, |c| {
        let t = c.units();
        let pat = ["a", "ab", "b"][c.n(0) % 3];
        for mode in [SearchMode::Normal, SearchMode::Regex] {
            for (down, wrap) in [(true, true), (true, false), (false, true), (false, false)] {
                let o = SearchOpts { wrap, ..opts(mode) };
                let (mut all, mut from) = (Vec::new(), (0, 0));
                while let Some(h) = text::find_with_mode(&t, pat, from, true, opts(mode), None)? {
                    from = (h.start, h.start + h.len);
                    all.push(from);
                }
                let sel = c.sel(&t);
                let next = text::find_with_mode(&t, pat, sel, down, o, None)?.map(|h| (h.start, h.start + h.len));
                let want = all.iter().position(|&m| m == sel).or(all.iter().position(|&m| Some(m) == next)).map(|i| i + 1);
                same("place", &text::place(&t, pat, sel, down, o, None, &|| true)?, &Some(text::Place { at: want, count: all.len() }))?;
                same("stopped", &text::place(&t, pat, sel, down, o, None, &|| false)?.is_none(), &!all.is_empty())?;
            }
        }
        Ok(())
    });
}

/// The marks in the editor are the matches of Count, at the places where Find next goes.
/// Judge: Find next, step by step from the start of the range.
#[test]
fn prop_the_marks_are_the_matches_of_count_and_find_next() {
    const PATS: [&str; 7] = ["a", "ab", "AB", "\\n", "a+b?", "^a|b$", "a.b"];
    check(0x2014_0000, 1500, &["a", "b", "ab", "AB", " ", "_", "\r\n", "\n", "\u{E9}", "\u{1F600}"], 14, 4, |c| {
        let (t, pat) = (c.units(), PATS[c.n(2) % PATS.len()]);
        let range = c.sel(&t);
        for mode in [SearchMode::Normal, SearchMode::Extended, SearchMode::Regex] {
            for whole_word in [false, true] {
                for range in [None, Some(range)] {
                    if range.is_some_and(|r| r.0 == r.1) {
                        continue; // no selection
                    }
                    let o = SearchOpts { match_case: c.n(3) % 2 == 0, whole_word, ..opts(mode) };
                    let what = format!("{pat} {mode:?} word {whole_word} in {range:?}");
                    let found = text::find_all(&t, pat, (0, 0), true, o, range, &|| true)?.ok_or("stopped")?;
                    let lo = range.map_or(0, |r| r.0);
                    let (mut at, mut want) = ((lo, lo), Vec::new());
                    while let Some(h) = text::find_with_mode(&t, pat, at, true, o, range)? {
                        at = (h.start, h.start + h.len);
                        want.push((at.0 as u32, at.1 as u32));
                    }
                    same(&what, &found.hits, &want)?;
                    same(&what, &text::count_matches(&t, pat, o, range)?, &want.len())?;
                    same(&what, &found.place.count, &want.len())?;
                }
            }
        }
        Ok(())
    });
}

/// A match of no characters (x*) has no place to mark. It is in the count only.
#[test]
fn prop_an_empty_match_has_no_mark() {
    check(0x2015_0000, 500, &["a", "x", "\r\n"], 10, 0, |c| {
        let (t, o) = (c.units(), opts(SearchMode::Regex));
        if t.is_empty() {
            return Ok(()); // Find next has nowhere to go in it, and the line says so
        }
        let found = text::find_all(&t, "x*", (0, 0), true, o, None, &|| true)?.ok_or("stopped")?;
        same("count", &found.place.count, &text::count_matches(&t, "x*", o, None)?)?;
        let runs: Vec<(u32, u32)> = regex_lite::Regex::new("x+").unwrap().find_iter(&c.text()).map(|m| (m.start() as u32, m.end() as u32)).collect();
        same("marks", &found.hits, &runs)
    });
}

/// Between an edit and the next search the marks stay on the same words. Judge: look for
/// each match that the edit did not touch in the new text.
#[test]
fn prop_an_edit_moves_the_marks_with_their_text() {
    check(0x2016_0000, 3000, &["a", "b", "ab", " ", "\r\n"], 16, 3, |c| {
        let t = c.units();
        let ((s, e), put) = (c.sel(&t), w(["", "x", "ab", "\r\n\r\n"][c.n(2) % 4]));
        let hits = text::find_all(&t, "ab", (0, 0), true, opts(SearchMode::Normal), None, &|| true)?.ok_or("stopped")?.hits;
        let new = [&t[..s], &put[..], &t[e..]].concat();
        let mut moved = hits.clone();
        crate::app::marks::shift(&mut moved, s, e - s, put.len());
        let want: Vec<(u32, u32)> = hits.iter().filter(|h| h.1 as usize <= s || h.0 as usize >= e).map(|h| {
            let by = if h.1 as usize <= s { 0 } else { put.len() as i64 - (e - s) as i64 };
            ((i64::from(h.0) + by) as u32, (i64::from(h.1) + by) as u32)
        }).collect();
        same("marks", &moved, &want)?;
        for h in moved {
            same("text of a mark", &new[h.0 as usize..h.1 as usize], &w("ab")[..])?;
        }
        Ok(())
    });
}

#[test]
fn prop_an_escaped_search_text_decodes_to_itself() {
    check(0x2004_0000, 1500, &["a", "\\", "n", "x", "4", "1", "0", "\n", "\r", "\t", "\u{E9}", "\u{1F600}"], 16, 0, |c| {
        let s = c.text();
        let escaped = s.replace('\\', "\\\\").replace('\n', "\\n").replace('\r', "\\r").replace('\t', "\\t");
        same("decode", &text::unescape_extended(&escaped), &s)?;
        // Raw typing decodes to something, and never to a NUL.
        ensure!(!text::unescape_extended(&s).contains('\0'), "a NUL from {s:?}");
        Ok(())
    });
}

/// Judge: build a command line from known switches and files, then read it.
#[test]
fn prop_the_command_line_gives_back_its_files() {
    check(0x2005_0000, 1000, &["C:\\a b.txt", "C:\\n\u{E9}.md", "x.log", "D:\\a\\"], 4, 2, |c| {
        let k = c.n(0);
        let mut line = String::from(["RENotepad.exe", "\"C:\\Program Files\\RENotepad.exe\""][k % 2]);
        let mut want = text::Args::default();
        for (bit, word) in ["/A", "/w", "/P", "--new-window", "/PinToJumpList"].iter().enumerate() {
            if k >> (bit + 1) & 1 == 1 {
                line.push_str(&format!(" {word}"));
                match bit {
                    0 => want.force_ansi = true,
                    1 => want.force_unicode = true,
                    2 => want.print = true,
                    3 => want.new_window = true,
                    _ => want.pin = true,
                }
            }
        }
        for a in &c.atoms {
            line.push_str(&format!(" \"{a}\""));
            want.files.push(a.to_string());
        }
        want.file = want.files.first().cloned();
        same(&line, &text::parse_args(&line), &want)
    });
}

/// Judge: a letter by letter search in both cases, with the rows as line numbers.
#[test]
fn prop_find_in_files_goes_to_each_match_of_a_plain_search() {
    check(0x2006_0000, 1500, &["a", "B", "ab", "Ab", "\u{E9}", "\u{C9}", "\u{1F600}", "\r\n", "\n", " "], 24, 2, |c| {
        let t = c.units();
        let pat = ["ab", "Ab", "B", "\u{E9}", "a\u{C9}"][c.n(0) % 5];
        let match_case = c.n(1) % 2 == 1;
        let fold = |s: &str| -> Vec<String> { s.chars().map(|c| if match_case { c.to_string() } else { c.to_lowercase().collect() }).collect() };
        let (hay, need) = (fold(&c.text()), fold(pat));
        let mut want = Vec::new();
        let mut i = 0;
        while i + need.len() <= hay.len() {
            if hay[i..i + need.len()] == need[..] {
                let start = c.text().chars().take(i).map(char::len_utf16).sum::<usize>();
                want.push((start, start + w(pat).len()));
                i += need.len();
            } else {
                i += 1;
            }
        }
        let q = file_search::Query { text: pat.into(), match_case, ..Default::default() };
        same("no match", &file_search::locate(&q, &t, 1, 0, 0).is_none(), &want.is_empty())?;
        for (nth, &hit) in want.iter().enumerate() {
            let line = rows(&t[..hit.0]).len();
            same("place", &file_search::locate(&q, &t, line, nth, want.len()), &Some(hit))?;
        }
        Ok(())
    });
}

/// Judge: a table (no recursion) of which pattern end matches which name end.
fn glob(p: &[char], t: &[char]) -> bool {
    let mut row: Vec<bool> = (0..=t.len()).map(|j| j == t.len()).collect();
    let mut i = p.len();
    while i > 0 {
        i -= 1;
        // A pair of stars, counted from the left, matches '/' too.
        let run = p[..=i].iter().rev().take_while(|&&c| c == '*').count();
        if p[i] == '*' && run.is_multiple_of(2) {
            for j in (0..t.len()).rev() {
                row[j] |= row[j + 1];
            }
            i -= 1;
            continue;
        }
        let next = row.clone();
        for j in (0..=t.len()).rev() {
            row[j] = match p[i] {
                '*' => next[j] || (j < t.len() && t[j] != '/' && row[j + 1]),
                '?' => j < t.len() && t[j] != '/' && next[j + 1],
                c => j < t.len() && t[j] == c && next[j + 1],
            };
        }
    }
    row[0]
}

#[test]
fn prop_editorconfig_globs_equal_a_table_matcher() {
    check(0x2007_0000, 4000, &["*", "**", "?", "a", "b", ".", "c", "/", "a", "*"], 7, 3, |c| {
        let pattern = c.text();
        // The name comes from the numbers.
        let digits = c.n(0) * 65536 + c.n(1);
        let name: String = (0..c.n(2) % 9).map(|k| ['a', 'b', '.', '/', 'c'][digits / 5usize.pow(k as u32) % 5]).collect();
        let whole_path = pattern.contains('/');
        let p: Vec<char> = if whole_path { pattern.strip_prefix('/').unwrap_or(&pattern) } else { pattern.as_str() }.chars().collect();
        let t: Vec<char> = if whole_path { name.as_str() } else { name.rsplit('/').next().unwrap_or("") }.chars().collect();
        same(&format!("{pattern} on {name}"), &editorconfig::section_matches(&pattern, &name), &glob(&p, &t))
    });
}

/// Braces in braces copied the rest of the glob for each level, up to 256 KB of them.
/// The thread has a quarter of the stack of the app's main thread.
#[test]
fn prop_a_hostile_glob_ends_fast() {
    let run = || {
        for (open, close) in [("{a,", "}"), ("{", "}"), ("*", ""), ("a", ""), ("[", ""), ("\\", "")] {
            for depth in [1usize, 40, 255, 256, 340, 1023, 60_000] {
                let glob = format!("{}b{}", open.repeat(depth), close.repeat(depth));
                let start = std::time::Instant::now();
                let _ = editorconfig::section_matches(&glob, "b");
                let _ = editorconfig::section_matches(&glob, &"a".repeat(255));
                assert!(start.elapsed().as_secs() < 2, "{open:?} x {depth}: {:?}", start.elapsed());
            }
        }
    };
    std::thread::Builder::new().stack_size(if cfg!(debug_assertions) { 2 << 20 } else { 256 << 10 }).spawn(run).unwrap().join().unwrap();
}

#[test]
fn prop_an_editorconfig_of_any_text_opens() {
    const BITS: &[&str] = &["[", "]", "{", "}", ",", "..", "1", "-", "*", "**", "!", "\\", "root", "=", "true", "indent_size", "tab", "99999999999999999999", "\n", "\n", "#", "a", "\u{E9}", "unset", " "];
    check(0x2008_0000, 2000, BITS, 40, 0, |c| {
        let f = editorconfig::parse(&c.text());
        let p = editorconfig::resolve_in(Path::new("C:\\p\\a.rs"), &[(PathBuf::from("C:\\p"), f)]);
        ensure!(p.indent_size.is_none_or(|n| (1..=64).contains(&n)) && p.tab_width.is_none_or(|n| (1..=64).contains(&n)), "{p:?}");
        Ok(())
    });
}

/// An accepted name has nothing that Windows refuses. The last dot: see open_bugs.rs.
#[test]
fn prop_an_accepted_file_name_is_one_that_windows_takes() {
    check(0x2009_0000, 3000, &["a", " ", "CON", "nul", "COM", "1", "0", "\\", "/", ":", "*", "<", "\t", ".txt", "\u{E9}"], 6, 0, |c| {
        let Some(name) = explorer::valid_name(&c.text()) else { return Ok(()) };
        ensure!(!name.is_empty() && !name.starts_with(' ') && !name.ends_with(' '), "{name:?}");
        ensure!(!name.contains(|c: char| c < ' ' || "\\/:*?\"<>|".contains(c)), "{name:?}");
        let stem = name.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
        ensure!(!["CON", "NUL", "COM1"].contains(&stem.as_str()), "{name:?} is a device");
        same("again", &explorer::valid_name(&name), &Some(name.clone()))
    });
}

/// Judge: three numbers compare as a tuple.
#[test]
fn prop_versions_compare_as_numbers() {
    check(0x200A_0000, 3000, &[], 0, 6, |c| {
        let v = |k: usize| [c.n(k) % 12, c.n(k + 1) % 12, c.n(k + 2) % 12];
        let (a, b) = (v(0), v(3));
        let text = |v: [usize; 3], lead: &str| format!("{lead}{}.{}.{}", v[0], v[1], v[2]);
        same("newer", &update::is_newer(&text(a, "v"), &text(b, "")), &(a > b))?;
        same("two parts", &update::is_newer(&format!("{}.{}", a[0], a[1]), &text(b, "v")), &([a[0], a[1], 0] > b))
    });
}

/// Whatever a server answers, the update opens only pages of the official repository.
#[test]
fn prop_an_update_link_is_always_the_official_one() {
    const BITS: &[&str] = &["https://github.com/", "nikkoxgonzales/RENotepad", "/releases/tag/", "v1.2.3", "..", "/", "//", "evil.example", "?a=b", "#x", "@", " ", "\"", "\n", "https://", "v9"];
    check(0x200B_0000, 4000, BITS, 7, 0, |c| {
        const REPO: &str = "nikkoxgonzales/RENotepad";
        if let Some((tag, url)) = update::parse_redirect_location(&c.text(), REPO) {
            ensure!(url.to_ascii_lowercase().starts_with("https://github.com/nikkoxgonzales/renotepad/"), "{url}");
            ensure!(!tag.contains("..") && !tag.contains(['/', ' ', '"', '?', '#']), "{tag}");
        }
        if update::is_trusted_download_url(&c.text()) {
            ensure!(c.text().starts_with("https://github.com/nikkoxgonzales/RENotepad/") && !c.text().contains(".."), "{}", c.text());
        }
        Ok(())
    });
}

/// Judge: read the quoted text as PowerShell does, where '' is one quote.
#[test]
fn prop_a_path_in_the_update_script_stays_one_text() {
    check(0x200C_0000, 2000, &["'", "a", " ", "$(x)", "`", "\"", "\n", "\r", "\0", "\u{E9}", ";", "%", "&"], 12, 0, |c| {
        let q = update::ps_single_quote(&c.text());
        let inside = q.strip_prefix('\'').and_then(|q| q.strip_suffix('\'')).ok_or("no quotes")?;
        ensure!(!inside.replace("''", "").contains('\''), "{q} ends early");
        same("value", &inside.replace("''", "'"), &c.text().replace(['\n', '\r', '\0'], ""))?;
        let v = update::cmd_escape_value(&c.text());
        ensure!(!v.contains(['"', '\n', '\r']) && v.matches('%').count().is_multiple_of(2), "{v}");
        Ok(())
    });
}

#[test]
fn prop_a_menu_name_shows_no_access_key_mark() {
    check(0x200D_0000, 2000, &["&", "&&", "(&O)", "Open", " ", "...", "\u{6253}\u{5F00}", "\t", "Ctrl+O", "\u{2026}"], 6, 0, |c| {
        let (name, key) = commands::split_label(&c.text());
        ensure!(name == name.trim_end() && key == key.trim(), "{name:?} {key:?}");
        ensure!(!name.contains('\t'), "{name:?}");
        let label = c.text();
        let left = label.split('\t').next().unwrap_or("");
        if left.contains("(&O)") {
            return Ok(());
        }
        ensure!(name.matches('&').count() <= left.matches("&&").count() + usize::from(left.trim_end().ends_with('&')), "{name:?} from {left:?}");
        Ok(())
    });
}
