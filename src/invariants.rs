//! Property-based invariant tests and regression tests for historical bug fixes.
//! Uses a deterministic PRNG with zero external dependencies.
//! The bugs, the rules and the tests are in docs/dev/BUGS.md.
//!
//! `check` runs a rule on many generated inputs. When one fails, it makes the
//! input smaller as long as it still fails, then prints the seed and that input.

use crate::{encoding, frontmatter, json, lines, markdown, mdhtml, quick_open, syntax, undo};

/// Leave a rule with a message when the condition is false.
macro_rules! ensure {
    ($ok:expr, $($why:tt)+) => {{
        let ok: bool = $ok; // a name, so that clippy does not see a negated a <= b
        if !ok {
            return Err(format!($($why)+));
        }
    }};
}

mod editing;
mod open_bugs;
mod panes;
mod search;
mod store;
mod views;
mod words;

/// What a rule says about one input: Err = the rule is broken, and why.
pub(crate) type Rule = Result<(), String>;

pub(crate) fn same<T: PartialEq + std::fmt::Debug + ?Sized>(what: &str, got: &T, want: &T) -> Rule {
    ensure!(got == want, "{what}: got {got:?}, want {want:?}");
    Ok(())
}

/// One generated input: pieces of text, and numbers that the rule uses as it needs.
#[derive(Clone)]
pub(crate) struct Case {
    pub atoms: Vec<&'static str>,
    pub nums: Vec<usize>,
}

impl std::fmt::Debug for Case {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "text {:?}, numbers {:?}", self.text(), self.nums)
    }
}

/// The list without each half, each quarter, ... each single item.
fn without<T: Clone>(v: &[T]) -> Vec<Vec<T>> {
    let mut out = Vec::new();
    let mut size = v.len();
    while size > 0 {
        for at in (0..v.len()).step_by(size) {
            out.push([&v[..at], &v[(at + size).min(v.len())..]].concat());
        }
        size /= 2;
    }
    out
}

impl Case {
    pub fn text(&self) -> String { self.atoms.concat() }
    pub fn units(&self) -> Vec<u16> { w(&self.text()) }
    /// Number k. 0 when the smaller input lost it.
    pub fn n(&self, k: usize) -> usize { self.nums.get(k).copied().unwrap_or(0) }
    /// Number k as a caret place in `t`: never inside a surrogate pair or a CR LF.
    pub fn pos(&self, k: usize, t: &[u16]) -> usize {
        let p = self.n(k) % (t.len() + 1);
        if whole(t, p) { p } else { p - 1 }
    }
    /// Numbers 0 and 1 as a selection.
    fn sel(&self, t: &[u16]) -> (usize, usize) {
        let (a, b) = (self.pos(0, t), self.pos(1, t));
        (a.min(b), a.max(b))
    }
    fn smaller(&self) -> Vec<Case> {
        let mut out: Vec<Case> = without(&self.atoms).into_iter().map(|atoms| Case { atoms, nums: self.nums.clone() }).collect();
        out.extend(without(&self.nums).into_iter().map(|nums| Case { atoms: self.atoms.clone(), nums }));
        for (k, &n) in self.nums.iter().enumerate() {
            for less in [0, n / 2, n.saturating_sub(1)] {
                if less < n {
                    let mut c = self.clone();
                    c.nums[k] = less;
                    out.push(c);
                }
            }
        }
        out
    }
}

/// Run `rule` on `cases` inputs with up to `most` pieces of text and `nums` numbers.
/// A panic in the code under test counts as a broken rule.
pub(crate) fn check(seed: u64, cases: u64, atoms: &[&'static str], most: usize, nums: usize, rule: impl Fn(&Case) -> Rule) {
    let run = |c: &Case| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| rule(c))).unwrap_or_else(|p| {
            let text = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()));
            Err(format!("panic: {}", text.unwrap_or_default()))
        })
    };
    for k in 0..cases {
        let mut rng = Rng::new(seed + k);
        let count = if atoms.is_empty() { 0 } else { rng.usize(most + 1) };
        let atoms: Vec<&'static str> = (0..count).map(|_| *rng.pick(atoms)).collect();
        let nums: Vec<usize> = (0..nums).map(|_| rng.usize(1 << 16)).collect();
        let mut case = Case { atoms, nums };
        let Err(mut why) = run(&case) else { continue };
        let mut tries = 0;
        'smaller: loop {
            for c in case.smaller() {
                tries += 1;
                if tries > 400 {
                    break 'smaller;
                }
                if let Err(e) = run(&c) {
                    (case, why) = (c, e);
                    continue 'smaller;
                }
            }
            break;
        }
        panic!("seed {:#x}: {why}\nsmallest input: {case:?}", seed + k);
    }
}

