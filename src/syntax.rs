//! Colors for JSON, JSON Lines and JSON with comments in the editor.
//! The lexer reads only the lines that show: a big
//! file costs what a small one costs. No windows here: app.rs paints the spans.

use std::path::Path;

pub const KEY: u8 = 1;
pub const STRING: u8 = 2;
pub const CONSTANT: u8 = 3;
pub const COMMENT: u8 = 4;

/// A colored piece of text: [start, end) in UTF-16 units, and its role.
pub type Span = (usize, usize, u8);

/// A longer line stays plain: the editor gives only 16 bits of a column
/// (EM_CHARFROMPOS), so the painter could not find the view in it.
pub const MAX_LINE: usize = 65_535;

/// A `/* */` comment that opens this many lines above the first line
/// that shows is found; one that opens higher colors its tail as code.
const LOOKBACK_LINES: usize = 200;

/// The JSON family by file name: JSON, JSON Lines, JSON with comments, JSON5.
pub fn is_json_family(path: &str) -> bool {
    let p = Path::new(path);
    let name = p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if matches!(name.as_str(), ".babelrc" | ".eslintrc" | ".jshintrc" | ".swcrc") {
        return true;
    }
    let ext = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase());
    matches!(ext.as_deref(), Some("json" | "jsonc" | "json5" | "jsonl" | "ndjson" | "geojson" | "har" | "webmanifest"))
}

fn is_break(c: u16) -> bool {
    c == 10 || c == 13
}

fn line_start(t: &[u16], i: usize) -> usize {
    t[..i.min(t.len())].iter().rposition(|&c| is_break(c)).map_or(0, |k| k + 1)
}

fn line_end(t: &[u16], ls: usize) -> usize {
    t[ls..].iter().position(|&c| is_break(c)).map_or(t.len(), |k| ls + k)
}

/// The start of the next line after the break at `le` (CR LF, CR or LF).
fn next_line(t: &[u16], le: usize) -> usize {
    if t.get(le) == Some(&13) && t.get(le + 1) == Some(&10) {
        le + 2
    } else {
        (le + 1).min(t.len())
    }
}

/// The start of the line before the one that starts at `ls` (ls > 0).
fn prev_line(t: &[u16], ls: usize) -> usize {
    let mut k = ls;
    if k > 0 && t[k - 1] == 10 {
        k -= 1;
    }
    if k > 0 && t[k - 1] == 13 {
        k -= 1;
    }
    line_start(t, k)
}

const fn ch(c: u8) -> u16 {
    c as u16
}

fn is_word(c: u16) -> bool {
    c < 128 && ((c as u8).is_ascii_alphanumeric() || c == ch(b'_') || c == ch(b'$'))
}

