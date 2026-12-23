//! Rules of the viewers: tables, highlight, HTML entities, pictures.

use super::{check, same};
use crate::image_edit::{self, Canvas, Editor, Rect};
use crate::{highlight, mdhtml, print, table_view};

/// Judge: write a table as RFC 4180 says, then read it.
#[test]
fn prop_a_table_reads_back_each_cell() {
    check(0x5000_0000, 2000, &["a", "\"", ",", "\t", "\r\n", "\n", " ", "\u{E9}", "1", ";"], 40, 14, |c| {
        let cols = 2 + c.n(0) % 3;
        let cells: Vec<String> = c.nums[1.min(c.nums.len())..].iter().scan(0, |at, &n| {
            let from = (*at).min(c.atoms.len());
            let to = (from + n % 5).min(c.atoms.len());
            *at = to;
            Some(c.atoms[from..to].concat())
        }).collect();
        let grid: Vec<&[String]> = cells.chunks_exact(cols).collect();
        let quote = |s: &String| format!("\"{}\"", s.replace('"', "\"\""));
        let line = |r: &[String]| r.iter().map(quote).collect::<Vec<_>>().join("\t");
        // A header row with plain names fixes the separator.
        let head: Vec<String> = (0..cols).map(|k| format!("h{k}")).collect();
        let mut text = head.join("\t");
        for r in &grid {
            text.push_str("\r\n");
            text.push_str(&line(r));
        }
        let m = table_view::parse_csv_tsv(&text, "x.tsv");
        if table_view::detect_delimiter(&text, "x.tsv") != b'\t' {
            return Ok(()); // the text looks like another format: a guess, not this rule
        }
        let s = &m.sheets[0];
        same("header", &s.headers, &head)?;
        same("rows", &s.row_count(), &grid.len())?;
        for (r, row) in grid.iter().enumerate() {
            same("cells", &s.row_len(r), &cols)?;
            for (k, want) in row.iter().enumerate() {
                same("cell", &s.cell(r, k), &Some(want.as_str()))?;
            }
        }
        Ok(())
    });
}

#[test]
fn prop_any_text_opens_as_a_table() {
    check(0x5001_0000, 2000, &["a", "\"", "\"", ",", ";", "\t", "\r", "\n", "\u{1F600}", "\u{FEFF}"], 40, 0, |c| {
        let m = table_view::parse_csv_tsv(&c.text(), "x.csv");
        for s in &m.sheets {
            for r in 0..s.row_count() {
                ensure!(s.row_len(r) <= s.headers.len(), "row {r} is wider than the header");
                ensure!((0..s.row_len(r)).all(|k| s.cell(r, k).is_some()), "row {r} has a hole");
            }
        }
        Ok(())
    });
}

/// The colors of a code block never change its text.
#[test]
fn prop_highlighted_code_keeps_each_character() {
    const LANGS: [&str; 16] = ["rust", "js", "json", "python", "sh", "ps1", "bat", "sql", "yaml", "css", "lua", "make", "html", "diff", "toml", "none"];
    const BITS: &[&str] = &["\"", "'", "`", "\\", "/*", "*/", "//", "#", "--", "--[[", "]]", "<#", "#>", "<a b=\"", ">", "<!--", "-->", "$x", "fn", "1.5", "+", "-", "\n", "\r\n", " ", "\u{E9}", "\u{1F600}", "[t]", "k=", "\"\"\""];
    check(0x5002_0000, 3000, BITS, 30, 1, |c| {
        let text = c.text();
        let lang = LANGS[c.n(0) % 16];
        let spans = highlight::spans(lang, &text);
        ensure!(text.is_empty() || spans.iter().all(|s| !s.1.is_empty()), "{lang}: an empty span");
        same(lang, &spans.iter().map(|s| s.1).collect::<String>(), &text)
    });
}

#[test]
fn prop_entities_decode_what_was_escaped() {
    check(0x5003_0000, 3000, &["&", "<", ">", "\"", "a", "amp;", "#", "x41;", ";", "\u{E9}", "lt", "&#0;", "&#x110000;", "&nbsp"], 16, 0, |c| {
        let s = c.text();
        let escaped = s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        same("decode", &mdhtml::decode_entities(&escaped), &s)?;
        let _ = mdhtml::decode_entities(&s); // no panic
        Ok(())
    });
}

/// A picture of the size and the pixels that the numbers give. Premultiplied: no color above its alpha.
fn picture(nums: &[usize]) -> Canvas {
    let n = |k: usize| nums.get(k).copied().unwrap_or(0);
    let (w, h) = (1 + n(0) as i32 % 7, 1 + n(1) as i32 % 7);
    let px = (0..(w * h) as usize).flat_map(|k| image_edit::premul((n(2 + k % 16) * 65537 + k * 9176) as u32)).collect();
    Canvas::from_pbgra(w, h, px).unwrap()
}