/// The reference for lines: (content, line break) of each row. CR LF, LF and CR
/// end a row, and the text after the last break is a row too.
fn rows(t: &[u16]) -> Vec<(Vec<u16>, Vec<u16>)> {
    let mut out = vec![(Vec::new(), Vec::new())];
    for (i, &c) in t.iter().enumerate() {
        let row = out.last_mut().unwrap();
        match c {
            13 => {
                row.1.push(13);
                if t.get(i + 1) != Some(&10) {
                    out.push(Default::default());
                }
            }
            10 => {
                row.1.push(10);
                out.push(Default::default());
            }
            _ => row.0.push(c),
        }
    }
    out
}

const EOLS: [&[u16]; 3] = [&[13, 10], &[10], &[13]];

/// The same rows with one kind of line break.
fn with_eol(t: &[u16], eol: &[u16]) -> Vec<u16> {
    rows(t).into_iter().map(|r| r.0).collect::<Vec<_>>().join(eol)
}

/// `p` is in the text, and not inside a surrogate pair or a CR LF.
fn whole(t: &[u16], p: usize) -> bool {
    p == 0 || p == t.len() || (p < t.len()
        && (t[p - 1], t[p]) != (13, 10)
        && !((0xD800..0xDC00).contains(&t[p - 1]) && (0xDC00..0xE000).contains(&t[p])))
}

struct Rng(u64);
/// A test that uses the generator directly prints its state when it fails.
impl Drop for Rng {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("generator state {:#x}", self.0);
        }
    }
}
impl Rng {
    fn new(seed: u64) -> Self { Self(seed) }
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn usize(&mut self, bound: usize) -> usize {
        if bound == 0 { 0 } else { (self.next_u64() as usize) % bound }
    }
    fn pick<'a, T>(&mut self, slice: &'a [T]) -> &'a T { &slice[self.usize(slice.len())] }
}

fn w(s: &str) -> Vec<u16> { s.encode_utf16().collect() }

fn apply_line_edit(t: &[u16], e: &lines::Edit) -> Vec<u16> {
    let mut out = Vec::with_capacity(t.len() - (e.end - e.start) + e.with.len());
    out.extend_from_slice(&t[..e.start]);
    out.extend_from_slice(&e.with);
    out.extend_from_slice(&t[e.end..]);
    out
}

#[test]
fn prop_syntax_spans_strict_invariants_all_languages() {
    let kinds = [
        syntax::Kind::Json, syntax::Kind::Env, syntax::Kind::Ini, syntax::Kind::Toml,
        syntax::Kind::Properties, syntax::Kind::Yaml, syntax::Kind::Xml,
        syntax::Kind::Python, syntax::Kind::Rust, syntax::Kind::Js, syntax::Kind::CLike,
        syntax::Kind::Shell, syntax::Kind::Sql, syntax::Kind::Css,
    ];
    let atoms = [
        "\"", "'", "`", "\\\\", "\\u1", "\\u12\"x", "/*", "*/", "//", "#", ";", "!", "--",
        "<!--", "-->", "<![CDATA[", "]]>", "<tag a=\"1\">", "</tag>", "&amp;", "def ", "fn ",
        "class ", "SELECT ", "export ", "$VAR", "${A}", "@dec", "true", "false", "null", "123",
        "---", ":", "=", "[", "]", "{", "}", "\n", "\r\n", "\t", " ", "é", "😀", "'a",
    ];
    let mut rng = Rng::new(0x5A17_0001);
    for _ in 0..400 {
        let mut s = String::new();
        for _ in 0..(4 + rng.usize(24)) { s.push_str(rng.pick(&atoms)); }
        let t = w(&s);
        let from = rng.usize(t.len() + 1);
        let to = from + rng.usize(t.len() - from + 1);
        for &k in &kinds {
            let sp = syntax::spans(k, &t, from, to);
            let mut prev_end = 0usize;
            for &(a, b, role) in &sp {
                assert!(a < b, "{k:?}: empty span ({a}, {b}) in {s:?}");
                assert!(b <= t.len(), "{k:?}: OOB span ({a}, {b}) > {}", t.len());
                assert!(a >= prev_end, "{k:?}: overlapping/unsorted ({a}, {b}) after {prev_end}");
                assert!((1..=7).contains(&role), "{k:?}: invalid role {role}");
                assert!(b > from && a < to, "{k:?}: span ({a}, {b}) outside [{from}, {to})");
                prev_end = b;
            }
        }
    }
}