/// One line [ls, le). `block`: a `/*` comment is open at its start. Returns
/// the same for the next line. Pushes spans only when `emit`.
fn lex_line(t: &[u16], ls: usize, le: usize, mut block: bool, out: &mut Vec<Span>, emit: bool) -> bool {
    let mut push = |s: usize, e: usize, role: u8| {
        if emit && e > s {
            out.push((s, e, role));
        }
    };
    let mut i = ls;
    let mut comment_from = ls;
    while i < le {
        if block {
            let mut j = i;
            while j + 1 < le && !(t[j] == ch(b'*') && t[j + 1] == ch(b'/')) {
                j += 1;
            }
            if j + 1 < le {
                push(comment_from, j + 2, COMMENT);
                block = false;
                i = j + 2;
            } else {
                push(comment_from, le, COMMENT);
                i = le;
            }
            continue;
        }
        let c = t[i];
        if c == ch(b'"') || c == ch(b'\'') {
            // A string to its closing quote (or the line end). A string before
            // ':' is a key; in a value, each escape gets the constant color.
            let mut escapes: Vec<(usize, usize)> = Vec::new();
            let mut j = i + 1;
            while j < le && t[j] != c {
                if t[j] == ch(b'\\') && j + 1 < le {
                    let n = if t[j + 1] == ch(b'u') { 6 } else { 2 };
                    let mut e = (j + n).min(le);
                    // A short \u escape must not eat the closing quote.
                    if let Some(q) = t[j + 2..e].iter().position(|&x| x == c) {
                        e = j + 2 + q;
                    }
                    escapes.push((j, e));
                    j = e;
                } else {
                    j += 1;
                }
            }
            let end = (j + 1).min(le);
            let mut k = end;
            while k < le && (t[k] == 32 || t[k] == 9) {
                k += 1;
            }
            if k < le && t[k] == ch(b':') {
                push(i, end, KEY);
            } else {
                let mut from = i;
                for (s, e) in escapes {
                    push(from, s, STRING);
                    push(s, e, CONSTANT);
                    from = e;
                }
                push(from, end, STRING);
            }
            i = end;
        } else if c == ch(b'-') || c == ch(b'+') || (ch(b'0')..=ch(b'9')).contains(&c) || (c == ch(b'.') && t.get(i + 1).is_some_and(|d| (ch(b'0')..=ch(b'9')).contains(d))) {
            let mut j = i + 1;
            while j < le && (is_word(t[j]) || t[j] == ch(b'.') || ((t[j] == ch(b'+') || t[j] == ch(b'-')) && (t[j - 1] | 32) == ch(b'e'))) {
                j += 1;
            }
            push(i, j, CONSTANT);
            i = j;
        } else if is_word(c) {
            let mut j = i;
            while j < le && is_word(t[j]) {
                j += 1;
            }
            let w = &t[i..j];
            let is = |s: &str| s.len() == w.len() && s.bytes().zip(w).all(|(a, &b)| a as u16 == b);
            if is("true") || is("false") || is("null") || is("NaN") || is("Infinity") {
                push(i, j, CONSTANT);
            } else {
                // JSON5 allows a bare key.
                let mut k = j;
                while k < le && (t[k] == 32 || t[k] == 9) {
                    k += 1;
                }
                if k < le && t[k] == ch(b':') {
                    push(i, j, KEY);
                }
            }
            i = j;
        } else if c == ch(b'/') && t.get(i + 1) == Some(&ch(b'/')) && i + 1 < le {
            push(i, le, COMMENT);
            i = le;
        } else if c == ch(b'/') && t.get(i + 1) == Some(&ch(b'*')) && i + 1 < le {
            comment_from = i;
            block = true;
            i += 2;
            // The search for the end starts after the opener: "/*/" is not closed.
            let mut j = i;
            while j + 1 < le && !(t[j] == ch(b'*') && t[j + 1] == ch(b'/')) {
                j += 1;
            }
            if j + 1 < le {
                push(comment_from, j + 2, COMMENT);
                block = false;
                i = j + 2;
            } else {
                push(comment_from, le, COMMENT);
                i = le;
            }
        } else {
            i += 1;
        }
        comment_from = i;
    }
    block
}

