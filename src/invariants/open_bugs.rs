//! Rules that the code breaks today, found by reading. Each test here is ignored and
//! fails until its bug is fixed. Then move it to the file of its area, without `ignore`.
//! The list with the effect for the user is in docs/dev/BUGS.md, "Open bugs".
//! Run them with: cargo test open_ -- --ignored

use super::{apply_line_edit, check, rows, same, with_eol};
use crate::encoding::{self, Encoding};
use crate::split::{SplitLayout, SplitState};
use crate::text::{self, SearchMode, SearchOpts};
use crate::{explorer, gate, lines};

const REGEX: SearchOpts = SearchOpts { match_case: true, wrap: true, mode: SearchMode::Regex, dot_matches_newline: false };

/// Find next with a pattern that matches nothing at all, such as x*, stays at the
/// end of the text and never wraps.
#[test]
#[ignore = "open bug 8"]
fn prop_open_find_next_with_an_empty_match_moves_on() {
    check(0x9005_0000, 500, &["a", "b", " "], 8, 1, |c| {
        let t = c.units();
        let at = c.pos(0, &t);
        if t.is_empty() {
            return Ok(());
        }
        let Some(h) = text::find_with_mode(&t, "x*", (at, at), true, REGEX)? else { return Ok(()) };
        ensure!(h.start != at, "the caret stays at {at} of {}", t.len());
        Ok(())
    });
}

/// Replace looks at the selected text alone. A pattern that looks at the text beside
/// it (^ or \B) then replaces a wrong place, or never replaces. A fix needs the place
/// in the text, so it changes this call.
#[test]
#[ignore = "open bug 9"]
fn prop_open_replace_changes_what_find_selects_and_nothing_else() {
    check(0x9006_0000, 500, &["a", "b", " ", "\n"], 8, 0, |c| {
        let t = c.units();
        for pat in ["^b", "\\Bb"] {
            let hits: Vec<usize> = regex_lite::RegexBuilder::new(pat).multi_line(true).build().unwrap().find_iter(&c.text()).map(|m| m.end() - 1).collect();
            for i in (0..t.len()).filter(|&i| t[i] == 98) {
                let changes = text::replace_selection_with_mode(&t[i..i + 1], pat, "x", REGEX)?.is_some();
                same(&format!("{pat} at {i}"), &changes, &hits.contains(&i))?;
            }
        }
        Ok(())
    });
}

/// A tab in front of the active one closes, and two panes change places.
#[test]
#[ignore = "open bug 10"]
fn prop_open_a_closed_tab_leaves_the_other_panes_in_place() {
    check(0x900B_0000, 500, &[], 0, 3, |c| {
        let n = 3 + c.n(0) % 2;
        let (active, gone) = (c.n(1) % n, c.n(2) % n);
        if active == gone {
            return Ok(());
        }
        let mut s = SplitState::default();
        s.set_multi_layout(SplitLayout::Columns, (0..n).collect(), active);
        let next = if active > gone { active - 1 } else { active };
        s.on_tab_closed(gone, n - 1, next);
        s.on_active_tab_changed(active, next, n - 1);
        same("panes", &s.panes().to_vec(), &(0..n - 1).collect())
    });
}

/// The indent detector cuts lines at LF only, so a file with CR line breaks is one
/// line, and Tab uses the wrong indent.
#[test]
#[ignore = "open bug 11"]
fn prop_open_indent_detection_reads_cr_files() {
    check(0x9009_0000, 500, &["a", "    ", "\t", "\n"], 12, 0, |c| {
        let t = c.units();
        same("indent", &lines::detect_indent(&with_eol(&t, &[13])), &lines::detect_indent(&t))
    });
}

/// In a file with CR and LF breaks, a CR can come to stand before a LF, and two
/// breaks become one: a row is lost. Trim on save does it too.
#[test]
#[ignore = "open bug 12"]
fn prop_open_a_line_command_never_joins_two_breaks() {
    check(0x900A_0000, 1000, &["a", " ", "\r", "\n"], 10, 2, |c| {
        let t = c.units();
        let (s, e) = c.sel(&t);
        for (name, edit) in [
            ("trim on save", lines::save_fixups(&t, (s, e), true, false, None)),
            ("trim", lines::trim_trailing_whitespace(&t, (s, e))),
            ("move up", lines::move_lines(&t, s, e, false)),
            ("move down", lines::move_lines(&t, s, e, true)),
        ] {
            if let Some(edit) = edit {
                same(name, &rows(&apply_line_edit(&t, &edit)).len(), &rows(&t).len())?;
            }
        }
        Ok(())
    });
}

/// "a. ." is taken as "a.", and Windows makes the file "a".
#[test]
#[ignore = "open bug 13"]
fn prop_open_an_accepted_name_has_no_last_dot() {
    check(0x900D_0000, 2000, &["a", ".", " "], 6, 0, |c| {
        let Some(name) = explorer::valid_name(&c.text()) else { return Ok(()) };
        ensure!(!name.ends_with(['.', ' ']), "{name:?}");
        Ok(())
    });
}

/// 1,048,575 bytes show as "1024.0 KB", not as "1.0 MB".
#[test]
#[ignore = "open bug 14"]
fn prop_open_a_size_never_shows_1024_of_a_unit() {
    check(0x900C_0000, 1000, &[], 0, 2, |c| {
        let edge = [1u64 << 20, 1 << 30][c.n(0) % 2];
        let text = gate::format_size(edge - 1 - c.n(1) as u64 % 5);
        ensure!(!text.starts_with("1024"), "{text}");
        Ok(())
    });
}

/// A UTF-16 file with an odd number of bytes: the last byte is gone after a save.
#[test]
#[ignore = "open bug 15"]
fn prop_open_an_odd_utf16_file_keeps_its_last_byte() {
    check(0x900E_0000, 200, &["a", "b"], 4, 0, |c| {
        let mut bytes = encoding::encode(&c.units(), Encoding::Utf16Le, false).map_err(|()| "refused")?;
        bytes.push(b'x');
        let t = encoding::decode(&bytes, Encoding::Utf16Le);
        ensure!(t.len() * 2 + 2 >= bytes.len(), "{} units from {} bytes, and no sign of the last one", t.len(), bytes.len());
        Ok(())
    });
}
