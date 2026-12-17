//! Native Org-mode (.org) support: file detection, lossless UTF-16 outlining
//! edits (TODO cycling, heading promote/demote, line movement), and Org-to-Markdown
//! conversion for the RichEdit preview pipeline.

use std::path::Path;

/// True when `path` has a `.org` extension (case-insensitive).
pub fn is_org(path: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("org"))
}

fn is_break(c: u16) -> bool {
    c == 10 || c == 13
}

fn line_bounds(t: &[u16], pos: usize) -> (usize, usize) {
    let p = pos.min(t.len());
    let ls = t[..p].iter().rposition(|&c| is_break(c)).map_or(0, |k| k + 1);
    let le = t[ls..].iter().position(|&c| is_break(c)).map_or(t.len(), |k| ls + k);
    (ls, le)
}

fn next_line_start(t: &[u16], le: usize) -> usize {
    if t.get(le) == Some(&13) && t.get(le + 1) == Some(&10) {
        le + 2
    } else if le < t.len() {
        le + 1
    } else {
        t.len()
    }
}

fn prev_line_bounds(t: &[u16], ls: usize) -> Option<(usize, usize)> {
    if ls == 0 {
        return None;
    }
    let mut pe = ls;
    if pe > 0 && t[pe - 1] == 10 {
        pe -= 1;
    }
    if pe > 0 && t[pe - 1] == 13 {
        pe -= 1;
    }
    let ps = t[..pe].iter().rposition(|&c| is_break(c)).map_or(0, |k| k + 1);
    Some((ps, pe))
}

/// Number of leading `*` characters if the line is an Org heading (`*+ `).
pub fn heading_stars(line: &[u16]) -> usize {
    let n = line.iter().take_while(|&&c| c == b'*' as u16).count();
    if n > 0 && line.get(n) == Some(&(b' ' as u16)) {
        n
    } else {
        0
    }
}

fn starts_with_ascii(slice: &[u16], word: &str) -> bool {
    slice.len() >= word.len()
        && word.bytes().zip(slice.iter()).all(|(a, &b)| b == a as u16)
}

/// Cycle the TODO keyword on an Org heading line: `None -> TODO -> DONE -> None`.
/// Returns `(replace_start, replace_end, replacement_utf16, new_caret)`.
pub fn cycle_todo(text: &[u16], caret: usize) -> Option<(usize, usize, Vec<u16>, usize)> {
    let (ls, le) = line_bounds(text, caret);
    let line = &text[ls..le];
    let stars = heading_stars(line);
    if stars == 0 {
        return None;
    }
    let after_stars = stars + 1; // index of first char after "*+ "
    let rest = &line[after_stars..];
    let caret_in_line = caret.clamp(ls, le) - ls;

    let mut out = Vec::with_capacity(line.len() + 6);
    out.extend_from_slice(&line[..after_stars]);

    let new_caret_in_line = if starts_with_ascii(rest, "TODO")
        && (rest.len() == 4 || rest[4] == b' ' as u16)
    {
        // TODO -> DONE (same length)
        out.extend("DONE".encode_utf16());
        out.extend_from_slice(&rest[4..]);
        caret_in_line
    } else if starts_with_ascii(rest, "DONE")
        && (rest.len() == 4 || rest[4] == b' ' as u16)
    {
        // DONE -> None
        let drop = if rest.len() > 4 { 5 } else { 4 };
        out.extend_from_slice(&rest[drop..]);
        if caret_in_line <= after_stars {
            caret_in_line
        } else {
            caret_in_line.saturating_sub(drop).max(after_stars)
        }
    } else {
        // None -> TODO
        out.extend("TODO".encode_utf16());
        if !rest.is_empty() {
            out.push(b' ' as u16);
        }
        out.extend_from_slice(rest);
        let added = if rest.is_empty() { 4 } else { 5 };
        if caret_in_line >= after_stars {
            caret_in_line + added
        } else {
            caret_in_line
        }
    };

    Some((ls, le, out, ls + new_caret_in_line))
}

/// Promote (`demote = false`) or demote (`demote = true`) an Org heading line
/// by removing or adding one leading `*`.
pub fn promote_demote_heading(
    text: &[u16],
    caret: usize,
    demote: bool,
) -> Option<(usize, usize, Vec<u16>, usize)> {
    let (ls, le) = line_bounds(text, caret);
    let line = &text[ls..le];
    let stars = heading_stars(line);
    if stars == 0 {
        return None;
    }
    if demote {
        let mut out = Vec::with_capacity(line.len() + 1);
        out.push(b'*' as u16);
        out.extend_from_slice(line);
        Some((ls, le, out, caret.clamp(ls, le) + 1))
    } else {
        if stars < 2 {
            return None;
        }
        let out = line[1..].to_vec();
        let new_caret = caret.clamp(ls, le).saturating_sub(1).max(ls);
        Some((ls, le, out, new_caret))
    }
}