/// The colored spans of the lines that touch [from, to), in order. A line of
/// more than MAX_LINE units has none.
pub fn spans(t: &[u16], from: usize, to: usize) -> Vec<Span> {
    let from = from.min(t.len());
    let to = to.min(t.len()).max(from);
    let first = line_start(t, from);
    let mut block = false;
    // A block comment can open above the first line: find its state.
    let mut ls = first;
    for _ in 0..LOOKBACK_LINES {
        if ls == 0 {
            break;
        }
        ls = prev_line(t, ls);
    }
    if t[ls..first].windows(2).any(|w| w == [ch(b'/'), ch(b'*')]) {
        let mut scratch = Vec::new();
        while ls < first {
            let le = line_end(t, ls);
            if le - ls <= MAX_LINE {
                block = lex_line(t, ls, le, block, &mut scratch, false);
            }
            ls = next_line(t, le);
        }
    }
    let mut out = Vec::new();
    let mut ls = first;
    loop {
        let le = line_end(t, ls);
        if le - ls <= MAX_LINE {
            block = lex_line(t, ls, le, block, &mut out, true);
        }
        if le >= t.len() {
            break;
        }
        ls = next_line(t, le);
        if ls >= to {
            break;
        }
    }
    out.retain(|s| s.1 > from && s.0 < to);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    /// The role of the first span that starts at `needle`, with its text.
    fn role(src: &str, needle: &str) -> Option<(u8, String)> {
        let t = w(src);
        let at = src.find(needle).expect("needle") ;
        let at = src[..at].encode_utf16().count();
        spans(&t, 0, t.len()).into_iter().find(|s| s.0 == at).map(|(s, e, r)| (r, String::from_utf16_lossy(&t[s..e])))
    }

    #[test]
    fn a_short_unicode_escape_keeps_the_closing_quote() {
        let src = r#"{"a": "\u12", "b": 1}"#;
        assert_eq!(role(src, "\"b\""), Some((KEY, "\"b\"".into())));
        assert_eq!(role(src, "1}").map(|r| r.1), Some("1".into()));
    }

    #[test]
    fn keys_strings_numbers_and_literals_get_their_roles() {
        let src = r#"{"name": "x", "n": -1.5e+3, "ok": true, "no": false, "none": null}"#;
        assert_eq!(role(src, "\"name\""), Some((KEY, "\"name\"".into())));
        assert_eq!(role(src, "\"x\""), Some((STRING, "\"x\"".into())));
        assert_eq!(role(src, "-1.5e+3"), Some((CONSTANT, "-1.5e+3".into())));
        assert_eq!(role(src, "true"), Some((CONSTANT, "true".into())));
        assert_eq!(role(src, "false"), Some((CONSTANT, "false".into())));
        assert_eq!(role(src, "null"), Some((CONSTANT, "null".into())));
    }

    #[test]
    fn punctuation_and_white_space_stay_plain() {
        let t = w(r#"{ "a" : [1, 2] }"#);
        let covered: usize = spans(&t, 0, t.len()).iter().map(|s| s.1 - s.0).sum();
        assert_eq!(covered, 3 + 1 + 1); // "a", 1, 2
    }

    #[test]
    fn a_key_may_have_space_before_its_colon() {
        assert_eq!(role(r#"{"a" :1}"#, "\"a\"").map(|r| r.0), Some(KEY));
        assert_eq!(role("{\"a\"\t: 1}", "\"a\"").map(|r| r.0), Some(KEY));
    }

    #[test]
    fn escapes_in_a_value_get_the_constant_color() {
        let src = r#"{"k": "a\nb\u00e9c"}"#;
        assert_eq!(role(src, "\"a"), Some((STRING, "\"a".into())));
        assert_eq!(role(src, r"\n"), Some((CONSTANT, r"\n".into())));
        assert_eq!(role(src, "b"), Some((STRING, "b".into())));
        assert_eq!(role(src, r"\u00e9"), Some((CONSTANT, r"\u00e9".into())));
        assert_eq!(role(src, "c\""), Some((STRING, "c\"".into())));
    }

    #[test]
    fn an_escaped_quote_does_not_end_the_string() {
        assert_eq!(role(r#"["a\"b", 1]"#, "1").map(|r| r.0), Some(CONSTANT));
        assert_eq!(role(r#"["a\"b", 1]"#, r#"b""#).map(|r| r.0), Some(STRING));
    }

    #[test]
    fn comments_get_the_comment_color() {
        let src = "{\r\n  // line\r\n  \"a\": 1, /* inline */ \"b\": 2\r\n}";
        assert_eq!(role(src, "// line"), Some((COMMENT, "// line".into())));
        assert_eq!(role(src, "/* inline */"), Some((COMMENT, "/* inline */".into())));
        assert_eq!(role(src, "\"b\"").map(|r| r.0), Some(KEY));
    }

    #[test]
    fn a_block_comment_spans_lines() {
        let src = "/* one\r\ntwo \"x\": 1\r\nthree */ \"k\": 2";
        assert_eq!(role(src, "two"), Some((COMMENT, "two \"x\": 1".into())));
        assert_eq!(role(src, "three"), Some((COMMENT, "three */".into())));
        assert_eq!(role(src, "\"k\"").map(|r| r.0), Some(KEY));
    }

    #[test]
    fn a_block_comment_that_opens_above_the_view_is_found() {
        let mut src = String::from("/*\n");
        for _ in 0..50 {
            src.push_str("\"inside\": 1\n");
        }
        src.push_str("*/\n\"after\": 2\n");
        let t = w(&src);
        let last_inside = src.rfind("\"inside\"").unwrap();
        let s = spans(&t, last_inside, last_inside + 5);
        assert_eq!(s.first().map(|s| s.2), Some(COMMENT));
        let after = src.find("\"after\"").unwrap();
        assert_eq!(spans(&t, after, after + 1).first().map(|s| s.2), Some(KEY));
    }

    #[test]
    fn a_glob_in_a_string_opens_no_comment() {
        let src = "{\"include\": [\"src/**/*\"],\n\"next\": 1}";
        assert_eq!(role(src, "\"src/**/*\"").map(|r| r.0), Some(STRING));
        assert_eq!(role(src, "\"next\"").map(|r| r.0), Some(KEY));
    }

    #[test]
    fn an_open_string_ends_at_the_line_end() {
        let src = "{\"a\": \"open\n\"b\": 1}";
        assert_eq!(role(src, "\"open"), Some((STRING, "\"open".into())));
        assert_eq!(role(src, "\"b\"").map(|r| r.0), Some(KEY));
    }

    #[test]
    fn each_jsonl_line_lexes_alone() {
        let src = "{\"a\":1}\r\n{\"b\":\"x\"}\n{\"c\":null}\r{\"d\":2}";
        for k in ["\"a\"", "\"b\"", "\"c\"", "\"d\""] {
            assert_eq!(role(src, k).map(|r| r.0), Some(KEY), "{k}");
        }
        assert_eq!(role(src, "null").map(|r| r.0), Some(CONSTANT));
    }

    #[test]
    fn only_the_lines_that_touch_the_range_are_lexed() {
        let src = "{\"a\":1}\n{\"b\":2}\n{\"c\":3}\n";
        let t = w(src);
        let b = src.find("{\"b\"").unwrap();
        let s = spans(&t, b, b + 8);
        assert_eq!(s.len(), 2);
        assert!(s.iter().all(|s| s.0 >= b && s.1 <= b + 8));
    }

    #[test]
    fn a_line_longer_than_the_limit_stays_plain() {
        let mut src = String::from("{\"short\": 1}\n{");
        while src.len() < MAX_LINE + 100 {
            src.push_str("\"k\": 1, ");
        }
        src.push_str("\"z\": 2}\n{\"after\": 3}");
        let t = w(&src);
        let long_start = src.find("\n{").unwrap() + 1;
        let long_end = src.rfind('\n').unwrap();
        let s = spans(&t, 0, t.len());
        assert!(s.iter().all(|s| s.1 <= long_start || s.0 >= long_end), "no span inside the long line");
        assert_eq!(role(&src, "\"after\"").map(|r| r.0), Some(KEY));
        assert_eq!(role(&src, "\"short\"").map(|r| r.0), Some(KEY));
    }

    #[test]
    fn json5_bare_keys_and_special_numbers() {
        let src = "{key: 1, other: Infinity, n: NaN, h: 0x1F, d: .5}";
        assert_eq!(role(src, "key").map(|r| r.0), Some(KEY));
        assert_eq!(role(src, "Infinity").map(|r| r.0), Some(CONSTANT));
        assert_eq!(role(src, "0x1F"), Some((CONSTANT, "0x1F".into())));
        assert_eq!(role(src, ".5"), Some((CONSTANT, ".5".into())));
    }

    #[test]
    fn the_json_family_goes_by_file_name() {
        for p in [r"C:\a\b.json", "x.JSON", "rows.jsonl", "r.ndjson", "tsconfig.jsonc", "c.json5", "m.geojson", "x.har", "site.webmanifest", r"C:\p\.babelrc", ".eslintrc"] {
            assert!(is_json_family(p), "{p}");
        }
        for p in [r"C:\a\b.txt", "x.log", "a.md", "json", "x.json.bak", ".env", "a.ini", ""] {
            assert!(!is_json_family(p), "{p}");
        }
    }
}