#[test]
fn prop_json_short_unicode_escape_never_eats_closing_quote() {
    let cases = [
        "{\"a\": \"\\u12\" , \"b\": 1}",
        "{\"a\": \"\\u\" , \"b\": true}",
        "{\"a\": \"\\u1\" , \"b\": null}",
        "{\"a\": \"\\u123\" , \"b\": \"ok\"}",
    ];
    for src in cases {
        let t = w(src);
        let sp = syntax::spans(syntax::Kind::Json, &t, 0, t.len());
        let b_pos = src.find("\"b\"").unwrap();
        let b_span = sp.iter().find(|&&(a, _, _)| a == b_pos);
        assert_eq!(b_span.map(|&(_, _, r)| r), Some(syntax::KEY), "failed on {src}");
    }
}

#[test]
fn prop_span_cache_matches_direct_lexing() {
    let src = "def f(x):\n    # comment\n    return x + 1\n".repeat(40);
    let t = w(&src);
    let mut cache = syntax::SpanCache::default();
    let mut rng = Rng::new(0xCACE_0002);
    for rev in 0..20u64 {
        let from = rng.usize(t.len());
        let to = (from + 1 + rng.usize(400)).min(t.len());
        let direct = syntax::spans(syntax::Kind::Python, &t, from, to);
        let cached1 = cache.get(rev, syntax::Kind::Python, &t, from, to).to_vec();
        let cached2 = cache.get(rev, syntax::Kind::Python, &t, from, to).to_vec();
        assert_eq!(direct, cached1);
        assert_eq!(direct, cached2);
    }
}

#[test]
fn prop_undo_redo_algebraic_roundtrip() {
    let mut rng = Rng::new(0x0D00_0003);
    let mut doc: Vec<u16> = w("initial text\r\nsecond line");
    let mut hist = undo::History::default();
    hist.reset();
    let mut saved = doc.clone();
    let mut shadow_stack: Vec<Vec<u16>> = vec![doc.clone()];
    let mut cursor = 0usize;
    let snippets = ["abc", " ", "\r\n", "1234", "é", "😀", "\t", "x"];
    for step in 0..300 {
        let action = rng.usize(10);
        if action < 5 {
            let before = doc.clone();
            let pos = rng.usize(doc.len() + 1);
            let del = rng.usize((doc.len() - pos).min(8) + 1);
            let ins = w(rng.pick(&snippets));
            let mut after = Vec::with_capacity(doc.len() - del + ins.len());
            after.extend_from_slice(&doc[..pos]);
            after.extend_from_slice(&ins);
            after.extend_from_slice(&doc[pos + del..]);
            if let Some(ch) = undo::diff(&before, &after) {
                hist.seal();
                hist.record(ch);
                doc = after;
                shadow_stack.truncate(cursor + 1);
                shadow_stack.push(doc.clone());
                cursor += 1;
            }
        } else if action < 7 && hist.can_undo() {
            if let Some(op) = hist.pop_undo() {
                let before = doc.clone();
                doc.splice(op.pos..op.pos + op.inserted.len(), op.removed.iter().copied());
                if let Some(inv) = undo::diff(&before, &doc) {
                    hist.undone(inv);
                }
                cursor -= 1;
                assert_eq!(doc, shadow_stack[cursor], "undo mismatch at step {step}");
            }
        } else if action < 9 && hist.can_redo() {
            if let Some(op) = hist.pop_redo() {
                let before = doc.clone();
                doc.splice(op.pos..op.pos + op.inserted.len(), op.removed.iter().copied());
                if let Some(inv) = undo::diff(&before, &doc) {
                    hist.redone(inv);
                }
                cursor += 1;
                assert_eq!(doc, shadow_stack[cursor], "redo mismatch at step {step}");
            }
        } else {
            hist.mark_saved();
            saved = doc.clone();
        }
        if !hist.modified() {
            assert_eq!(doc, saved, "!modified() diverged at step {step}");
        }
    }
}