#[test]
fn prop_turns_and_mirrors_go_round() {
    check(0x5004_0000, 1500, &[], 0, 18, |c| {
        let p = picture(&c.nums);
        let equal = |what: &str, a: &Canvas| {
            ensure!((a.w, a.h) == (p.w, p.h) && a.px == p.px, "{what} changed the picture");
            Ok(())
        };
        equal("right and left", &p.rotated_cw().rotated_ccw())?;
        equal("two half turns", &p.rotated_180().rotated_180())?;
        equal("two mirrors", &p.flipped_h().flipped_h())?;
        equal("two flips", &p.flipped_v().flipped_v())?;
        equal("four turns", &p.rotated_cw().rotated_cw().rotated_cw().rotated_cw())?;
        equal("both mirrors and a half turn", &p.flipped_h().flipped_v().rotated_180())
    });
}

#[test]
fn prop_the_clipboard_picture_comes_back() {
    check(0x5005_0000, 1000, &[], 0, 18, |c| {
        let p = picture(&c.nums);
        if p.px.chunks(4).all(|q| q[3] == 0) {
            return Ok(()); // other programs leave the alpha empty: such a picture opens opaque
        }
        let back = image_edit::dib_to_canvas(&image_edit::canvas_to_dibv5(&p)).ok_or("refused")?;
        same("size", &(back.w, back.h), &(p.w, p.h))?;
        for (a, b) in p.px.iter().zip(&back.px) {
            ensure!(a.abs_diff(*b) <= 1, "{a} became {b}");
        }
        // Damaged clipboard data gives no picture, and no crash.
        let mut bytes = image_edit::canvas_to_dibv5(&p);
        let at = c.n(3) % bytes.len().min(48);
        bytes[at] ^= c.n(4) as u8;
        bytes.truncate(c.n(5) % (bytes.len() + 1));
        let _ = image_edit::dib_to_canvas(&bytes);
        Ok(())
    });
}

/// Judge: keep a copy of the picture after each step. Undo and redo walk over the copies.
#[test]
fn prop_picture_undo_and_redo_walk_the_same_pictures() {
    check(0x5006_0000, 1000, &[], 0, 50, |c| {
        let mut e = Editor::new(picture(&c.nums));
        let shot = |e: &Editor| {
            let p = e.composite();
            (p.w, p.h, p.px)
        };
        let mut shots = vec![shot(&e)];
        for step in c.nums[18.min(c.nums.len())..].chunks(4) {
            let n = |k: usize| step.get(k).copied().unwrap_or(0);
            let (x, y) = (n(1) as i32 % e.width(), n(2) as i32 % e.height());
            let before = e.history().undo_len();
            match n(0) % 5 {
                0 => {
                    e.flood_fill(x, y, (n(3) * 65537) as u32 | 0xFF00_0000, 0);
                }
                1 => {
                    e.select(Rect::new(x, y, 1 + n(3) as i32 % 4, 1 + n(3) as i32 % 3));
                    e.delete_selection();
                }
                2 => {
                    e.add_layer("x".into());
                }
                3 => {
                    e.set_layer_opacity(0, n(3) as u8);
                }
                _ => {
                    e.select(Rect::new(x, y, 1 + n(3) as i32 % 4, 1 + n(3) as i32 % 3));
                    e.crop_to_selection();
                }
            }
            if e.history().undo_len() > before {
                shots.push(shot(&e));
            }
        }
        for want in shots.iter().rev().skip(1) {
            ensure!(e.undo(), "undo ends early");
            ensure!(shot(&e) == *want, "undo gives another picture");
        }
        ensure!(!e.can_undo() && !e.is_modified(), "the first picture counts as changed");
        for want in &shots[1..] {
            ensure!(e.redo(), "redo ends early");
            ensure!(shot(&e) == *want, "redo gives another picture");
        }
        Ok(())
    });
}

#[test]
fn prop_a_printed_picture_has_no_clear_pixel() {
    check(0x5007_0000, 1000, &[], 0, 18, |c| {
        let p = picture(&c.nums);
        let out = print::composite_pbgra_on_white(&p.px);
        same("size", &out.len(), &p.px.len())?;
        for (a, b) in p.px.chunks(4).zip(out.chunks(4)) {
            ensure!(b[3] == 255 && (0..3).all(|k| b[k] as u32 == a[k] as u32 + 255 - a[3] as u32), "{a:?} became {b:?}");
        }
        Ok(())
    });
}
