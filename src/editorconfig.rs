//! .editorconfig support (https://editorconfig.org): the files from a file's
//! folder up to the root, or up to the first one with `root = true`. Sections
//! match with the standard globs; a nearer file and a later section win;
//! `unset` removes a value. Unknown keys are ignored. A broken file never
//! stops an open: a line that does not parse is skipped, and a glob that takes
//! too many steps does not match.

use crate::encoding::Encoding;
use crate::lines::IndentStyle;
use std::path::{Path, PathBuf};

/// The largest .editorconfig that is read. A bigger one is skipped.
const MAX_FILE: u64 = 256 * 1024;
/// The most folders that the search climbs.
const MAX_DEPTH: usize = 64;
/// The longest section name in characters, as editorconfig.org says. The matcher calls
/// itself for each character and each brace, so this also limits its stack.
const MAX_GLOB: usize = 1024;
/// The most matcher steps for one glob against one path.
const GLOB_BUDGET: u32 = 100_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndentKind {
    Space,
    Tab,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eol {
    Lf,
    Crlf,
    Cr,
}

/// The properties that apply to one file. None: the files say nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub indent_style: Option<IndentKind>,
    /// Columns of one indent level (`indent_size = tab` resolved to tab_width).
    pub indent_size: Option<usize>,
    pub tab_width: Option<usize>,
    pub end_of_line: Option<Eol>,
    pub charset: Option<Encoding>,
    pub trim_trailing_whitespace: Option<bool>,
    pub insert_final_newline: Option<bool>,
}

impl Props {
    /// The indent that these properties give, over `fallback` (the detector's
    /// or the default). None when they say nothing about the indent of this
    /// file: no indent_style, and an indent_size for a file indented with tabs.
    pub fn indent(&self, fallback: IndentStyle) -> Option<IndentStyle> {
        let spaces = match self.indent_style {
            Some(IndentKind::Space) => true,
            Some(IndentKind::Tab) => false,
            None if self.indent_size.is_some() && fallback.spaces => true,
            None => return None,
        };
        Some(if spaces { IndentStyle { spaces: true, step: self.indent_size } } else { IndentStyle::TABS })
    }

    fn from_pairs(pairs: &[(String, String)]) -> Props {
        let get = |k: &str| pairs.iter().rev().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        let num = |k: &str| get(k).and_then(|v| v.parse::<usize>().ok()).filter(|n| (1..=64).contains(n));
        let flag = |k: &str| match get(k) {
            Some("true") => Some(true),
            Some("false") => Some(false),
            _ => None,
        };
        let indent_style = match get("indent_style") {
            Some("space") => Some(IndentKind::Space),
            Some("tab") => Some(IndentKind::Tab),
            _ => None,
        };
        let tab_width = num("tab_width");
        // indent_size = tab: the tab width. indent_style = tab and no indent_size: the same.
        let indent_size = match get("indent_size") {
            Some("tab") => tab_width,
            Some(_) => num("indent_size"),
            None if indent_style == Some(IndentKind::Tab) => tab_width,
            None => None,
        };
        Props {
            indent_style,
            indent_size,
            // A number indent_size and no tab_width: tab_width is indent_size.
            tab_width: tab_width.or(if get("indent_size") == Some("tab") { None } else { indent_size }),
            end_of_line: match get("end_of_line") {
                Some("lf") => Some(Eol::Lf),
                Some("crlf") => Some(Eol::Crlf),
                Some("cr") => Some(Eol::Cr),
                _ => None,
            },
            charset: match get("charset") {
                Some("utf-8") => Some(Encoding::Utf8),
                Some("utf-8-bom") => Some(Encoding::Utf8Bom),
                Some("utf-16le") => Some(Encoding::Utf16Le),
                Some("utf-16be") => Some(Encoding::Utf16Be),
                Some("latin1") => Some(Encoding::Ansi),
                _ => None,
            },
            trim_trailing_whitespace: flag("trim_trailing_whitespace"),
            insert_final_newline: flag("insert_final_newline"),
        }
    }
}

