//! View › Show arrows: which typed characters the editor draws as an arrow.
//! Pure text rules; `app/paint.rs` measures and draws. The text never changes.

/// A run of these characters is an arrow only as a whole.
fn is_part(c: u16) -> bool {
    matches!(c, 0x2D | 0x3C..=0x3E) // - < = >
}

/// The longest arrow, in characters.
const MAX: usize = 4;

/// How many different arrows there are: `Arrow::index` is below it.
pub const COUNT: usize = 9;

/// A typed arrow at `start..end` of the text.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Arrow {
    pub start: usize,
    pub end: usize,
    pub index: usize,
    pub glyph: u16,
}

/// The arrow of a full run. `comment_end`: `-->` ends a comment and stays typed.
fn arrow_of(run: &[u16], comment_end: bool) -> Option<(usize, u16)> {
    let mut b = [0u8; MAX];
    for (d, &c) in b.iter_mut().zip(run) {
        *d = c as u8;
    }
    Some(match &b[..run.len().min(MAX)] {
        b"->" => (0, 0x2192),
        b"<-" => (1, 0x2190),
        b"=>" => (2, 0x21D2),
        b"<->" => (3, 0x2194),
        b"<=>" => (4, 0x21D4),
        b"-->" if !comment_end => (5, 0x27F6),
        b"<--" => (6, 0x27F5),
        b"==>" => (7, 0x27F9),
        b"<==>" => (8, 0x27FA),
        _ => return None,
    })
}

/// The first arrow that starts at or after `from` and ends at or before `to`.
/// The characters outside the range still count as neighbors.
pub fn next(t: &[u16], from: usize, to: usize, comment_end: bool) -> Option<Arrow> {
    let to = to.min(t.len());
    let mut i = from;
    while i < to {
        if !is_part(t[i]) {
            i += 1;
            continue;
        }
        let start = i;
        while i < t.len() && i - start <= MAX && is_part(t[i]) {
            i += 1;
        }
        let end = i;
        if end <= to && end - start <= MAX && (start == 0 || !is_part(t[start - 1])) {
            if let Some((index, glyph)) = arrow_of(&t[start..end], comment_end) {
                return Some(Arrow { start, end, index, glyph });
            }
        }
        while i < to && is_part(t[i]) {
            i += 1;
        }
    }
    None
}

/// The arrow that the caret position `c` is in or at the edge of.
pub fn touching(t: &[u16], c: usize, comment_end: bool) -> Option<Arrow> {
    let mut start = c.min(t.len());
    while start > 0 && c - start <= MAX && is_part(t[start - 1]) {
        start -= 1;
    }
    next(t, start, start + MAX, comment_end).filter(|a| a.start == start)
}

/// `-->` ends a comment in this file: HTML, XML and Markdown.
pub fn has_comment_end(path: &str) -> bool {
    let ext = std::path::Path::new(path).extension().map(|e| e.to_string_lossy().to_ascii_lowercase());
    crate::markdown::is_markdown(path) || crate::syntax::kind(path) == Some(crate::syntax::Kind::Xml) || matches!(ext.as_deref(), Some("xhtml" | "shtml" | "xsl" | "xslt" | "xsd" | "vue"))
}

/// The text has a right-to-left letter: the control can show its characters in
/// another order, so an arrow there stays as typed.
pub fn has_rtl(t: &[u16]) -> bool {
    t.iter().any(|&c| matches!(c, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    /// The text as it shows: each arrow as its glyph.
    fn shown(s: &str, comment_end: bool) -> String {
        let t = w(s);
        let (mut out, mut i) = (Vec::new(), 0);
        while let Some(a) = next(&t, i, t.len(), comment_end) {
            out.extend_from_slice(&t[i..a.start]);
            out.push(a.glyph);
            i = a.end;
        }
        out.extend_from_slice(&t[i..]);
        String::from_utf16(&out).unwrap()
    }

    #[test]
    fn each_typed_arrow_has_its_glyph() {
        assert_eq!(shown("-> <- => <-> <=> --> <-- ==> <==>", false), "→ ← ⇒ ↔ ⇔ ⟶ ⟵ ⟹ ⟺");
        // Letters and other punctuation are no neighbors that matter.
        assert_eq!(shown("p->x|a=>(b)", false), "p→x|a⇒(b)");
    }

    #[test]
    fn only_a_full_run_is_an_arrow() {
        for s in ["---->", "--->", "<!--", ">=>", "<=", ">=", "<=<", "<-->", "->>", "=->", "==", "--", "<>", "-", "a <= b >= c", "-----", "====>"] {
            assert_eq!(shown(s, false), s);
        }
    }

    #[test]
    fn a_comment_end_stays_typed_and_the_other_arrows_do_not() {
        assert_eq!(shown("<!-- a --> b -> c <-- d", true), "<!-- a --> b → c ⟵ d");
        for p in ["a.md", "a.markdown", "A.HTML", "a.htm", "a.xml", "a.svg", "a.xhtml", "a.vue"] {
            assert!(has_comment_end(p), "{p}");
        }
        for p in ["a.txt", "a.rs", "a", "md"] {
            assert!(!has_comment_end(p), "{p}");
        }
    }

    /// A row can end inside a run (word wrap in a long word): no half arrow.
    #[test]
    fn a_range_that_cuts_a_run_has_no_arrow() {
        let t = w("a-->b");
        for (from, to) in [(0, 2), (0, 3), (2, 5), (3, 5)] {
            assert_eq!(next(&t, from, to, false), None, "{from}..{to}");
        }
        assert_eq!(next(&t, 1, 4, false).map(|a| (a.start, a.end)), Some((1, 4)));
        assert_eq!(next(&t, 0, 99, false).map(|a| (a.start, a.end)), Some((1, 4)));
        assert_eq!(next(&w("-->"), 1, 3, false), None);
    }

    #[test]
    fn the_caret_touches_an_arrow_inside_and_at_both_edges() {
        let t = w("ab --> cd");
        let at: Vec<bool> = (0..=t.len() + 1).map(|c| touching(&t, c, false).is_some()).collect();
        assert_eq!(at, [false, false, false, true, true, true, true, false, false, false, false]);
        assert_eq!(touching(&t, 4, false).map(|a| a.start), Some(3));
        let long = w("---->");
        assert!((0..=5).all(|c| touching(&long, c, false).is_none()));
        assert_eq!(touching(&w("<==>"), 4, false).map(|a| a.start), Some(0));
        assert_eq!(touching(&[], 0, false), None);
    }

    #[test]
    fn right_to_left_letters_are_found() {
        assert!(has_rtl(&w("a א -> b")) && has_rtl(&w("ا")));
        assert!(!has_rtl(&w("a -> 中文 é")));
    }
}