#[test]
fn prop_encoding_roundtrip_and_bom_detection() {
    let mut rng = Rng::new(0xE4C0_0004);
    let chars = ['a', 'Z', '0', ' ', '\r', '\n', '\t', 'é', 'ñ', '中', '日', '😀', '🦀', '—'];
    let encs = [encoding::Encoding::Utf8, encoding::Encoding::Utf8Bom, encoding::Encoding::Utf16Le, encoding::Encoding::Utf16Be];
    for _ in 0..300 {
        let len = rng.usize(160);
        let s: String = (0..len).map(|_| *rng.pick(&chars)).collect();
        let u16s = w(&s);
        for &enc in &encs {
            let bytes = encoding::encode(&u16s, enc, false).expect("Unicode encode");
            assert_eq!(encoding::decode(&bytes, enc), u16s, "roundtrip {enc:?}");
            if enc != encoding::Encoding::Utf8 {
                assert_eq!(encoding::detect(&bytes), enc, "BOM detect {enc:?}");
            }
        }
    }
    for n in 1..100 {
        let ascii: Vec<u8> = (0..n).map(|i| b'a' + (i % 26) as u8).collect();
        assert_eq!(encoding::detect(&ascii), encoding::Encoding::Utf8, "short ASCII len={n}");
    }
}

#[test]
fn prop_json_format_idempotent_and_safe() {
    let mut rng = Rng::new(0x1504_0005);
    for src in [
        r#"{"a":1,"b":[true,false,null,"hi\n\"x\""],"c":{"nested":[]}}"#,
        r#"[{"id":1,"name":"alpha"},{"id":2,"name":"beta"}]"#,
        r#"{"empty":{},"arr":[1,2,3],"neg":-42.5e2}"#,
    ] {
        let u16s = w(src);
        let once = json::format(&u16s, &[13, 10]).expect("valid JSON");
        let twice = json::format(&once, &[13, 10]).expect("idempotent");
        assert_eq!(once, twice);
    }
    let toks = ["{", "}", "[", "]", ":", ",", "\"a\"", "1", "true", "null", "\\", "x"];
    for _ in 0..300 {
        let s: String = (0..rng.usize(30)).map(|_| *rng.pick(&toks)).collect();
        let u16s = w(&s);
        match json::format(&u16s, &[13, 10]) {
            Ok(f) => assert_eq!(f, json::format(&f, &[13, 10]).expect("reformat")),
            Err(json::Error::At(at)) => assert!(at <= u16s.len(), "error pos {at} > {}", u16s.len()),
            Err(json::Error::TooBig) => {}
        }
    }
}

#[test]
fn prop_lines_indent_outdent_duplicate_and_brackets() {
    let mut rng = Rng::new(0x114E_0006);
    let words = ["alpha", "(beta)", "    [four]", "\t{tab}", "", "x"];
    for _ in 0..200 {
        let src: String = (0..(1 + rng.usize(8))).map(|_| *rng.pick(&words)).collect::<Vec<_>>().join("\r\n");
        let t = w(&src);
        let a = rng.usize(t.len() + 1);
        let b = a + rng.usize(t.len() - a + 1);
        let dup = lines::duplicate(&t, a, b);
        let dup_t = apply_line_edit(&t, &dup);
        assert!(dup_t.len() >= t.len() && dup.sel.0 <= dup.sel.1 && dup.sel.1 <= dup_t.len());
        if let Some(ind) = lines::indent(&t, a, b, &[32, 32, 32, 32], false, 8) {
            let ind_t = apply_line_edit(&t, &ind);
            assert!(ind.sel.0 <= ind.sel.1 && ind.sel.1 <= ind_t.len());
            if let Some(out) = lines::indent(&ind_t, ind.sel.0, ind.sel.1, &[32, 32, 32, 32], true, 8) {
                let out_t = apply_line_edit(&ind_t, &out);
                assert!(out.sel.0 <= out.sel.1 && out.sel.1 <= out_t.len());
            }
        }
        // Bracket matching invariant: both indices are in bounds and distinct.
        if let Some((p, q)) = lines::match_bracket(&t, a) {
            assert!(p < t.len() && q < t.len() && p != q);
        }
    }
}