/// Move the current line up (`down = false`) or down (`down = true`) by swapping
/// with its adjacent line while preserving exact line endings.
pub fn move_line(text: &[u16], caret: usize, down: bool) -> Option<(usize, usize, Vec<u16>, usize)> {
    let (ls, le) = line_bounds(text, caret);
    let col = caret.clamp(ls, le) - ls;
    if !down {
        let (ps, pe) = prev_line_bounds(text, ls)?;
        let brk = &text[pe..ls];
        let cur = &text[ls..le];
        let prev = &text[ps..pe];
        let mut out = Vec::with_capacity(cur.len() + brk.len() + prev.len());
        out.extend_from_slice(cur);
        out.extend_from_slice(brk);
        out.extend_from_slice(prev);
        let new_caret = ps + col.min(cur.len());
        Some((ps, le, out, new_caret))
    } else {
        if le >= text.len() {
            return None;
        }
        let ns = next_line_start(text, le);
        let (_, ne) = line_bounds(text, ns);
        let brk = &text[le..ns];
        let cur = &text[ls..le];
        let next = &text[ns..ne];
        let mut out = Vec::with_capacity(next.len() + brk.len() + cur.len());
        out.extend_from_slice(next);
        out.extend_from_slice(brk);
        out.extend_from_slice(cur);
        let new_caret = ls + next.len() + brk.len() + col.min(cur.len());
        Some((ls, ne, out, new_caret))
    }
}

// ------------------------------------------------------------ Org -> Markdown / RTF preview

/// Convert an Org-mode document into GitHub-Flavored Markdown for the RichEdit preview.
pub fn to_markdown(org: &str) -> String {
    let mut out = String::with_capacity(org.len() + 64);
    let mut in_src = false;
    let mut in_quote = false;
    let mut in_example = false;

    for raw_line in org.lines() {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let trimmed = line.trim_start();
        let upper = trimmed.to_ascii_uppercase();

        if in_src {
            if upper.starts_with("#+END_SRC") {
                out.push_str("```\n\n");
                in_src = false;
            } else {
                out.push_str(line);
                out.push('\n');
            }
            continue;
        }
        if in_example {
            if upper.starts_with("#+END_EXAMPLE") {
                out.push_str("```\n\n");
                in_example = false;
            } else {
                out.push_str(line);
                out.push('\n');
            }
            continue;
        }
        if in_quote {
            if upper.starts_with("#+END_QUOTE") {
                out.push('\n');
                in_quote = false;
            } else {
                out.push_str("> ");
                out.push_str(&convert_inline(line));
                out.push('\n');
            }
            continue;
        }

        // Directives: #+TITLE, #+AUTHOR, #+DATE, #+BEGIN_SRC, #+BEGIN_QUOTE, #+BEGIN_EXAMPLE
        if upper.starts_with("#+BEGIN_SRC") {
            let lang = trimmed[11..].split_whitespace().next().unwrap_or("");
            out.push_str("```");
            out.push_str(lang);
            out.push('\n');
            in_src = true;
            continue;
        }
        if upper.starts_with("#+BEGIN_EXAMPLE") {
            out.push_str("```\n");
            in_example = true;
            continue;
        }
        if upper.starts_with("#+BEGIN_QUOTE") {
            in_quote = true;
            continue;
        }
        if upper.starts_with("#+TITLE:") {
            let title = trimmed[8..].trim();
            if !title.is_empty() {
                out.push_str("# ");
                out.push_str(&convert_inline(title));
                out.push_str("\n\n");
            }
            continue;
        }
        if upper.starts_with("#+AUTHOR:") {
            let v = trimmed[9..].trim();
            if !v.is_empty() {
                out.push('*');
                out.push_str(v);
                out.push_str("*\n\n");
            }
            continue;
        }
        if upper.starts_with("#+DATE:") {
            let v = trimmed[7..].trim();
            if !v.is_empty() {
                out.push('`');
                out.push_str(v);
                out.push_str("`\n\n");
            }
            continue;
        }
        if trimmed.starts_with("#+") {
            continue;
        }
        if trimmed == "#" || trimmed.starts_with("# ") {
            continue;
        }

        // Headings: *+ Heading
        let stars = line.bytes().take_while(|&b| b == b'*').count();
        if stars > 0 && line.as_bytes().get(stars) == Some(&b' ') {
            let level = stars.min(6);
            for _ in 0..level {
                out.push('#');
            }
            out.push(' ');
            let mut body = line[stars + 1..].trim();
            if let Some(rest) = body.strip_prefix("TODO").filter(|r| r.is_empty() || r.starts_with(' ')) {
                out.push_str("`TODO` ");
                body = rest.trim_start();
            } else if let Some(rest) = body.strip_prefix("DONE").filter(|r| r.is_empty() || r.starts_with(' ')) {
                out.push_str("`DONE` ");
                body = rest.trim_start();
            }
            // Split trailing :tag1:tag2: if present
            let (title_part, tags_part) = split_trailing_tags(body);
            out.push_str(&convert_inline(title_part));
            if let Some(tags) = tags_part {
                out.push_str(" `");
                out.push_str(tags);
                out.push('`');
            }
            out.push_str("\n\n");
            continue;
        }

        // Tables: convert |---+---| separator to |---|---|
        if trimmed.starts_with('|') {
            if is_org_table_sep(trimmed) {
                let converted: String = trimmed
                    .chars()
                    .map(|c| if c == '+' { '|' } else { c })
                    .collect();
                out.push_str(&converted);
                out.push('\n');
            } else {
                out.push_str(&convert_inline(line));
                out.push('\n');
            }
            continue;
        }

        // Horizontal rule: 5+ hyphens
        if trimmed.len() >= 5 && trimmed.bytes().all(|b| b == b'-') {
            out.push_str("---\n\n");
            continue;
        }

        // List checkboxes: - [X] / + [X] -> - [x]
        if let Some(converted_cb) = convert_checkbox_line(line) {
            out.push_str(&converted_cb);
            out.push('\n');
            continue;
        }

        out.push_str(&convert_inline(line));
        out.push('\n');
    }

    if in_src || in_example {
        out.push_str("```\n");
    }
    out
}