/// One parsed .editorconfig file.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct File {
    pub root: bool,
    /// (glob, key/value pairs in file order). Keys and values are lowercase.
    pub sections: Vec<(String, Vec<(String, String)>)>,
}

/// The keys whose values are case-insensitive.
const KNOWN: [&str; 8] = ["indent_style", "indent_size", "tab_width", "end_of_line", "charset", "trim_trailing_whitespace", "insert_final_newline", "root"];

pub fn parse(text: &str) -> File {
    let mut f = File::default();
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') {
            // A section header that does not close is skipped, and so are its keys.
            match line.rfind(']') {
                Some(end) if end > 0 => f.sections.push((line[1..end].to_string(), Vec::new())),
                _ => f.sections.push((String::new(), Vec::new())),
            }
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
        if k.is_empty() || k.len() > 1024 || v.len() > 4096 {
            continue;
        }
        let v = if KNOWN.contains(&k.as_str()) { v.to_ascii_lowercase() } else { v.to_string() };
        match f.sections.last_mut() {
            Some((_, pairs)) => pairs.push((k, v)),
            None if k == "root" => f.root = v == "true",
            None => {}
        }
    }
    f
}

/// Read one .editorconfig. None when it is missing, too big or unreadable.
fn read(dir: &Path) -> Option<File> {
    let p = dir.join(".editorconfig");
    let meta = std::fs::metadata(&p).ok()?;
    if !meta.is_file() || meta.len() > MAX_FILE {
        return None;
    }
    let bytes = std::fs::read(&p).ok()?;
    Some(parse(&String::from_utf8_lossy(&bytes)))
}

/// The properties for the file at `path`, from the disk. Never fails.
pub fn resolve(path: &str) -> Props {
    let path = Path::new(path);
    let mut files: Vec<(PathBuf, File)> = Vec::new();
    let mut dir = path.parent();
    while let Some(d) = dir {
        if files.len() >= MAX_DEPTH {
            break;
        }
        if let Some(f) = read(d) {
            let root = f.root;
            files.push((d.to_path_buf(), f));
            if root {
                break;
            }
        }
        dir = d.parent();
    }
    resolve_in(path, &files)
}

/// The properties for `path`, from `files` (nearest first, as `resolve` finds them).
pub fn resolve_in(path: &Path, files: &[(PathBuf, File)]) -> Props {
    let mut pairs: Vec<(String, String)> = Vec::new();
    for (dir, f) in files.iter().rev() {
        let Ok(rel) = path.strip_prefix(dir) else { continue };
        let rel: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
        let rel = rel.join("/");
        for (glob, sec) in &f.sections {
            if glob.is_empty() || !section_matches(glob, &rel) {
                continue;
            }
            for (k, v) in sec {
                pairs.retain(|(n, _)| n != k);
                if v != "unset" {
                    pairs.push((k.clone(), v.clone()));
                }
            }
        }
    }
    Props::from_pairs(&pairs)
}

/// A section glob against a path relative to the folder of its file (with
/// '/'). A glob with no '/' matches the file name in any folder below.
pub fn section_matches(glob: &str, rel: &str) -> bool {
    let fold = |s: &str| -> Vec<char> { s.chars().flat_map(char::to_lowercase).collect() };
    let (g, target) = if glob.contains('/') {
        (glob.strip_prefix('/').unwrap_or(glob), rel)
    } else {
        (glob, rel.rsplit('/').next().unwrap_or(rel))
    };
    let (g, target) = (fold(g), fold(target));
    if g.len() > MAX_GLOB {
        return false;
    }
    let mut budget = GLOB_BUDGET;
    glob_match(&g, &target, &mut budget)
}

