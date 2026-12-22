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