/// Convert an Org-mode document directly into RTF for the RichEdit preview.
#[allow(dead_code)]
pub fn to_rtf(org: &str, c: &crate::markdown::Colors, opt: &crate::markdown::Options) -> String {
    crate::markdown::to_rtf(&to_markdown(org), c, opt)
}

fn is_org_table_sep(trimmed: &str) -> bool {
    trimmed.starts_with("|-")
        && trimmed.bytes().all(|b| matches!(b, b'|' | b'-' | b'+' | b' '))
}

fn split_trailing_tags(s: &str) -> (&str, Option<&str>) {
    let trimmed = s.trim_end();
    if !trimmed.ends_with(':') {
        return (trimmed, None);
    }
    let Some(ws) = trimmed.rfind(|c: char| c.is_ascii_whitespace()) else {
        return (trimmed, None);
    };
    let candidate = &trimmed[ws + 1..];
    if candidate.len() >= 3
        && candidate.starts_with(':')
        && candidate.ends_with(':')
        && candidate.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'@' | b'#' | b'%'))
    {
        (trimmed[..ws].trim_end(), Some(candidate))
    } else {
        (trimmed, None)
    }
}

fn convert_checkbox_line(line: &str) -> Option<String> {
    let indent_len = line.len() - line.trim_start().len();
    let rest = &line[indent_len..];
    let after_bullet = rest.strip_prefix("- ").or_else(|| rest.strip_prefix("+ "))?;
    if let Some(tail) = after_bullet.strip_prefix("[X] ").or_else(|| after_bullet.strip_prefix("[x] ")) {
        return Some(format!("{}- [x] {}", &line[..indent_len], convert_inline(tail)));
    }
    if let Some(tail) = after_bullet.strip_prefix("[ ] ") {
        return Some(format!("{}- [ ] {}", &line[..indent_len], convert_inline(tail)));
    }
    if let Some(tail) = after_bullet.strip_prefix("[-] ") {
        return Some(format!("{}- [ ] {}", &line[..indent_len], convert_inline(tail)));
    }
    None
}

fn is_pre_boundary(prev: Option<u8>) -> bool {
    match prev {
        None => true,
        Some(b) => b.is_ascii_whitespace() || matches!(b, b'(' | b'[' | b'{' | b'"' | b'\'' | b'|'),
    }
}