/// The index of the '}' that closes the '{' at p[0], or None.
fn brace_close(p: &[char]) -> Option<usize> {
    let mut depth = 0;
    let mut i = 0;
    while i < p.len() {
        match p[i] {
            '\\' => i += 1,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// The alternatives of a brace body, split at its top-level commas.
fn brace_alts(body: &[char]) -> Vec<&[char]> {
    let (mut out, mut depth, mut start, mut i) = (Vec::new(), 0, 0, 0);
    while i < body.len() {
        match body[i] {
            '\\' => i += 1,
            '{' => depth += 1,
            '}' => depth -= 1,
            ',' if depth == 0 => {
                out.push(&body[start..i]);
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    out.push(&body[start.min(body.len())..]);
    out
}

/// {num1..num2}: the two integers.
fn brace_range(body: &[char]) -> Option<(i64, i64)> {
    let s: String = body.iter().collect();
    let (a, b) = s.split_once("..")?;
    let int = |t: &str| -> Option<i64> {
        let d = t.strip_prefix(['+', '-']).unwrap_or(t);
        (!d.is_empty() && d.chars().all(|c| c.is_ascii_digit())).then(|| t.parse().ok()).flatten()
    };
    let (a, b) = (int(a)?, int(b)?);
    Some((a.min(b), a.max(b)))
}

/// [abc], [!abc], [a-z] at p[0]: (matches c, length of the class). None: no
/// closing ']' or a '/' inside, so the '[' is a plain character.
fn class(p: &[char], c: char) -> Option<(bool, usize)> {
    let mut i = 1;
    let neg = matches!(p.get(1), Some('!') | Some('^'));
    if neg {
        i += 1;
    }
    let start = i;
    let mut hit = false;
    while i < p.len() {
        let ch = p[i];
        if ch == ']' && i > start {
            return Some((hit != neg, i + 1));
        }
        if ch == '/' {
            return None;
        }
        if p.get(i + 1) == Some(&'-') && p.get(i + 2).is_some_and(|&e| e != ']') {
            if (ch..=p[i + 2]).contains(&c) {
                hit = true;
            }
            i += 3;
            continue;
        }
        if ch == c {
            hit = true;
        }
        i += 1;
    }
    None
}

fn glob_match(p: &[char], s: &[char], budget: &mut u32) -> bool {
    if *budget == 0 {
        return false;
    }
    *budget -= 1;
    let Some(&c) = p.first() else { return s.is_empty() };
    let lit = |ch: char, n: usize, budget: &mut u32| s.first() == Some(&ch) && glob_match(&p[n..], &s[1..], budget);
    match c {
        '\\' if p.len() > 1 => lit(p[1], 2, budget),
        '*' => {
            let any = p.get(1) == Some(&'*');
            let rest = &p[if any { 2 } else { 1 }..];
            for k in 0..=s.len() {
                if k > 0 && !any && s[k - 1] == '/' {
                    break;
                }
                if glob_match(rest, &s[k..], budget) {
                    return true;
                }
                if *budget == 0 {
                    return false;
                }
            }
            false
        }
        '?' => s.first().is_some_and(|&ch| ch != '/') && glob_match(&p[1..], &s[1..], budget),
        '[' => match s.first().filter(|&&ch| ch != '/').and_then(|&ch| class(p, ch)) {
            Some((hit, n)) => hit && glob_match(&p[n..], &s[1..], budget),
            // No class (no ']', or a '/' in it), or no character to match: a plain '['.
            None => lit('[', 1, budget),
        },
        '{' => {
            let Some(close) = brace_close(p) else { return lit('{', 1, budget) };
            let (body, rest) = (&p[1..close], &p[close + 1..]);
            if let Some((lo, hi)) = brace_range(body) {
                let sign = usize::from(s.first() == Some(&'-'));
                let digits = s[sign..].iter().take_while(|c| c.is_ascii_digit()).count();
                if digits == 0 {
                    return false;
                }
                let n: String = s[..sign + digits].iter().collect();
                return n.parse::<i64>().is_ok_and(|n| (lo..=hi).contains(&n)) && glob_match(rest, &s[sign + digits..], budget);
            }
            let alts = brace_alts(body);
            if alts.len() < 2 {
                // {single}: the braces are plain characters.
                return lit('{', 1, budget);
            }
            alts.into_iter().any(|alt| {
                let q: Vec<char> = alt.iter().chain(rest).copied().collect();
                glob_match(&q, s, budget)
            })
        }
        ch => lit(ch, 1, budget),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(glob: &str, rel: &str) -> bool {
        section_matches(glob, rel)
    }

    #[test]
    fn globs_star_and_double_star() {
        assert!(m("*", "a.txt"));
        assert!(m("*.md", "docs/deep/x.md"), "no slash: the name in any folder");
        assert!(!m("*.md", "x.mdx"));
        assert!(m("lib/*.js", "lib/a.js"));
        assert!(!m("lib/*.js", "lib/sub/a.js"), "* stops at /");
        assert!(!m("lib/*.js", "src/lib/a.js"), "a glob with / is relative to the file's folder");
        assert!(m("/lib/*.js", "lib/a.js"));
        assert!(m("lib/**.js", "lib/sub/deep/a.js"));
        assert!(m("**/x.c", "a/b/x.c"));
        assert!(m("*.MD", "Read.md"), "case-insensitive on Windows");
    }

    #[test]
    fn globs_question_classes_and_escape() {
        assert!(m("a?c", "abc"));
        assert!(!m("a?c", "ac"));
        assert!(!m("a/?c", "a//c"));
        assert!(m("[abc].txt", "b.txt"));
        assert!(!m("[abc].txt", "d.txt"));
        assert!(m("[!abc].txt", "d.txt"));
        assert!(!m("[!abc].txt", "a.txt"));
        assert!(m("[a-c]1", "b1"));
        assert!(!m("[a-c]1", "d1"));
        assert!(m("\\*.txt", "*.txt"));
        assert!(!m("\\*.txt", "a.txt"));
        assert!(m("[ab", "[ab"), "a [ with no ] is a plain character");
    }

    #[test]
    fn globs_braces_and_ranges() {
        assert!(m("*.{js,py}", "a.py"));
        assert!(m("*.{js,py}", "a.js"));
        assert!(!m("*.{js,py}", "a.rs"));
        assert!(m("{a,{b,c}}.x", "c.x"), "nested braces");
        assert!(m("{single}.x", "{single}.x"), "one alternative: plain braces");
        assert!(m("{a,b", "{a,b"), "an open brace with no close is a plain character");
        assert!(m("f{1..3}.c", "f2.c"));
        assert!(!m("f{1..3}.c", "f4.c"));
        assert!(!m("f{1..3}.c", "f12.c"));
        assert!(m("f{-2..2}.c", "f-1.c"));
        assert!(m("{,a}b", "b"), "an empty alternative");
    }

    #[test]
    fn a_pathological_glob_ends_fast_and_does_not_match() {
        let glob = "*a*a*a*a*a*a*a*a*a*a*a*a*b".to_string();
        let name = "a".repeat(200);
        let t = std::time::Instant::now();
        assert!(!m(&glob, &name));
        assert!(t.elapsed().as_millis() < 500);
        // Deep nesting with no close.
        assert!(!m(&"{".repeat(5000), "x"));
    }

    #[test]
    fn parse_sections_comments_root_and_case() {
        let f = parse("\u{feff}# top\nroot = TRUE\nignored = 1\n\n[*.md]\nIndent_Style = Space\n; comment\nindent_size=2\ncustom = KeepCase\n[broken\nfoo = bar\n[*]\nnot a pair\n=\n");
        assert!(f.root);
        assert_eq!(f.sections.len(), 3);
        assert_eq!(f.sections[0].0, "*.md");
        assert_eq!(f.sections[0].1, vec![("indent_style".into(), "space".into()), ("indent_size".into(), "2".into()), ("custom".into(), "KeepCase".into())]);
        assert_eq!(f.sections[1].0, "", "an open header gives an empty glob: its keys never apply");
        assert!(f.sections[2].1.is_empty());
    }

    #[test]
    fn bad_input_never_panics() {
        let junk: String = (0u32..2000).filter_map(|i| char::from_u32((i * 7919) % 0x2FFF)).collect();
        let f = parse(&junk);
        let _ = resolve_in(Path::new("/p/a.txt"), &[(PathBuf::from("/p"), f)]);
        for t in ["[", "]", "[]", "=", "[*]\n=\n", "[*]\nindent_size = -3\ntab_width = 999999999999999999999", "[*]\nindent_style = sideways"] {
            let f = parse(t);
            let p = resolve_in(Path::new("/p/a.txt"), &[(PathBuf::from("/p"), f)]);
            assert_eq!(p, Props::default(), "{t:?}");
        }
    }

    fn props(files: &[(&str, &str)], path: &str) -> Props {
        let fs: Vec<(PathBuf, File)> = files.iter().map(|(d, t)| (PathBuf::from(d), parse(t))).collect();
        resolve_in(Path::new(path), &fs)
    }

    #[test]
    fn later_section_and_nearer_file_win_and_unset_removes() {
        let outer = "root = true\n[*]\nindent_style = tab\nend_of_line = crlf\ncharset = utf-8\n";
        let inner = "[*]\nindent_style = space\nindent_size = 4\n[*.md]\nindent_size = 2\ntrim_trailing_whitespace = false\n[*.txt]\nend_of_line = unset\n";
        // Nearest first, as resolve finds them.
        let files = [("/r/sub", inner), ("/r", outer)];
        let md = props(&files, "/r/sub/a.md");
        assert_eq!(md.indent_style, Some(IndentKind::Space));
        assert_eq!(md.indent_size, Some(2), "the later section wins");
        assert_eq!(md.end_of_line, Some(Eol::Crlf), "from the outer file");
        assert_eq!(md.charset, Some(Encoding::Utf8));
        assert_eq!(md.trim_trailing_whitespace, Some(false));
        let txt = props(&files, "/r/sub/a.txt");
        assert_eq!(txt.end_of_line, None, "unset removes the outer value");
        assert_eq!(txt.indent_size, Some(4));
        assert_eq!(txt.tab_width, Some(4), "tab_width follows a number indent_size");
        let other = props(&files, "/r/b.rs");
        assert_eq!(other.indent_style, Some(IndentKind::Tab), "inner file does not cover the outer folder");
    }

    #[test]
    fn indent_size_tab_rules() {
        let p = props(&[("/r", "[*]\nindent_style = tab\ntab_width = 3\n")], "/r/a");
        assert_eq!((p.indent_size, p.tab_width), (Some(3), Some(3)));
        let p = props(&[("/r", "[*]\nindent_style = space\nindent_size = tab\ntab_width = 6\n")], "/r/a");
        assert_eq!(p.indent_size, Some(6));
        assert_eq!(p.indent(IndentStyle::TABS), Some(IndentStyle { spaces: true, step: Some(6) }));
        let p = props(&[("/r", "[*]\nindent_size = 2\n")], "/r/a");
        assert_eq!(p.indent(IndentStyle::TABS), None, "a size alone does not turn tabs into spaces");
        assert_eq!(p.indent(IndentStyle::SPACES), Some(IndentStyle { spaces: true, step: Some(2) }));
        let p = props(&[("/r", "[*]\nindent_style = tab\n")], "/r/a");
        assert_eq!(p.indent(IndentStyle::SPACES), Some(IndentStyle::TABS));
        assert_eq!(props(&[("/r", "[*]\ncharset = latin1\ninsert_final_newline = true\n")], "/r/a").charset, Some(Encoding::Ansi));
    }

    #[test]
    fn resolve_reads_the_disk_and_stops_at_root() {
        let base = std::env::temp_dir().join(format!("renotepad-ec-{}", std::process::id()));
        let deep = base.join("top").join("mid").join("leaf");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(base.join(".editorconfig"), "[*]\ncharset = utf-16le\n").unwrap();
        std::fs::write(base.join("top").join("mid").join(".editorconfig"), "root = true\n[*]\nindent_style = space\n").unwrap();
        std::fs::write(deep.join(".editorconfig"), [0xFFu8, 0xFE, 0x00, b'[', 0x80]).unwrap(); // broken bytes
        let f = deep.join("a.txt");
        let p = resolve(&f.to_string_lossy());
        assert_eq!(p.indent_style, Some(IndentKind::Space));
        assert_eq!(p.charset, None, "root = true stops the search before the base folder");
        let p = resolve(&base.join("top").join("x.txt").to_string_lossy());
        assert_eq!(p.charset, Some(Encoding::Utf16Le));
        let _ = std::fs::remove_dir_all(&base);
    }
}