#[test]
fn prop_quick_open_ranking_and_bounds() {
    let mut rng = Rng::new(0x0900_0007);
    let mut files = Vec::new();
    for d in ["src", "src/app", "tests/ui", "docs", "scripts", "installer"] {
        for n in ["main.rs", "syntax.rs", "app.rs", "README.md", "smoke.ps1", "package.ps1", "RENotepad.iss"] {
            files.push(format!("{d}/{n}"));
        }
    }
    for q in ["", "app.rs", "SYNTAX", "smk", "pkg", "readme", "iss", "src/app/app", "zzzzzz"] {
        let limit = 1 + rng.usize(15);
        let res = quick_open::filter_files(&files, q, limit);
        assert!(res.len() <= limit);
        for &item in &res {
            assert!(quick_open::fuzzy_score(q, item).is_some());
        }
    }
    assert!(quick_open::fuzzy_score("app.rs", "src/app/app.rs").unwrap() > quick_open::fuzzy_score("app.rs", "src/app/app.rs.bak").unwrap());
}

#[test]
fn prop_markdown_rtf_braces_always_balanced() {
    let mut rng = Rng::new(0xAD00_0008);
    let frags = [
        "# Heading\n", "## Sub\n", "**bold** ", "*em* ", "`code` ", "```py\ndef f(): return {1: 2}\n```\n",
        "- [x] item\n", "> quote {braces} \\backslash\n", "| a | b |\n|---|---|\n| 1 | 2 |\n",
        "---\ntitle: Test\ntags: [a, b]\n---\n", "<details><summary>Hi</summary>Body</details>\n",
        "&amp; &lt; &#123; &&&& ", "[link](https://example.com) ",
    ];
    let opts = markdown::Options { width: 9000, toggled_details: &[], picture: &|_| None, code_char: 110.0 };
    for _ in 0..80 {
        let mut md = String::new();
        for _ in 0..(2 + rng.usize(12)) { md.push_str(rng.pick(&frags)); }
        let _ = frontmatter::parse(&md);
        let _ = mdhtml::decode_entities(&md);
        let rtf = markdown::to_rtf(&md, &markdown::tests::C, &opts);
        let mut depth: i32 = 0;
        let bytes = rtf.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'\\' { i += 2; continue; }
            if bytes[i] == b'{' { depth += 1; } else if bytes[i] == b'}' { depth -= 1; assert!(depth >= 0); }
            i += 1;
        }
        assert_eq!(depth, 0, "RTF unbalanced braces");
    }
}

/// Historical bug-hunt regression (645c279): NUL bytes in files never truncate
/// the decoded UTF-16 buffer.
#[test]
fn prop_bug_hunt_encoding_nul_never_truncates() {
    let mut rng = Rng::new(0x645C_0279);
    for _ in 0..100 {
        let len = 4 + rng.usize(40);
        let mut bytes = Vec::with_capacity(len);
        for _ in 0..len {
            bytes.push(if rng.usize(5) == 0 { 0 } else { b'a' + (rng.usize(26) as u8) });
        }
        let u16s = encoding::decode(&bytes, encoding::Encoding::Utf8);
        assert_eq!(u16s.len(), bytes.len(), "NUL byte truncated decoded text");
    }
}

/// Historical bug-hunt regression (4d8db56): a TOML array row like `[3]` without
/// a trailing comma inside an open array must not color as a table header.
#[test]
fn prop_bug_hunt_toml_array_no_comma_not_table() {
    let mut rng = Rng::new(0x4D8D_B560);
    for _ in 0..80 {
        let n = 1 + rng.usize(999);
        let row = format!("[{n}]");
        let src = format!("matrix = [\r\n  [1, 2],\r\n  {row}\r\n]\r\n");
        let t = w(&src);
        let row_pos = src.find(&row).unwrap();
        let spans = syntax::spans(syntax::Kind::Toml, &t, 0, t.len());
        let row_end = row_pos + row.len();
        for &(a, b, role) in &spans {
            if a >= row_pos && b <= row_end {
                assert_ne!(role, syntax::ENTITY, "TOML array row {row} miscolored as table header");
            }
        }
    }
}