fn is_post_boundary(next: Option<u8>) -> bool {
    match next {
        None => true,
        Some(b) => b.is_ascii_whitespace() || matches!(b, b'.' | b',' | b';' | b':' | b'!' | b'?' | b')' | b']' | b'}' | b'"' | b'\'' | b'|'),
    }
}

fn looks_like_timestamp(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 10
        && b[0..4].iter().all(u8::is_ascii_digit)
        && b[4] == b'-'
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[7] == b'-'
        && b[8..10].iter().all(u8::is_ascii_digit)
}

fn convert_inline(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len() + 16);
    let mut i = 0;
    // Once no `]]` remains at or after `no_link_from`, no later `[[` on
    // this line can close either: searching to EOL per `[[` is O(n^2).
    let mut no_link_from: Option<usize> = None;
    while i < b.len() {
        // Links: [[url][desc]] or [[url]]
        if b[i] == b'[' && b.get(i + 1) == Some(&b'[') && no_link_from.is_none_or(|from| i + 2 < from) {
            if let Some(rel_end) = s[i + 2..].find("]]") {
                let inner = &s[i + 2..i + 2 + rel_end];
                if let Some(sep) = inner.find("][") {
                    let url = &inner[..sep];
                    let desc = &inner[sep + 2..];
                    out.push('[');
                    out.push_str(desc);
                    out.push_str("](");
                    out.push_str(url);
                    out.push(')');
                } else {
                    out.push('[');
                    out.push_str(inner);
                    out.push_str("](");
                    out.push_str(inner);
                    out.push(')');
                }
                i += rel_end + 4;
                continue;
            }
            no_link_from = Some(i + 2);
        }

        // Active / inactive timestamps: <YYYY-MM-DD ...> or [YYYY-MM-DD ...]
        if (b[i] == b'<' || b[i] == b'[') && i + 11 < b.len() {
            let close = if b[i] == b'<' { b'>' } else { b']' };
            if looks_like_timestamp(&s[i + 1..]) {
                if let Some(rel_end) = s[i + 1..].find(close as char) {
                    out.push('`');
                    out.push_str(&s[i + 1..i + 1 + rel_end]);
                    out.push('`');
                    i += rel_end + 2;
                    continue;
                }
            }
        }

        // Inline code/verbatim: ~code~ or =verbatim=
        if (b[i] == b'~' || b[i] == b'=') && is_pre_boundary(i.checked_sub(1).map(|k| b[k])) {
            let delim = b[i];
            if let Some(rel_end) = s[i + 1..].find(delim as char) {
                let end = i + 1 + rel_end;
                let inner = &s[i + 1..end];
                if !inner.is_empty()
                    && !inner.starts_with(' ')
                    && !inner.ends_with(' ')
                    && is_post_boundary(b.get(end + 1).copied())
                {
                    out.push('`');
                    out.push_str(inner);
                    out.push('`');
                    i = end + 1;
                    continue;
                }
            }
        }

        // Emphasis: *bold*, /italic/, +strike+
        if matches!(b[i], b'*' | b'/' | b'+') && is_pre_boundary(i.checked_sub(1).map(|k| b[k])) {
            let delim = b[i];
            if let Some(rel_end) = s[i + 1..].find(delim as char) {
                let end = i + 1 + rel_end;
                let inner = &s[i + 1..end];
                if !inner.is_empty()
                    && !inner.starts_with(' ')
                    && !inner.ends_with(' ')
                    && !inner.contains(delim as char)
                    && is_post_boundary(b.get(end + 1).copied())
                {
                    let wrap = match delim {
                        b'*' => "**",
                        b'/' => "*",
                        _ => "~~",
                    };
                    out.push_str(wrap);
                    out.push_str(inner);
                    out.push_str(wrap);
                    i = end + 1;
                    continue;
                }
            }
        }

        // Advance one UTF-8 char
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }
    fn u(v: &[u16]) -> String {
        String::from_utf16_lossy(v)
    }

    #[test]
    fn recognizes_org_extension() {
        assert!(is_org("notes.org"));
        assert!(is_org(r"C:\docs\TASKS.ORG"));
        assert!(!is_org("README.md"));
        assert!(!is_org("org"));
    }

    #[test]
    fn cycles_todo_states_on_heading() {
        let t1 = w("* Plan release");
        let (s, e, rep, c) = cycle_todo(&t1, 4).unwrap();
        assert_eq!((s, e), (0, t1.len()));
        assert_eq!(u(&rep), "* TODO Plan release");
        assert_eq!(c, 9);

        let t2 = w("* TODO Plan release");
        let (_, _, rep2, c2) = cycle_todo(&t2, 9).unwrap();
        assert_eq!(u(&rep2), "* DONE Plan release");
        assert_eq!(c2, 9);

        let t3 = w("* DONE Plan release");
        let (_, _, rep3, c3) = cycle_todo(&t3, 9).unwrap();
        assert_eq!(u(&rep3), "* Plan release");
        assert_eq!(c3, 4);

        // Non-heading line returns None
        let plain = w("Plain text line");
        assert!(cycle_todo(&plain, 2).is_none());
    }

    #[test]
    fn promotes_and_demotes_headings() {
        let t = w("* Top heading");
        let (_, _, dem, c) = promote_demote_heading(&t, 3, true).unwrap();
        assert_eq!(u(&dem), "** Top heading");
        assert_eq!(c, 4);

        // Cannot promote level-1 heading further
        assert!(promote_demote_heading(&t, 3, false).is_none());

        let t2 = w("*** Sub heading");
        let (_, _, pro, c2) = promote_demote_heading(&t2, 5, false).unwrap();
        assert_eq!(u(&pro), "** Sub heading");
        assert_eq!(c2, 4);
    }

    #[test]
    fn moves_lines_up_and_down_preserving_crlf() {
        let doc = w("* First\r\n* Second\r\n* Third");
        // Move second line up
        let (s, e, rep, c) = move_line(&doc, 11, false).unwrap();
        assert_eq!((s, e), (0, 17));
        assert_eq!(u(&rep), "* Second\r\n* First");
        assert_eq!(c, 2);

        // Move first line down
        let (s2, e2, rep2, c2) = move_line(&doc, 2, true).unwrap();
        assert_eq!((s2, e2), (0, 17));
        assert_eq!(u(&rep2), "* Second\r\n* First");
        assert_eq!(c2, 12);

        // Boundaries return None
        assert!(move_line(&doc, 2, false).is_none());
        assert!(move_line(&doc, doc.len(), true).is_none());
    }

    #[test]
    fn converts_org_to_markdown_and_rtf() {
        let src = "#+TITLE: Project Plan\n#+AUTHOR: Alex\n* TODO Ship v2 :work:release:\nScheduled <2026-05-01 Fri> with *bold*, /italic/, ~code~, =verb=, [[https://example.com][Docs]].\n- [X] Done item\n- [ ] Open item\n| Col A | Col B |\n|-------+-------|\n| 1     | 2     |\n#+BEGIN_SRC rust\nfn main() {}\n#+END_SRC\n";
        let md = to_markdown(src);
        assert!(md.contains("# Project Plan"));
        assert!(md.contains("*Alex*"));
        assert!(md.contains("# `TODO` Ship v2 `:work:release:`"));
        assert!(md.contains("`2026-05-01 Fri`"));
        assert!(md.contains("**bold**"));
        assert!(md.contains("*italic*"));
        assert!(md.contains("`code`"));
        assert!(md.contains("`verb`"));
        assert!(md.contains("[Docs](https://example.com)"));
        assert!(md.contains("- [x] Done item"));
        assert!(md.contains("|-------|-------|"));
        assert!(md.contains("```rust\nfn main() {}\n```"));

        let no_pic = |_: &str| None;
        let opt = crate::markdown::Options {
            width: 9000,
            toggled_details: &[],
            picture: &no_pic,
            code_char: 110.0,
        };
        let rtf = to_rtf(src, &crate::markdown::tests::C, &opt);
        assert!(rtf.starts_with("{\\rtf1"));
        assert!(rtf.contains("Project Plan"));
        assert!(rtf.contains("Ship v2"));
        assert!(rtf.contains("Docs"));
    }

    #[test]
    fn unterminated_org_links_do_not_rescan_to_eol() {
        let mut src = "[[".repeat(5_000);
        src.push_str("\n[[https://example.com][Docs]]\n");
        let t0 = std::time::Instant::now();
        let md = to_markdown(&src);
        let limit = if cfg!(debug_assertions) { std::time::Duration::from_secs(2) } else { std::time::Duration::from_millis(150) };
        assert!(t0.elapsed() < limit, "{:?}", t0.elapsed());
        assert!(md.contains("[Docs](https://example.com)"), "{md}");
        assert_eq!(md.matches("[[").count(), 5_000);
    }
}