/// Historical bug-hunt regressions (24c9ea2, 645c279): non-ASCII bare-URL scan,
/// unclosed <pre>, <details open>, </details> in table cells, huge <ol start>,
/// &nbsp; spacers, deep front matter nesting, and linear-time & entity decoding.
#[test]
fn prop_bug_hunt_markdown_and_frontmatter_regressions() {
    let mut rng = Rng::new(0x24C9_EA20);
    let cases = [
        "Caf\u{00e9}. na\u{00ef}ve. \u{65e5}\u{672c}\u{8a9e}.com https://example.com\n",
        "<details open><summary>Hi</summary>\n\n| a | b |\n|---|---|\n| </details> | x |\n\n</details>\n",
        "<pre>unclosed code block\nstill here\n",
        "<ol start=\"999999999999\"><li>item</li></ol>\n",
        "<p>&nbsp;</p>\n\nHello&nbsp;world\n",
        "---\ntitle: >\n  line one\n\n  line two\n---\nBody\n",
    ];
    let opts = markdown::Options { width: 9000, toggled_details: &[], picture: &|_| None, code_char: 110.0 };
    for src in cases {
        let rtf = markdown::to_rtf(src, &markdown::tests::C, &opts);
        let bytes = rtf.as_bytes();
        assert!(bytes.starts_with(b"{\\rtf1"));
        let mut depth = 0i32;
        let mut i = 0;
        while i < bytes.len() {
            match bytes[i] {
                b'\\' => i += 2,
                b'{' => { depth += 1; i += 1; }
                b'}' => { depth -= 1; assert!(depth >= 0); i += 1; }
                _ => i += 1,
            }
        }
        assert_eq!(depth, 0, "unbalanced RTF for case: {src}");
    }
    let mut deep = String::from("---\n");
    for d in 0..120 {
        for _ in 0..d { deep.push_str("  "); }
        deep.push_str("a:\n");
    }
    deep.push_str("---\n");
    let _ = frontmatter::parse(&deep);
    let amps = "&".repeat(4000 + rng.usize(1000));
    assert_eq!(mdhtml::decode_entities(&amps), amps);
}

/// Property test for undo coalescing (single-char typing, backspace, delete):
/// even with coalesced steps, full undo restores the initial document and full redo restores the final.
#[test]
fn prop_undo_coalescing_roundtrip() {
    let mut rng = Rng::new(0x00D0_C0A1);
    for _ in 0..30 {
        let initial = w("hello world");
        let mut doc = initial.clone();
        let mut hist = undo::History::default();
        hist.reset();
        let mut caret = doc.len();
        for _ in 0..40 {
            let before = doc.clone();
            match rng.usize(4) {
                0..=1 => {
                    let ch = [b'a' as u16, b'b' as u16, b' ' as u16, b'1' as u16][rng.usize(4)];
                    doc.insert(caret, ch);
                    caret += 1;
                }
                2 if caret > 0 => {
                    caret -= 1;
                    doc.remove(caret);
                }
                _ if caret < doc.len() => {
                    doc.remove(caret);
                }
                _ => {
                    caret = rng.usize(doc.len() + 1);
                    hist.caret_moved(caret);
                    continue;
                }
            }
            if let Some(ch) = undo::diff(&before, &doc) {
                hist.record(ch);
            }
        }
        let final_doc = doc.clone();
        while let Some(op) = hist.pop_undo() {
            let before = doc.clone();
            doc.splice(op.pos..op.pos + op.inserted.len(), op.removed.iter().copied());
            if let Some(inv) = undo::diff(&before, &doc) {
                hist.undone(inv);
            }
        }
        assert_eq!(doc, initial, "coalesced undo did not restore initial doc");
        assert!(!hist.modified(), "after full undo to initial, modified() should be false");
        while let Some(op) = hist.pop_redo() {
            let before = doc.clone();
            doc.splice(op.pos..op.pos + op.inserted.len(), op.removed.iter().copied());
            if let Some(inv) = undo::diff(&before, &doc) {
                hist.redone(inv);
            }
        }
        assert_eq!(doc, final_doc, "coalesced redo did not restore final doc");
    }
}
