//! Colors for config files in the editor: the JSON family (JSON, JSON Lines,
//! JSON with comments) and the line-based family (.env, INI, TOML,
//! .properties). The lexers read only the lines that show: a big file costs
//! what a small one costs. No windows here: app.rs paints the spans, and the
//! Markdown preview (highlight.rs) uses the line lexer for its code blocks.

use std::path::Path;

pub const KEY: u8 = 1;
pub const STRING: u8 = 2;
pub const CONSTANT: u8 = 3;
pub const COMMENT: u8 = 4;
pub const KEYWORD: u8 = 5;
pub const ENTITY: u8 = 6;
pub const VARIABLE: u8 = 7;

/// How a file's text gets its colors.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Json,
    /// `.env`: `KEY=value`, `export`, `${VAR}`, `#` comments.
    Env,
    /// INI and its kin: `[section]`, `key = value` or `key: value`, `;` and `#` comments.
    Ini,
    Toml,
    /// Java `.properties`: `key=value`, `key: value` or `key value`, `\` continues a line.
    Properties,
    /// YAML: `key: value`, `#` comments, strings, numbers, booleans, anchors.
    Yaml,
    /// XML and HTML: `<tag attr="val">`, `<!-- comments -->`, CDATA, entities.
    Xml,
    /// Python (`.py`, `.pyw`, `.pyi`).
    Python,
    /// Rust (`.rs`).
    Rust,
    /// JavaScript and TypeScript (`.js`, `.ts`, `.jsx`, `.tsx`, etc.).
    Js,
    /// C, C++, C#, Java, Go.
    CLike,
    /// Shell and PowerShell (`.sh`, `.bash`, `.zsh`, `.ps1`, etc.).
    Shell,
    /// SQL (`.sql`).
    Sql,
    /// CSS and SCSS (`.css`, `.scss`).
    Css,
    /// Org-mode (`.org`).
    Org,
}

/// A colored piece of text: [start, end) in UTF-16 units, and its role.
pub type Span = (usize, usize, u8);

/// A longer line stays plain: the editor gives only 16 bits of a column
/// (EM_CHARFROMPOS), so the painter could not find the view in it.
pub const MAX_LINE: usize = 65_535;

/// A `/* */` comment that opens this many lines above the first line
/// that shows is found; one that opens higher colors its tail as code.
const LOOKBACK_LINES: usize = 200;

/// Byte budget for the lookback above: 200 lines of a minified file can be
/// hundreds of MB, and rescanning them at each paint freezes the UI thread.
const LOOKBACK_UNITS: usize = 65_536;

/// The colored file type of a path, by its name. None: the file stays plain.
pub fn kind(path: &str) -> Option<Kind> {
    if is_json_family(path) {
        return Some(Kind::Json);
    }
    let p = Path::new(path);
    let name = p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if name == ".env" || name.starts_with(".env.") {
        return Some(Kind::Env);
    }
    match name.as_str() {
        ".editorconfig" | ".gitconfig" | ".gitmodules" | ".npmrc" | ".pypirc" => return Some(Kind::Ini),
        "cargo.lock" => return Some(Kind::Toml),
        _ => {}
    }
    match p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).as_deref() {
        Some("env") => Some(Kind::Env),
        Some("ini" | "cfg" | "conf" | "inf") => Some(Kind::Ini),
        Some("toml") => Some(Kind::Toml),
        Some("properties") => Some(Kind::Properties),
        Some("yml" | "yaml") => Some(Kind::Yaml),
        Some("xml" | "html" | "htm" | "csproj" | "vbproj" | "fsproj" | "props" | "targets" | "manifest" | "xaml" | "svg" | "plist" | "nuspec" | "config" | "resx") => Some(Kind::Xml),
        Some("py" | "pyw" | "pyi") => Some(Kind::Python),
        Some("rs") => Some(Kind::Rust),
        Some("js" | "mjs" | "cjs" | "jsx" | "ts" | "mts" | "cts" | "tsx") => Some(Kind::Js),
        Some("c" | "h" | "cpp" | "cc" | "cxx" | "hpp" | "hh" | "cs" | "java" | "go") => Some(Kind::CLike),
        Some("sh" | "bash" | "zsh" | "ps1" | "psm1" | "psd1") => Some(Kind::Shell),
        Some("sql") => Some(Kind::Sql),
        Some("css" | "scss") => Some(Kind::Css),
        Some("org") => Some(Kind::Org),
        _ => None,
    }
}

/// The JSON family by file name: JSON, JSON Lines, JSON with comments, JSON5.
fn is_json_family(path: &str) -> bool {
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
pub fn spans(kind: Kind, t: &[u16], from: usize, to: usize) -> Vec<Span> {
    match kind {
        Kind::Json => drive(t, from, to, false, |w| w.windows(2).any(|w| w == [ch(b'/'), ch(b'*')]), lex_line),
        k => drive(t, from, to, Open::None, |w| w.iter().any(|&c| opens_lines(k, c)), |t, ls, le, open, out, emit| lex_conf(k, t, ls, le, open, out, emit)),
    }
}

/// Lexes the lines that touch [from, to) with `lex`, which takes the state
/// at a line start and gives the state at the next. The state at the first
/// line comes from up to LOOKBACK_LINES lines above, when `opener` finds a
/// character there that can open a multi-line token.
fn drive<S: Copy>(t: &[u16], from: usize, to: usize, init: S, opener: impl Fn(&[u16]) -> bool, mut lex: impl FnMut(&[u16], usize, usize, S, &mut Vec<Span>, bool) -> S) -> Vec<Span> {
    let from = from.min(t.len());
    let to = to.min(t.len()).max(from);
    let first = line_start(t, from);
    let mut state = init;
    let mut ls = first;
    for _ in 0..LOOKBACK_LINES {
        if ls == 0 || first - ls >= LOOKBACK_UNITS {
            break;
        }
        ls = prev_line(t, ls);
    }
    if opener(&t[ls..first]) {
        let mut scratch = Vec::new();
        while ls < first {
            let le = line_end(t, ls);
            if le - ls <= MAX_LINE {
                state = lex(t, ls, le, state, &mut scratch, false);
            }
            ls = next_line(t, le);
        }
    }
    let mut out = Vec::new();
    let mut ls = first;
    loop {
        let le = line_end(t, ls);
        // A line over MAX_LINE stays plain and keeps the state of the line
        // above: to lex it would cost a pass over a giant line at each paint.
        if le - ls <= MAX_LINE {
            state = lex(t, ls, le, state, &mut out, true);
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

// ------------------------------------------------------------ line family

/// What is open at a line start in the line family.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Open {
    None,
    /// A quoted value that did not close on its line: a `.env` value in
    /// quotes, or a TOML `"""` or `'''` string.
    Quote { q: u16, triple: bool },
    /// A `.properties` value whose line ends with a backslash.
    Cont,
    /// An XML `<!-- ... -->` comment spanning multiple lines.
    XmlComment,
    /// An XML `<![CDATA[ ... ]]>` section spanning multiple lines.
    XmlCdata,
    /// A `/* ... */` block comment spanning multiple lines.
    BlockComment,
    /// An Org-mode `#+BEGIN_SRC ... #+END_SRC` block.
    OrgSrc,
}

/// A character that can open a multi-line token in this type: the search
/// above the view runs only when one is there.
fn opens_lines(k: Kind, c: u16) -> bool {
    match k {
        Kind::Env => c == ch(b'"') || c == ch(b'\'') || c == ch(b'`'),
        Kind::Toml => c == ch(b'"') || c == ch(b'\''),
        Kind::Properties => c == ch(b'\\'),
        Kind::Xml => c == ch(b'<'),
        Kind::Python => c == ch(b'"') || c == ch(b'\''),
        Kind::Rust | Kind::CLike | Kind::Sql | Kind::Css => c == ch(b'/'),
        Kind::Js => c == ch(b'/') || c == ch(b'`'),
        Kind::Shell => c == ch(b'"') || c == ch(b'\''),
        Kind::Org => c == ch(b'#'),
        Kind::Ini | Kind::Json | Kind::Yaml => false,
    }
}

struct Out<'a> {
    v: &'a mut Vec<Span>,
    emit: bool,
}

impl Out<'_> {
    fn push(&mut self, s: usize, e: usize, role: u8) {
        if self.emit && e > s {
            self.v.push((s, e, role));
        }
    }
}

fn is_ws(c: u16) -> bool {
    c == 32 || c == 9
}

fn skip_ws(t: &[u16], mut i: usize, le: usize) -> usize {
    while i < le && is_ws(t[i]) {
        i += 1;
    }
    i
}

/// The end of [s, e) without its trailing white space.
fn trim_end(t: &[u16], s: usize, mut e: usize) -> usize {
    while e > s && is_ws(t[e - 1]) {
        e -= 1;
    }
    e
}

/// The end of a quoted text whose body starts at `from`: after its closing
/// quote (or `q q q` when `triple`), and true; or the line end and false.
fn quote_end(t: &[u16], from: usize, le: usize, q: u16, triple: bool, esc: bool) -> (usize, bool) {
    let mut j = from;
    while j < le {
        if esc && t[j] == ch(b'\\') {
            j += 2;
            continue;
        }
        if t[j] == q {
            if !triple {
                return (j + 1, true);
            }
            if j + 2 < le && t[j + 1] == q && t[j + 2] == q {
                // A closing """ may have one or two more quotes before it: """a"""".
                let mut e = j + 3;
                while e < le && e < j + 5 && t[e] == q {
                    e += 1;
                }
                return (e, true);
            }
        }
        j += 1;
    }
    (le, false)
}

/// The end of a `\${NAME}` or `$NAME` reference at `j` (a `$`), before `b`.
fn var_end(t: &[u16], j: usize, b: usize) -> Option<usize> {
    let n = *t.get(j + 1)?;
    if j + 1 >= b {
        return None;
    }
    if n == ch(b'{') {
        let k = t[j + 2..b].iter().position(|&c| c == ch(b'}'))?;
        return Some(j + 2 + k + 1);
    }
    if n < 128 && ((n as u8).is_ascii_alphabetic() || n == ch(b'_')) {
        let mut k = j + 2;
        while k < b && t[k] < 128 && ((t[k] as u8).is_ascii_alphanumeric() || t[k] == ch(b'_')) {
            k += 1;
        }
        return Some(k);
    }
    None
}

/// A quoted text [a, b): the string color, with each `$` reference in the
/// variable color when `vars`. An escaped `$` (a backslash before it) is text when `esc`.
fn string_body(o: &mut Out, t: &[u16], a: usize, b: usize, vars: bool, esc: bool) {
    let mut from = a;
    let mut j = a;
    while j < b {
        if esc && t[j] == ch(b'\\') {
            j += 2;
            continue;
        }
        if vars && t[j] == ch(b'$') {
            if let Some(e) = var_end(t, j, b) {
                o.push(from, j, STRING);
                o.push(j, e, VARIABLE);
                from = e;
                j = e;
                continue;
            }
        }
        j += 1;
    }
    o.push(from, b, STRING);
}

/// The word [s, e) is `w`, in any case.
fn word_is(t: &[u16], s: usize, e: usize, w: &str) -> bool {
    e - s == w.len() && w.bytes().zip(&t[s..e]).all(|(a, &b)| b < 128 && (b as u8).eq_ignore_ascii_case(&a))
}

/// [s, e) is a number: `42`, `-1.5`, `1_000`, `6e-3`, `0x1F`.
fn is_number(t: &[u16], s: usize, e: usize) -> bool {
    let mut i = s;
    if i < e && (t[i] == ch(b'-') || t[i] == ch(b'+')) {
        i += 1;
    }
    let digit = |c: u16| (ch(b'0')..=ch(b'9')).contains(&c);
    if i + 1 < e && t[i] == ch(b'0') && (t[i + 1] | 32) == ch(b'x') {
        return i + 2 < e && t[i + 2..e].iter().all(|&c| c < 128 && (c as u8).is_ascii_hexdigit());
    }
    let (mut digits, mut dot, mut exp) = (0, false, false);
    while i < e {
        let c = t[i];
        let separator = c == ch(b'_') && digits > 0;
        if digit(c) {
            digits += 1;
        } else if separator {
            // 1_000
        } else if c == ch(b'.') && !dot && !exp {
            dot = true;
        } else if (c | 32) == ch(b'e') && digits > 0 && !exp {
            exp = true;
            if i + 1 < e && (t[i + 1] == ch(b'+') || t[i + 1] == ch(b'-')) {
                i += 1;
            }
            if !(i + 1 < e && digit(t[i + 1])) {
                return false;
            }
        } else {
            return false;
        }
        i += 1;
    }
    digits > 0
}

/// One line [ls, le) of a line-family file. `open`: what is open at its
/// start. Returns what is open at the next line. Pushes spans only when `emit`.
fn lex_conf(k: Kind, t: &[u16], ls: usize, le: usize, open: Open, out: &mut Vec<Span>, emit: bool) -> Open {
    let mut o = Out { v: out, emit };
    match open {
        Open::Cont => {
            // A continued .properties value: plain.
            return if ends_with_odd_backslash(t, ls, le) { Open::Cont } else { Open::None };
        }
        Open::Quote { q, triple } => {
            let esc = q == ch(b'"');
            let (end, closed) = quote_end(t, ls, le, q, triple, esc);
            string_body(&mut o, t, ls, end, k == Kind::Env && esc, esc);
            if !closed {
                return open;
            }
            return match k {
                Kind::Toml => toml_value(&mut o, t, end, le),
                Kind::Python | Kind::Js | Kind::Shell => code_line(k, &mut o, t, end, le, Open::None),
                _ => {
                    after_quote(&mut o, t, end, le, b"#");
                    Open::None
                }
            };
        }
        Open::XmlComment => {
            return xml_line(&mut o, t, ls, le, Open::XmlComment);
        }
        Open::XmlCdata => {
            return xml_line(&mut o, t, ls, le, Open::XmlCdata);
        }
        Open::BlockComment => {
            return code_line(k, &mut o, t, ls, le, Open::BlockComment);
        }
        Open::OrgSrc => {
            return org_src_line(&mut o, t, ls, le);
        }
        Open::None => {}
    }
    let s = skip_ws(t, ls, le);
    if s >= le {
        return Open::None;
    }
    let c = t[s];
    let comment = match k {
        Kind::Env | Kind::Toml | Kind::Yaml => c == ch(b'#'),
        Kind::Ini => c == ch(b'#') || c == ch(b';'),
        Kind::Properties => c == ch(b'#') || c == ch(b'!'),
        Kind::Python | Kind::Shell => c == ch(b'#'),
        Kind::Json | Kind::Xml | Kind::Rust | Kind::Js | Kind::CLike | Kind::Sql | Kind::Css | Kind::Org => false,
    };
    if comment {
        o.push(s, le, COMMENT);
        return Open::None;
    }
    match k {
        Kind::Env => env_line(&mut o, t, s, le),
        Kind::Ini => {
            ini_line(&mut o, t, s, le);
            Open::None
        }
        Kind::Toml => {
            if c == ch(b'[') {
                if let Some(e) = toml_header(t, s, le) {
                    o.push(s, e, ENTITY);
                    after_quote(&mut o, t, e, le, b"#");
                    return Open::None;
                }
            }
            toml_line(&mut o, t, s, le)
        }
        Kind::Properties => properties_line(&mut o, t, s, le),
        Kind::Yaml => {
            yaml_line(&mut o, t, s, le);
            Open::None
        }
        Kind::Xml => xml_line(&mut o, t, ls, le, Open::None),
        Kind::Python | Kind::Rust | Kind::Js | Kind::CLike | Kind::Shell | Kind::Sql | Kind::Css => {
            code_line(k, &mut o, t, s, le, Open::None)
        }
        Kind::Org => org_line(&mut o, t, ls, le),
        Kind::Json => Open::None,
    }
}

fn org_src_line(o: &mut Out, t: &[u16], ls: usize, le: usize) -> Open {
    let s = skip_ws(t, ls, le);
    if s + 9 <= le && word_is(t, s, s + 9, "#+END_SRC") {
        o.push(s, le, KEYWORD);
        return Open::None;
    }
    o.push(ls, le, STRING);
    Open::OrgSrc
}

fn org_line(o: &mut Out, t: &[u16], ls: usize, le: usize) -> Open {
    let s = skip_ws(t, ls, le);
    if s >= le {
        return Open::None;
    }
    if t[s] == ch(b'#') {
        if s + 1 < le && t[s + 1] == ch(b'+') {
            if s + 11 <= le && word_is(t, s, s + 11, "#+BEGIN_SRC") {
                o.push(s, s + 11, KEYWORD);
                let arg = skip_ws(t, s + 11, le);
                if arg < le {
                    o.push(arg, le, ENTITY);
                }
                return Open::OrgSrc;
            }
            let mut ke = s + 2;
            while ke < le && !is_ws(t[ke]) && t[ke] != ch(b':') {
                ke += 1;
            }
            if ke < le && t[ke] == ch(b':') {
                ke += 1;
            }
            o.push(s, ke, KEYWORD);
            let val = skip_ws(t, ke, le);
            if val < le {
                o.push(val, le, STRING);
            }
            return Open::None;
        }
        if s + 1 == le || is_ws(t[s + 1]) {
            o.push(s, le, COMMENT);
            return Open::None;
        }
    }
    if t[ls] == ch(b'*') {
        let mut stars = ls;
        while stars < le && t[stars] == ch(b'*') {
            stars += 1;
        }
        if stars < le && t[stars] == ch(b' ') {
            o.push(ls, stars, ENTITY);
            let mut p = stars + 1;
            if p + 4 <= le && word_is(t, p, p + 4, "TODO") && (p + 4 == le || is_ws(t[p + 4])) {
                o.push(p, p + 4, KEYWORD);
                p = skip_ws(t, p + 4, le);
            } else if p + 4 <= le && word_is(t, p, p + 4, "DONE") && (p + 4 == le || is_ws(t[p + 4])) {
                o.push(p, p + 4, CONSTANT);
                p = skip_ws(t, p + 4, le);
            }
            if p + 4 <= le && t[p] == ch(b'[') && t[p + 1] == ch(b'#') && t[p + 3] == ch(b']') {
                o.push(p, p + 4, VARIABLE);
                p = skip_ws(t, p + 4, le);
            }
            let mut end = le;
            while end > p && is_ws(t[end - 1]) {
                end -= 1;
            }
            let mut tag_start = None;
            if end > p + 2 && t[end - 1] == ch(b':') {
                let mut k = end - 1;
                while k > p && !is_ws(t[k - 1]) {
                    k -= 1;
                }
                if k > p && t[k] == ch(b':') && end - k >= 3 {
                    let ok = t[k..end].iter().all(|&c| {
                        c < 128 && ((c as u8).is_ascii_alphanumeric() || matches!(c as u8, b':' | b'_' | b'@' | b'#' | b'%'))
                    });
                    if ok {
                        tag_start = Some(k);
                    }
                }
            }
            let title_end = tag_start.unwrap_or(end);
            if p < title_end {
                o.push(p, title_end, KEY);
            }
            if let Some(ts) = tag_start {
                o.push(ts, end, VARIABLE);
            }
            return Open::None;
        }
    }
    if t[s] == ch(b'|') && s + 1 < le && t[s + 1] == ch(b'-') {
        let all_sep = t[s..le].iter().all(|&c| matches!(c, x if x == ch(b'|') || x == ch(b'-') || x == ch(b'+') || is_ws(x)));
        if all_sep {
            o.push(s, le, COMMENT);
            return Open::None;
        }
    }
    let mut scan_from = s;
    if (t[s] == ch(b'-') || t[s] == ch(b'+')) && s + 5 <= le && t[s + 1] == ch(b' ') && t[s + 2] == ch(b'[') && t[s + 4] == ch(b']') {
        let mark = t[s + 3];
        if mark == ch(b'X') || mark == ch(b'x') {
            o.push(s + 2, s + 5, CONSTANT);
            scan_from = s + 5;
        } else if mark == ch(b' ') || mark == ch(b'-') {
            o.push(s + 2, s + 5, KEYWORD);
            scan_from = s + 5;
        }
    }
    org_inline(o, t, scan_from, le);
    Open::None
}

fn org_is_ts(t: &[u16], i: usize, le: usize) -> bool {
    let d = |k: usize| k < le && (ch(b'0')..=ch(b'9')).contains(&t[k]);
    i + 10 <= le
        && d(i) && d(i + 1) && d(i + 2) && d(i + 3)
        && t[i + 4] == ch(b'-')
        && d(i + 5) && d(i + 6)
        && t[i + 7] == ch(b'-')
        && d(i + 8) && d(i + 9)
}

fn org_pre_ok(t: &[u16], i: usize, ls: usize) -> bool {
    if i <= ls {
        return true;
    }
    let c = t[i - 1];
    is_ws(c) || matches!(c, x if x == ch(b'(') || x == ch(b'[') || x == ch(b'{') || x == ch(b'"') || x == ch(b'\'') || x == ch(b'|'))
}

fn org_post_ok(t: &[u16], end: usize, le: usize) -> bool {
    if end + 1 >= le {
        return true;
    }
    let c = t[end + 1];
    is_ws(c) || matches!(c, x if x == ch(b'.') || x == ch(b',') || x == ch(b';') || x == ch(b':') || x == ch(b'!') || x == ch(b'?') || x == ch(b')') || x == ch(b']') || x == ch(b'}') || x == ch(b'"') || x == ch(b'\'') || x == ch(b'|'))
}

fn org_inline(o: &mut Out, t: &[u16], ls: usize, le: usize) {
    let mut i = ls;
    // Once a `[[` scan reaches EOL without `]]`, no later `[[` on this line
    // can close either; rescanning to EOL per `[[` is O(n^2).
    let mut no_link_close = false;
    while i < le {
        let c = t[i];
        if !no_link_close && c == ch(b'[') && i + 1 < le && t[i + 1] == ch(b'[') {
            let mut j = i + 2;
            let mut mid = None;
            while j + 1 < le {
                if t[j] == ch(b']') && t[j + 1] == ch(b'[') && mid.is_none() {
                    mid = Some(j);
                    j += 2;
                    continue;
                }
                if t[j] == ch(b']') && t[j + 1] == ch(b']') {
                    if let Some(m) = mid {
                        o.push(i, m + 2, STRING);
                        o.push(m + 2, j + 2, ENTITY);
                    } else {
                        o.push(i, j + 2, ENTITY);
                    }
                    i = j + 2;
                    break;
                }
                j += 1;
            }
            if j + 1 < le && i == j + 2 {
                continue;
            }
            if j + 1 >= le {
                no_link_close = true;
            }
        }
        if (c == ch(b'<') || c == ch(b'[')) && org_is_ts(t, i + 1, le) {
            let close = if c == ch(b'<') { ch(b'>') } else { ch(b']') };
            let mut j = i + 11;
            while j < le && t[j] != close {
                j += 1;
            }
            if j < le {
                o.push(i, j + 1, if c == ch(b'<') { CONSTANT } else { COMMENT });
                i = j + 1;
                continue;
            }
        }
        if (c == ch(b'~') || c == ch(b'=') || c == ch(b'*') || c == ch(b'/')) && org_pre_ok(t, i, ls) {
            let mut j = i + 1;
            while j < le && t[j] != c {
                j += 1;
            }
            if j < le && j > i + 1 && !is_ws(t[i + 1]) && !is_ws(t[j - 1]) && org_post_ok(t, j, le) {
                let role = match c {
                    x if x == ch(b'~') || x == ch(b'=') => STRING,
                    x if x == ch(b'*') => KEY,
                    _ => VARIABLE,
                };
                o.push(i, j + 1, role);
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
}

/// After a closed quote or a section header: white space, then a comment
/// that starts with one of `marks`, or plain text.
fn after_quote(o: &mut Out, t: &[u16], e: usize, le: usize, marks: &[u8]) {
    let r = skip_ws(t, e, le);
    if r < le && marks.iter().any(|&m| t[r] == ch(m)) {
        o.push(r, le, COMMENT);
    }
}

fn ends_with_odd_backslash(t: &[u16], ls: usize, le: usize) -> bool {
    t[ls..le].iter().rev().take_while(|&&c| c == ch(b'\\')).count() % 2 == 1
}

/// `[export] KEY=value`. A line with no `=` after its name stays plain.
fn env_line(o: &mut Out, t: &[u16], s: usize, le: usize) -> Open {
    let is_key = |c: u16| c < 128 && ((c as u8).is_ascii_alphanumeric() || matches!(c as u8, b'_' | b'.' | b'-'));
    let mut p = s;
    let mut export = None;
    if p + 6 < le && word_is(t, p, p + 6, "export") && is_ws(t[p + 6]) {
        export = Some(p);
        p = skip_ws(t, p + 6, le);
    }
    let ks = p;
    while p < le && is_key(t[p]) {
        p += 1;
    }
    let ke = p;
    let eq = skip_ws(t, p, le);
    if ke == ks || eq >= le || t[eq] != ch(b'=') {
        return Open::None;
    }
    if let Some(x) = export {
        o.push(x, x + 6, KEYWORD);
    }
    o.push(ks, ke, KEY);
    let v = skip_ws(t, eq + 1, le);
    if v < le && (t[v] == ch(b'"') || t[v] == ch(b'\'') || t[v] == ch(b'`')) {
        let q = t[v];
        let esc = q == ch(b'"');
        let (end, closed) = quote_end(t, v + 1, le, q, false, esc);
        string_body(o, t, v, end, esc, esc);
        if !closed {
            return Open::Quote { q, triple: false };
        }
        after_quote(o, t, end, le, b"#");
        return Open::None;
    }
    // Unquoted: plain, with $ references; a # after white space starts a comment.
    let mut i = v;
    while i < le {
        if t[i] == ch(b'#') && is_ws(t[i - 1]) {
            o.push(i, le, COMMENT);
            break;
        }
        if t[i] == ch(b'$') {
            if let Some(e) = var_end(t, i, le) {
                o.push(i, e, VARIABLE);
                i = e;
                continue;
            }
        }
        i += 1;
    }
    Open::None
}

/// `[section]`, or `key = value` / `key: value` (the first `=`, else
/// the first `:`). A line with neither stays plain.
fn ini_line(o: &mut Out, t: &[u16], s: usize, le: usize) {
    if t[s] == ch(b'[') {
        let e = t[s..le].iter().position(|&c| c == ch(b']')).map_or_else(|| trim_end(t, s, le), |k| s + k + 1);
        o.push(s, e, ENTITY);
        after_quote(o, t, e, le, b";#");
        return;
    }
    let line = &t[s..le];
    let Some(sep) = line.iter().position(|&c| c == ch(b'=')).or_else(|| line.iter().position(|&c| c == ch(b':'))).map(|k| s + k) else {
        return;
    };
    let ke = trim_end(t, s, sep);
    if ke == s {
        return;
    }
    o.push(s, ke, KEY);
    let v = skip_ws(t, sep + 1, le);
    if v < le && (t[v] == ch(b'"') || t[v] == ch(b'\'')) {
        // INI has no escapes: "C:\dir\" ends at its last quote.
        let (end, _) = quote_end(t, v + 1, le, t[v], false, false);
        o.push(v, end, STRING);
        after_quote(o, t, end, le, b";#");
        return;
    }
    // An inline comment: `;` after white space, or `#` after white space
    // that follows the value (`color = #fff` is a value).
    let mut c = le;
    for i in v..le {
        if is_ws(t[i - 1]) && (t[i] == ch(b';') || (t[i] == ch(b'#') && i > v)) {
            c = i;
            break;
        }
    }
    let ve = trim_end(t, v, c);
    if is_number(t, v, ve) || ["true", "false", "yes", "no", "on", "off"].iter().any(|w| word_is(t, v, ve, w)) {
        o.push(v, ve, CONSTANT);
    }
    o.push(c, le, COMMENT);
}

/// The end of a TOML `[table]` or `[[array]]` header at `s`, or None
/// when the line is a value (a row of a multi-line array: `[1, 2],`).
fn toml_header(t: &[u16], s: usize, le: usize) -> Option<usize> {
    let dbl = s + 1 < le && t[s + 1] == ch(b'[');
    let mut j = s + 1 + usize::from(dbl);
    // The last row of an array has no comma (`  [3]`): a table name that
    // starts with a digit or a sign is a value. (`[2024]` is a legal but rare name.)
    let k = skip_ws(t, j, le);
    if k < le && ((ch(b'0')..=ch(b'9')).contains(&t[k]) || t[k] == ch(b'-') || t[k] == ch(b'+')) {
        return None;
    }
    while j < le {
        let c = t[j];
        if c == ch(b'"') || c == ch(b'\'') {
            let (e, closed) = quote_end(t, j + 1, le, c, false, c == ch(b'"'));
            if !closed {
                return None;
            }
            j = e;
            continue;
        }
        if c == ch(b']') {
            break;
        }
        if matches!(c, 0x5B | 0x7B | 0x2C | 0x3D | 0x23) {
            // [ { , = #
            return None;
        }
        j += 1;
    }
    if j >= le || j == s + 1 + usize::from(dbl) {
        return None;
    }
    let mut e = j + 1;
    if dbl {
        if e < le && t[e] == ch(b']') {
            e += 1;
        } else {
            return None;
        }
    }
    let r = skip_ws(t, e, le);
    (r >= le || t[r] == ch(b'#')).then_some(e)
}

/// `key = value` with a bare, quoted or dotted key; a line with no key is
/// a value (a row of a multi-line array).
fn toml_line(o: &mut Out, t: &[u16], s: usize, le: usize) -> Open {
    let mut j = s;
    let mut eq = None;
    while j < le {
        let c = t[j];
        if c == ch(b'"') || c == ch(b'\'') {
            let (e, closed) = quote_end(t, j + 1, le, c, false, c == ch(b'"'));
            if !closed {
                break;
            }
            j = e;
            continue;
        }
        if c == ch(b'=') {
            eq = Some(j);
            break;
        }
        if !(c < 128 && ((c as u8).is_ascii_alphanumeric() || matches!(c as u8, b'_' | b'-' | b'.' | b' ' | b'\t'))) {
            break;
        }
        j += 1;
    }
    match eq {
        Some(eq) if trim_end(t, s, eq) > s => {
            o.push(s, trim_end(t, s, eq), KEY);
            toml_value(o, t, eq + 1, le)
        }
        _ => toml_value(o, t, s, le),
    }
}

/// TOML values from `i` to the line end: strings, numbers, dates, `true`,
/// `false`, keys of inline tables, a `#` comment.
fn toml_value(o: &mut Out, t: &[u16], mut i: usize, le: usize) -> Open {
    let bare = |c: u16| c < 128 && ((c as u8).is_ascii_alphanumeric() || c == ch(b'_') || c == ch(b'-'));
    // A key of an inline table: `{ a = 1 }`, `{ a.b = 1 }`.
    let keyed = |e: usize| {
        let r = skip_ws(t, e, le);
        r < le && (t[r] == ch(b'=') || t[r] == ch(b'.'))
    };
    while i < le {
        let c = t[i];
        if c == ch(b'#') {
            o.push(i, le, COMMENT);
            return Open::None;
        }
        if c == ch(b'"') || c == ch(b'\'') {
            let triple = i + 2 < le && t[i + 1] == c && t[i + 2] == c;
            let esc = c == ch(b'"');
            let (end, closed) = quote_end(t, i + if triple { 3 } else { 1 }, le, c, triple, esc);
            o.push(i, end, if closed && !triple && keyed(end) { KEY } else { STRING });
            if !closed {
                return if triple { Open::Quote { q: c, triple: true } } else { Open::None };
            }
            i = end;
            continue;
        }
        let digit = |c: u16| (ch(b'0')..=ch(b'9')).contains(&c);
        let signed = (c == ch(b'+') || c == ch(b'-')) && t.get(i + 1).is_some_and(|&n| i + 1 < le && (digit(n) || n == ch(b'i') || n == ch(b'n')));
        if digit(c) || signed {
            let mut j = i + 1;
            while j < le && (bare(t[j]) || t[j] == ch(b'.') || t[j] == ch(b':') || t[j] == ch(b'+')) {
                j += 1;
            }
            o.push(i, j, CONSTANT);
            i = j;
            continue;
        }
        if bare(c) {
            let mut j = i;
            while j < le && bare(t[j]) {
                j += 1;
            }
            if ["true", "false", "inf", "nan"].iter().any(|w| word_is(t, i, j, w)) {
                o.push(i, j, CONSTANT);
            } else if keyed(j) {
                o.push(i, j, KEY);
            }
            i = j;
            continue;
        }
        i += 1;
    }
    Open::None
}

/// `key=value`, `key: value` or `key value`: the key up to the first
/// unescaped `=`, `:` or white space. The value is plain.
fn properties_line(o: &mut Out, t: &[u16], s: usize, le: usize) -> Open {
    let mut j = s;
    while j < le && !(t[j] == ch(b'=') || t[j] == ch(b':') || is_ws(t[j])) {
        j += if t[j] == ch(b'\\') { 2 } else { 1 };
    }
    o.push(s, j.min(le), KEY);
    if ends_with_odd_backslash(t, s, le) {
        Open::Cont
    } else {
        Open::None
    }
}


fn starts_with_bytes(t: &[u16], i: usize, le: usize, pat: &[u8]) -> bool {
    i + pat.len() <= le && pat.iter().enumerate().all(|(k, &b)| t[i + k] == ch(b))
}

fn find_bytes(t: &[u16], from: usize, le: usize, pat: &[u8]) -> Option<usize> {
    if pat.is_empty() || from + pat.len() > le {
        return None;
    }
    (from..=le - pat.len()).find(|&i| starts_with_bytes(t, i, le, pat))
}

/// YAML line: document markers, list prefix, `key: value`, strings, constants,
/// anchors/aliases, tags and `#` comments.
fn yaml_line(o: &mut Out, t: &[u16], s: usize, le: usize) {
    if (starts_with_bytes(t, s, le, b"---") || starts_with_bytes(t, s, le, b"..."))
        && (s + 3 == le || is_ws(t[s + 3]))
    {
        o.push(s, s + 3, KEYWORD);
        after_quote(o, t, s + 3, le, b"#");
        return;
    }
    let mut p = s;
    // Skip leading sequence marker `- ` (can nest: `- - key: val`).
    while p < le && t[p] == ch(b'-') && (p + 1 == le || is_ws(t[p + 1])) {
        p = skip_ws(t, p + 1, le);
    }
    if p >= le {
        return;
    }
    if t[p] == ch(b'#') {
        o.push(p, le, COMMENT);
        return;
    }
    // Find `key:` where `:` is followed by end-of-line or whitespace.
    let mut colon = None;
    if t[p] == ch(b'"') || t[p] == ch(b'\'') {
        let q = t[p];
        let (end, closed) = quote_end(t, p + 1, le, q, false, q == ch(b'"'));
        if closed {
            let r = skip_ws(t, end, le);
            if r < le && t[r] == ch(b':') && (r + 1 == le || is_ws(t[r + 1])) {
                o.push(p, end, KEY);
                colon = Some(r);
            }
        }
    } else {
        let mut i = p;
        while i < le {
            if t[i] == ch(b'#') && i > p && is_ws(t[i - 1]) {
                break;
            }
            if t[i] == ch(b':') && (i + 1 == le || is_ws(t[i + 1])) {
                let ke = trim_end(t, p, i);
                if ke > p {
                    o.push(p, ke, KEY);
                    colon = Some(i);
                }
                break;
            }
            i += 1;
        }
    }
    let v = match colon {
        Some(c) => skip_ws(t, c + 1, le),
        None => p,
    };
    if v >= le {
        return;
    }
    yaml_value(o, t, v, le);
}

fn yaml_value(o: &mut Out, t: &[u16], mut i: usize, le: usize) {
    if t[i] == ch(b'#') {
        o.push(i, le, COMMENT);
        return;
    }
    // Block scalar indicator: |, >, |-, >-, |+, >+
    if t[i] == ch(b'|') || t[i] == ch(b'>') {
        let mut e = i + 1;
        if e < le && (t[e] == ch(b'-') || t[e] == ch(b'+')) {
            e += 1;
        }
        if e == le || is_ws(t[e]) {
            o.push(i, e, KEYWORD);
            after_quote(o, t, e, le, b"#");
            return;
        }
    }
    // Quoted scalar
    if t[i] == ch(b'"') || t[i] == ch(b'\'') {
        let q = t[i];
        let (end, _) = quote_end(t, i + 1, le, q, false, q == ch(b'"'));
        o.push(i, end, STRING);
        after_quote(o, t, end, le, b"#");
        return;
    }
    // Anchor (&name), alias (*name), or tag (!tag)
    if t[i] == ch(b'&') || t[i] == ch(b'*') || t[i] == ch(b'!') {
        let role = if t[i] == ch(b'!') { ENTITY } else { VARIABLE };
        let mut e = i + 1;
        while e < le && !is_ws(t[e]) {
            e += 1;
        }
        o.push(i, e, role);
        let next = skip_ws(t, e, le);
        if next < le {
            yaml_value(o, t, next, le);
        }
        return;
    }
    // Flow collection: scan inline strings, numbers, booleans, comments
    if t[i] == ch(b'[') || t[i] == ch(b'{') {
        while i < le {
            let c = t[i];
            if c == ch(b'#') && i > 0 && is_ws(t[i - 1]) {
                o.push(i, le, COMMENT);
                return;
            }
            if c == ch(b'"') || c == ch(b'\'') {
                let (end, _) = quote_end(t, i + 1, le, c, false, c == ch(b'"'));
                o.push(i, end, STRING);
                i = end;
                continue;
            }
            let is_tok = |x: u16| !is_ws(x) && !matches!(x as u8, b',' | b']' | b'}' | b'[' | b'{' | b':') || x >= 128;
            if is_tok(c) {
                let mut j = i + 1;
                while j < le && is_tok(t[j]) {
                    j += 1;
                }
                let r = skip_ws(t, j, le);
                if r < le && t[r] == ch(b':') {
                    o.push(i, j, KEY);
                } else if is_number(t, i, j) || ["true", "false", "null", "yes", "no", "on", "off", "~"].iter().any(|w| word_is(t, i, j, w)) {
                    o.push(i, j, CONSTANT);
                }
                i = j;
                continue;
            }
            i += 1;
        }
        return;
    }
    // Plain scalar: split off trailing `#` comment after whitespace.
    let mut c = le;
    for j in (i + 1)..le {
        if t[j] == ch(b'#') && is_ws(t[j - 1]) {
            c = j;
            break;
        }
    }
    let ve = trim_end(t, i, c);
    if is_number(t, i, ve) || ["true", "false", "null", "yes", "no", "on", "off", "~"].iter().any(|w| word_is(t, i, ve, w)) {
        o.push(i, ve, CONSTANT);
    }
    o.push(c, le, COMMENT);
}

fn is_xml_name(c: u16) -> bool {
    c >= 128 || (c as u8).is_ascii_alphanumeric() || matches!(c as u8, b'_' | b'-' | b'.' | b':')
}

/// XML line: comments, CDATA, processing instructions, tags, attributes,
/// quoted values, and `&entity;` references.
fn xml_line(o: &mut Out, t: &[u16], ls: usize, le: usize, mut open: Open) -> Open {
    let mut i = ls;
    while i < le {
        match open {
            Open::XmlComment => {
                if let Some(end) = find_bytes(t, i, le, b"-->") {
                    o.push(i, end + 3, COMMENT);
                    i = end + 3;
                    open = Open::None;
                } else {
                    o.push(i, le, COMMENT);
                    return Open::XmlComment;
                }
            }
            Open::XmlCdata => {
                if let Some(end) = find_bytes(t, i, le, b"]]>") {
                    o.push(i, end + 3, STRING);
                    i = end + 3;
                    open = Open::None;
                } else {
                    o.push(i, le, STRING);
                    return Open::XmlCdata;
                }
            }
            _ => {
                let c = t[i];
                if c == ch(b'<') {
                    if starts_with_bytes(t, i, le, b"<!--") {
                        if let Some(end) = find_bytes(t, i + 4, le, b"-->") {
                            o.push(i, end + 3, COMMENT);
                            i = end + 3;
                        } else {
                            o.push(i, le, COMMENT);
                            return Open::XmlComment;
                        }
                    } else if starts_with_bytes(t, i, le, b"<![CDATA[") {
                        if let Some(end) = find_bytes(t, i + 9, le, b"]]>") {
                            o.push(i, end + 3, STRING);
                            i = end + 3;
                        } else {
                            o.push(i, le, STRING);
                            return Open::XmlCdata;
                        }
                    } else if i + 1 < le && (t[i + 1] == ch(b'?') || t[i + 1] == ch(b'!')) {
                        let end = t[i + 2..le].iter().position(|&x| x == ch(b'>')).map_or(le, |k| i + 2 + k + 1);
                        o.push(i, end, KEYWORD);
                        i = end;
                    } else {
                        // Opening or closing tag: `<tag attr="val">` or `</tag>`
                        let mut j = i + 1;
                        if j < le && t[j] == ch(b'/') {
                            j += 1;
                        }
                        let ns = j;
                        while j < le && is_xml_name(t[j]) {
                            j += 1;
                        }
                        if j > ns {
                            o.push(ns, j, ENTITY);
                        }
                        while j < le && t[j] != ch(b'>') {
                            if t[j] == ch(b'"') || t[j] == ch(b'\'') {
                                let (end, _) = quote_end(t, j + 1, le, t[j], false, false);
                                o.push(j, end, STRING);
                                j = end;
                            } else if is_xml_name(t[j]) {
                                let a_s = j;
                                while j < le && is_xml_name(t[j]) {
                                    j += 1;
                                }
                                let r = skip_ws(t, j, le);
                                if r < le && t[r] == ch(b'=') {
                                    o.push(a_s, j, KEY);
                                }
                            } else {
                                j += 1;
                            }
                        }
                        i = (j + 1).min(le);
                    }
                } else if c == ch(b'&') {
                    let mut j = i + 1;
                    if j < le && t[j] == ch(b'#') {
                        j += 1;
                    }
                    while j < le && t[j] < 128 && (t[j] as u8).is_ascii_alphanumeric() && j - i < 16 {
                        j += 1;
                    }
                    if j > i + 1 && j < le && t[j] == ch(b';') {
                        o.push(i, j + 1, CONSTANT);
                        i = j + 1;
                    } else {
                        i += 1;
                    }
                } else {
                    i += 1;
                }
            }
        }
    }
    open
}


// ------------------------------------------------------------ span cache

/// Reusable viewport span cache: repeated repaints (cursor blink, selection,
/// window expose) at the same edit revision and visible range hit in O(1)
/// with zero allocations.
#[derive(Default)]
pub struct SpanCache {
    rev: u64,
    kind: Option<Kind>,
    from: usize,
    to: usize,
    spans: Vec<Span>,
}

impl SpanCache {
    pub fn get(&mut self, rev: u64, k: Kind, t: &[u16], from: usize, to: usize) -> &[Span] {
        if self.kind != Some(k) || self.rev != rev || self.from != from || self.to != to {
            self.spans = spans(k, t, from, to);
            self.rev = rev;
            self.kind = Some(k);
            self.from = from;
            self.to = to;
        }
        &self.spans
    }

    pub fn invalidate(&mut self) {
        self.kind = None;
    }
}

// ------------------------------------------------------------ code languages

/// Binary search a sorted ASCII keyword slice directly against UTF-16 units
/// with zero allocations.
fn kw_in(sorted: &[&[u8]], w: &[u16], nocase: bool) -> bool {
    if w.is_empty() || w.len() > 24 {
        return false;
    }
    sorted
        .binary_search_by(|kw| {
            for (a, &b) in kw.iter().zip(w.iter()) {
                let b_u8 = if b < 128 {
                    if nocase { (b as u8).to_ascii_lowercase() } else { b as u8 }
                } else {
                    return std::cmp::Ordering::Less;
                };
                match a.cmp(&b_u8) {
                    std::cmp::Ordering::Equal => {}
                    ord => return ord,
                }
            }
            kw.len().cmp(&w.len())
        })
        .is_ok()
}

const PY_KW: &[&[u8]] = &[
    b"and", b"as", b"assert", b"async", b"await", b"break", b"case", b"class", b"continue",
    b"def", b"del", b"elif", b"else", b"except", b"finally", b"for", b"from", b"global",
    b"if", b"import", b"in", b"is", b"lambda", b"match", b"nonlocal", b"not", b"or", b"pass",
    b"raise", b"return", b"try", b"while", b"with", b"yield",
];
const PY_CONST: &[&[u8]] = &[b"False", b"None", b"True"];

const RS_KW: &[&[u8]] = &[
    b"Self", b"as", b"async", b"await", b"break", b"const", b"continue", b"crate", b"dyn",
    b"else", b"enum", b"extern", b"fn", b"for", b"if", b"impl", b"in", b"let", b"loop",
    b"match", b"mod", b"move", b"mut", b"pub", b"ref", b"return", b"self", b"static",
    b"struct", b"super", b"trait", b"type", b"unsafe", b"use", b"where", b"while",
];
const RS_CONST: &[&[u8]] = &[b"Err", b"None", b"Ok", b"Some", b"false", b"true"];

const JS_KW: &[&[u8]] = &[
    b"as", b"async", b"await", b"break", b"case", b"catch", b"class", b"const", b"continue",
    b"debugger", b"declare", b"default", b"delete", b"do", b"else", b"enum", b"export",
    b"extends", b"finally", b"for", b"from", b"function", b"get", b"if", b"implements",
    b"import", b"in", b"instanceof", b"interface", b"keyof", b"let", b"new", b"of",
    b"private", b"protected", b"public", b"readonly", b"return", b"set", b"static", b"super",
    b"switch", b"this", b"throw", b"try", b"type", b"typeof", b"var", b"void", b"while",
    b"yield",
];
const JS_CONST: &[&[u8]] = &[b"Infinity", b"NaN", b"false", b"null", b"true", b"undefined"];

const CLIKE_KW: &[&[u8]] = &[
    b"abstract", b"async", b"auto", b"await", b"bool", b"break", b"byte", b"case", b"catch",
    b"chan", b"char", b"class", b"const", b"continue", b"default", b"defer", b"delete", b"do",
    b"double", b"else", b"enum", b"extern", b"fallthrough", b"final", b"finally", b"float",
    b"for", b"foreach", b"func", b"go", b"goto", b"if", b"implements", b"import", b"in",
    b"inline", b"int", b"interface", b"internal", b"long", b"map", b"namespace", b"new",
    b"override", b"package", b"private", b"protected", b"public", b"range", b"readonly",
    b"return", b"sealed", b"select", b"short", b"signed", b"sizeof", b"static", b"string",
    b"struct", b"switch", b"template", b"this", b"throw", b"try", b"type", b"typedef",
    b"typename", b"unsigned", b"using", b"var", b"virtual", b"void", b"volatile", b"while",
];
const CLIKE_CONST: &[&[u8]] = &[b"NULL", b"false", b"iota", b"nil", b"null", b"nullptr", b"true"];

const SH_KW: &[&[u8]] = &[
    b"begin", b"break", b"case", b"catch", b"continue", b"do", b"done", b"elif", b"else",
    b"end", b"esac", b"exit", b"export", b"fi", b"finally", b"for", b"foreach", b"function",
    b"if", b"in", b"local", b"param", b"process", b"return", b"switch", b"then", b"throw",
    b"trap", b"try", b"unset", b"until", b"while",
];
const SH_CONST: &[&[u8]] = &[b"false", b"null", b"true"];

const SQL_KW: &[&[u8]] = &[
    b"alter", b"and", b"as", b"asc", b"between", b"by", b"case", b"create", b"delete",
    b"desc", b"distinct", b"drop", b"else", b"end", b"exists", b"from", b"full", b"group",
    b"having", b"in", b"index", b"inner", b"insert", b"into", b"is", b"join", b"left",
    b"like", b"limit", b"not", b"offset", b"on", b"or", b"order", b"outer", b"primary",
    b"right", b"select", b"set", b"table", b"then", b"union", b"update", b"values", b"view",
    b"when", b"where", b"with",
];
const SQL_CONST: &[&[u8]] = &[b"false", b"null", b"true"];

const CSS_KW: &[&[u8]] = &[b"and", b"from", b"important", b"not", b"only", b"or", b"to"];
const CSS_CONST: &[&[u8]] = &[b"auto", b"inherit", b"initial", b"none", b"transparent", b"unset"];

fn is_ident_start(c: u16) -> bool {
    c < 128 && ((c as u8).is_ascii_alphabetic() || c == ch(b'_'))
}

fn is_ident_cont(c: u16) -> bool {
    c < 128 && ((c as u8).is_ascii_alphanumeric() || c == ch(b'_'))
}

fn code_line(k: Kind, o: &mut Out, t: &[u16], ls: usize, le: usize, mut open: Open) -> Open {
    let mut i = ls;
    if open == Open::BlockComment {
        if let Some(end) = find_bytes(t, i, le, b"*/") {
            o.push(i, end + 2, COMMENT);
            i = end + 2;
            open = Open::None;
        } else {
            o.push(i, le, COMMENT);
            return Open::BlockComment;
        }
    }

    let (kws, consts, nocase) = match k {
        Kind::Python => (PY_KW, PY_CONST, false),
        Kind::Rust => (RS_KW, RS_CONST, false),
        Kind::Js => (JS_KW, JS_CONST, false),
        Kind::CLike => (CLIKE_KW, CLIKE_CONST, false),
        Kind::Shell => (SH_KW, SH_CONST, true),
        Kind::Sql => (SQL_KW, SQL_CONST, true),
        Kind::Css => (CSS_KW, CSS_CONST, true),
        _ => return Open::None,
    };
    let has_slash_comm = matches!(k, Kind::Rust | Kind::Js | Kind::CLike | Kind::Css);
    let has_block_comm = matches!(k, Kind::Rust | Kind::Js | Kind::CLike | Kind::Sql | Kind::Css);
    let has_hash_comm = matches!(k, Kind::Python | Kind::Shell);

    // C/C++ preprocessor directive at line start (`#include`, `#define`, etc.)
    if k == Kind::CLike && i < le && t[i] == ch(b'#') {
        let mut j = skip_ws(t, i + 1, le);
        while j < le && is_ident_cont(t[j]) {
            j += 1;
        }
        o.push(i, j, KEYWORD);
        i = j;
    }

    let mut expect_entity = false;
    while i < le {
        let c = t[i];
        // Comments
        if has_hash_comm && c == ch(b'#') {
            o.push(i, le, COMMENT);
            return Open::None;
        }
        if has_slash_comm && c == ch(b'/') && i + 1 < le && t[i + 1] == ch(b'/') {
            o.push(i, le, COMMENT);
            return Open::None;
        }
        if k == Kind::Sql && c == ch(b'-') && i + 1 < le && t[i + 1] == ch(b'-') {
            o.push(i, le, COMMENT);
            return Open::None;
        }
        if has_block_comm && c == ch(b'/') && i + 1 < le && t[i + 1] == ch(b'*') {
            if let Some(end) = find_bytes(t, i + 2, le, b"*/") {
                o.push(i, end + 2, COMMENT);
                i = end + 2;
                continue;
            }
            o.push(i, le, COMMENT);
            return Open::BlockComment;
        }
        // Python decorators (`@decorator`) or CSS at-rules (`@media`)
        if c == ch(b'@') && matches!(k, Kind::Python | Kind::Css | Kind::Js | Kind::CLike) {
            let mut j = i + 1;
            while j < le && (is_ident_cont(t[j]) || t[j] == ch(b'.') || t[j] == ch(b'-')) {
                j += 1;
            }
            if j > i + 1 {
                o.push(i, j, if k == Kind::Css { KEYWORD } else { ENTITY });
                i = j;
                continue;
            }
        }
        // Shell/PowerShell `$var` / `${var}` / `$env:PATH`, CSS `--var`
        if k == Kind::Shell && c == ch(b'$') {
            if let Some(e) = var_end(t, i, le) {
                o.push(i, e, VARIABLE);
                i = e;
                continue;
            }
        }
        if k == Kind::Css && c == ch(b'-') && i + 1 < le && t[i + 1] == ch(b'-') {
            let mut j = i + 2;
            while j < le && (is_ident_cont(t[j]) || t[j] == ch(b'-')) {
                j += 1;
            }
            if j > i + 2 {
                o.push(i, j, VARIABLE);
                i = j;
                continue;
            }
        }
        // CSS hex colors `#fff` / `#1f1f1f`
        if k == Kind::Css && c == ch(b'#') {
            let mut j = i + 1;
            while j < le && t[j] < 128 && (t[j] as u8).is_ascii_hexdigit() {
                j += 1;
            }
            if j > i + 1 {
                o.push(i, j, CONSTANT);
                i = j;
                continue;
            }
        }
        // Strings (single, double, triple-quoted Python, backtick JS)
        if c == ch(b'"') || c == ch(b'\'') || (k == Kind::Js && c == ch(b'`')) {
            // Rust lifetimes (`'a`, `'static`): do not treat as unclosed char literal.
            if k == Kind::Rust && c == ch(b'\'') {
                let is_char = (i + 2 < le && t[i + 1] != ch(b'\\') && t[i + 2] == ch(b'\''))
                    || (i + 3 < le && t[i + 1] == ch(b'\\') && t[i + 3] == ch(b'\''));
                if !is_char {
                    let mut j = i + 1;
                    while j < le && is_ident_cont(t[j]) {
                        j += 1;
                    }
                    if j > i + 1 {
                        o.push(i, j, VARIABLE);
                        i = j;
                        continue;
                    }
                    i += 1;
                    continue;
                }
            }
            let triple = k == Kind::Python && i + 2 < le && t[i + 1] == c && t[i + 2] == c;
            let esc = c != ch(b'\'') || matches!(k, Kind::Python | Kind::Js | Kind::CLike | Kind::Rust);
            let body_start = i + if triple { 3 } else { 1 };
            let (end, closed) = quote_end(t, body_start, le, c, triple, esc);
            let interp = (k == Kind::Shell && c == ch(b'"')) || (k == Kind::Js && c == ch(b'`'));
            string_body(o, t, i, end, interp, esc);
            if !closed && (triple || (k == Kind::Js && c == ch(b'`')) || k == Kind::Shell) {
                return Open::Quote { q: c, triple };
            }
            i = end;
            continue;
        }
        // Numbers
        if (ch(b'0')..=ch(b'9')).contains(&c) {
            let mut j = i + 1;
            while j < le && (is_ident_cont(t[j]) || t[j] == ch(b'.')) {
                j += 1;
            }
            o.push(i, j, CONSTANT);
            i = j;
            continue;
        }
        // Identifiers, keywords, constants, function/class definitions & calls
        if is_ident_start(c) {
            let mut j = i + 1;
            while j < le && (is_ident_cont(t[j]) || (k == Kind::Css && t[j] == ch(b'-'))) {
                j += 1;
            }
            let w = &t[i..j];
            if expect_entity {
                o.push(i, j, ENTITY);
                expect_entity = false;
            } else if kw_in(kws, w, nocase) {
                o.push(i, j, KEYWORD);
                if matches!(k, Kind::Python | Kind::Rust | Kind::Js | Kind::CLike | Kind::Shell) {
                    expect_entity = kw_in(&[b"class", b"def", b"enum", b"fn", b"func", b"function", b"interface", b"struct", b"trait"], w, false);
                }
            } else if kw_in(consts, w, nocase) {
                o.push(i, j, CONSTANT);
            } else if k == Kind::Css && skip_ws(t, j, le) < le && t[skip_ws(t, j, le)] == ch(b':') {
                o.push(i, j, KEY);
            } else if k == Kind::Rust && j < le && t[j] == ch(b'!') {
                o.push(i, j + 1, ENTITY);
                i = j + 1;
                continue;
            } else if j < le && t[j] == ch(b'(') {
                o.push(i, j, ENTITY);
            }
            i = j;
            continue;
        }
        if !is_ws(c) {
            expect_entity = false;
        }
        i += 1;
    }
    open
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
        let at = src.find(needle).expect("needle");
        let at = src[..at].encode_utf16().count();
        spans(Kind::Json, &t, 0, t.len()).into_iter().find(|s| s.0 == at).map(|(s, e, r)| (r, String::from_utf16_lossy(&t[s..e])))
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
        let covered: usize = spans(Kind::Json, &t, 0, t.len()).iter().map(|s| s.1 - s.0).sum();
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
        let s = spans(Kind::Json, &t, last_inside, last_inside + 5);
        assert_eq!(s.first().map(|s| s.2), Some(COMMENT));
        let after = src.find("\"after\"").unwrap();
        assert_eq!(spans(Kind::Json, &t, after, after + 1).first().map(|s| s.2), Some(KEY));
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
        let s = spans(Kind::Json, &t, b, b + 8);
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
        let s = spans(Kind::Json, &t, 0, t.len());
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

    /// The text of each span, with its role.
    fn all(k: Kind, src: &str) -> Vec<(u8, String)> {
        let t = w(src);
        spans(k, &t, 0, t.len()).into_iter().map(|(s, e, r)| (r, String::from_utf16_lossy(&t[s..e]))).collect()
    }

    fn r(role: u8, s: &str) -> (u8, String) {
        (role, s.to_string())
    }

    #[test]
    fn env_keys_values_comments_export_and_references() {
        let src = "export API_KEY=\"abc\" # note\nPORT=8080\n# full comment\nEMPTY=\nURL=http://x/${HOST}:$PORT/a#b";
        assert_eq!(
            all(Kind::Env, src),
            vec![
                r(KEYWORD, "export"),
                r(KEY, "API_KEY"),
                r(STRING, "\"abc\""),
                r(COMMENT, "# note"),
                r(KEY, "PORT"),
                r(COMMENT, "# full comment"),
                r(KEY, "EMPTY"),
                r(KEY, "URL"),
                r(VARIABLE, "${HOST}"),
                r(VARIABLE, "$PORT"),
            ]
        );
    }

    #[test]
    fn env_a_hash_inside_quotes_is_text_and_after_a_space_is_a_comment() {
        assert_eq!(all(Kind::Env, "PASS=\"a # b\" # c"), vec![r(KEY, "PASS"), r(STRING, "\"a # b\""), r(COMMENT, "# c")]);
        assert_eq!(all(Kind::Env, "PASS='a#b'#c"), vec![r(KEY, "PASS"), r(STRING, "'a#b'"), r(COMMENT, "#c")]);
        assert_eq!(all(Kind::Env, "COLOR=#fff"), vec![r(KEY, "COLOR")]);
        assert_eq!(all(Kind::Env, "COLOR= #fff"), vec![r(KEY, "COLOR"), r(COMMENT, "#fff")]);
    }

    #[test]
    fn env_an_equals_sign_inside_a_value_is_text() {
        assert_eq!(all(Kind::Env, "DSN=postgres://u:p@h/db?sslmode=require&a=b"), vec![r(KEY, "DSN")]);
        assert_eq!(all(Kind::Env, "B64=\"YWJj==\""), vec![r(KEY, "B64"), r(STRING, "\"YWJj==\"")]);
    }

    #[test]
    fn env_export_with_an_empty_value_and_lines_with_no_equals_sign() {
        assert_eq!(all(Kind::Env, "export KEY="), vec![r(KEYWORD, "export"), r(KEY, "KEY")]);
        assert_eq!(all(Kind::Env, "export KEY"), vec![]);
        assert_eq!(all(Kind::Env, "just some words"), vec![]);
        assert_eq!(all(Kind::Env, "=value"), vec![]);
        assert_eq!(all(Kind::Env, "export=1"), vec![r(KEY, "export")]);
        assert_eq!(all(Kind::Env, "  KEY = value"), vec![r(KEY, "KEY")]);
        assert_eq!(all(Kind::Env, "A=\"\"\nB=''"), vec![r(KEY, "A"), r(STRING, "\"\""), r(KEY, "B"), r(STRING, "''")]);
    }

    #[test]
    fn env_single_quotes_and_escapes_keep_references_as_text() {
        assert_eq!(all(Kind::Env, "A='$HOME ${X}'"), vec![r(KEY, "A"), r(STRING, "'$HOME ${X}'")]);
        assert_eq!(all(Kind::Env, r#"A="x\"y\$Z $W""#), vec![r(KEY, "A"), r(STRING, r#""x\"y\$Z "#), r(VARIABLE, "$W"), r(STRING, "\"")]);
        assert_eq!(all(Kind::Env, "A=\"${OPEN\""), vec![r(KEY, "A"), r(STRING, "\"${OPEN\"")]);
        assert_eq!(all(Kind::Env, "A=$1 $"), vec![r(KEY, "A")]);
    }

    #[test]
    fn env_crlf_lines() {
        assert_eq!(all(Kind::Env, "A=1\r\nB=\"x\"\r\n# c\r\nC=2"), vec![r(KEY, "A"), r(KEY, "B"), r(STRING, "\"x\""), r(COMMENT, "# c"), r(KEY, "C")]);
    }

    #[test]
    fn env_a_quoted_value_may_span_lines() {
        let src = "KEY=\"line1\nline2 $V\nend\" # c\nNEXT=1";
        assert_eq!(
            all(Kind::Env, src),
            vec![r(KEY, "KEY"), r(STRING, "\"line1"), r(STRING, "line2 "), r(VARIABLE, "$V"), r(STRING, "end\""), r(COMMENT, "# c"), r(KEY, "NEXT")]
        );
        // A view that starts inside the value finds it.
        let t = w(src);
        let at = src.find("line2").unwrap();
        assert_eq!(spans(Kind::Env, &t, at, at + 1).first().map(|s| s.2), Some(STRING));
    }

    #[test]
    fn ini_sections_keys_values_and_comments() {
        let src = "; top\r\n[server]\r\nhost = example.com\r\nport=8080\r\nenabled = true\r\nFlag: yes\r\n# off = 1\r\nname = \"a ; b\" ; c\r\n[remote \"origin\"] ; r";
        assert_eq!(
            all(Kind::Ini, src),
            vec![
                r(COMMENT, "; top"),
                r(ENTITY, "[server]"),
                r(KEY, "host"),
                r(KEY, "port"),
                r(CONSTANT, "8080"),
                r(KEY, "enabled"),
                r(CONSTANT, "true"),
                r(KEY, "Flag"),
                r(CONSTANT, "yes"),
                r(COMMENT, "# off = 1"),
                r(KEY, "name"),
                r(STRING, "\"a ; b\""),
                r(COMMENT, "; c"),
                r(ENTITY, "[remote \"origin\"]"),
                r(COMMENT, "; r"),
            ]
        );
    }

    #[test]
    fn ini_hard_cases() {
        // A hash right after the separator is a value; after the value, a comment.
        assert_eq!(all(Kind::Ini, "color = #fff"), vec![r(KEY, "color")]);
        assert_eq!(all(Kind::Ini, "color = red # warm"), vec![r(KEY, "color"), r(COMMENT, "# warm")]);
        assert_eq!(all(Kind::Ini, "a=b#c"), vec![r(KEY, "a")]);
        // The first = wins over a : (URLs, .npmrc keys).
        assert_eq!(all(Kind::Ini, "url = http://h:80/?a=b"), vec![r(KEY, "url")]);
        assert_eq!(all(Kind::Ini, "//registry.npmjs.org/:_authToken=x"), vec![r(KEY, "//registry.npmjs.org/:_authToken")]);
        assert_eq!(all(Kind::Ini, "just some text"), vec![]);
        assert_eq!(all(Kind::Ini, "= value"), vec![]);
        assert_eq!(all(Kind::Ini, "empty ="), vec![r(KEY, "empty")]);
        // No escapes in INI: a Windows path keeps its closing quote.
        assert_eq!(all(Kind::Ini, r#"path = "C:\dir\" ; c"#), vec![r(KEY, "path"), r(STRING, r#""C:\dir\""#), r(COMMENT, "; c")]);
        assert_eq!(all(Kind::Ini, "n = -1.5\nh = 0x1F\nv = 1.2.3\nr = 1e5"), vec![r(KEY, "n"), r(CONSTANT, "-1.5"), r(KEY, "h"), r(CONSTANT, "0x1F"), r(KEY, "v"), r(KEY, "r"), r(CONSTANT, "1e5")]);
        assert_eq!(all(Kind::Ini, "[open"), vec![r(ENTITY, "[open")]);
    }

    #[test]
    fn toml_tables_keys_and_values() {
        let src = "# c\n[package]\nname = \"x\" # n\nversion = 1.5\ndate = 1979-05-27T07:32:00Z\nok = true\na.b = -inf\n\"quoted key\" = 'C:\\p'\n[[bin]]\np = { x = 1, \"y\" = \"s\" }";
        assert_eq!(
            all(Kind::Toml, src),
            vec![
                r(COMMENT, "# c"),
                r(ENTITY, "[package]"),
                r(KEY, "name"),
                r(STRING, "\"x\""),
                r(COMMENT, "# n"),
                r(KEY, "version"),
                r(CONSTANT, "1.5"),
                r(KEY, "date"),
                r(CONSTANT, "1979-05-27T07:32:00Z"),
                r(KEY, "ok"),
                r(CONSTANT, "true"),
                r(KEY, "a.b"),
                r(CONSTANT, "-inf"),
                r(KEY, "\"quoted key\""),
                r(STRING, "'C:\\p'"),
                r(ENTITY, "[[bin]]"),
                r(KEY, "p"),
                r(KEY, "x"),
                r(CONSTANT, "1"),
                r(KEY, "\"y\""),
                r(STRING, "\"s\""),
            ]
        );
    }

    #[test]
    fn toml_multi_line_strings_and_arrays() {
        let src = "s = \"\"\"\none # not a comment\ntwo\"\"\" # c\nlist = [\n  [1, 2],\n  \"a=b\", # c\n]\nk = 'a # b'";
        assert_eq!(
            all(Kind::Toml, src),
            vec![
                r(KEY, "s"),
                r(STRING, "\"\"\""),
                r(STRING, "one # not a comment"),
                r(STRING, "two\"\"\""),
                r(COMMENT, "# c"),
                r(KEY, "list"),
                r(CONSTANT, "1"),
                r(CONSTANT, "2"),
                r(STRING, "\"a=b\""),
                r(COMMENT, "# c"),
                r(KEY, "k"),
                r(STRING, "'a # b'"),
            ]
        );
        let t = w(src);
        let at = src.find("one").unwrap();
        assert_eq!(spans(Kind::Toml, &t, at, at + 1), vec![(at, at + "one # not a comment".len(), STRING)]);
    }

    #[test]
    fn toml_the_last_row_of_an_array_is_no_table() {
        assert_eq!(all(Kind::Toml, "m = [\n  [1, 2],\n  [3]\n]\n[t]"), vec![r(KEY, "m"), r(CONSTANT, "1"), r(CONSTANT, "2"), r(CONSTANT, "3"), r(ENTITY, "[t]")]);
        assert_eq!(all(Kind::Toml, "[ -1 ]\n[[ x ]]"), vec![r(CONSTANT, "-1"), r(ENTITY, "[[ x ]]")]);
    }

    #[test]
    fn properties_keys_comments_and_continued_lines() {
        let src = "# c\r\n! c\r\nkey=value\r\nk2: v\r\nk3 v w\r\na\\=b=c\r\nlong = one \\\r\n  two=three\r\nx=1\\\\\r\ny=2";
        assert_eq!(
            all(Kind::Properties, src),
            vec![r(COMMENT, "# c"), r(COMMENT, "! c"), r(KEY, "key"), r(KEY, "k2"), r(KEY, "k3"), r(KEY, "a\\=b"), r(KEY, "long"), r(KEY, "x"), r(KEY, "y")]
        );
    }

    #[test]
    fn the_line_family_goes_by_file_name() {
        let cases = [
            (".env", Kind::Env),
            (r"C:\app\.env.local", Kind::Env),
            (".ENV.production", Kind::Env),
            ("prod.env", Kind::Env),
            ("a.ini", Kind::Ini),
            ("desktop.ini", Kind::Ini),
            ("setup.cfg", Kind::Ini),
            ("nginx.conf", Kind::Ini),
            ("driver.inf", Kind::Ini),
            (r"C:\r\.editorconfig", Kind::Ini),
            (".gitconfig", Kind::Ini),
            (".npmrc", Kind::Ini),
            ("Cargo.toml", Kind::Toml),
            ("Cargo.lock", Kind::Toml),
            ("app.properties", Kind::Properties),
            (".env.json", Kind::Json),
            ("a.json", Kind::Json),
        ];
        for (p, k) in cases {
            assert_eq!(kind(p), Some(k), "{p}");
        }
        for p in ["a.txt", "env", "x.envy", "my.env.txt", "a.reg", "Makefile", "", ".envrc"] {
            assert_eq!(kind(p), None, "{p}");
        }
    }

    /// Non-ASCII text next to each character the line lexers look for, in
    /// many orders: no panic, and the spans stay in order and in the text.
    #[test]
    fn line_lexers_survive_hostile_text() {
        let parts = ["\"", "'", "`", "\\", "$", "{", "}", "=", ":", "#", ";", "!", "[", "]", "é", "😀", " ", "\n", "\r", "x", "1", "export ", "\"\"\"", "-"];
        let mut seed: u32 = 12345;
        for _ in 0..3000 {
            let mut s = String::new();
            for _ in 0..12 {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                s.push_str(parts[(seed >> 16) as usize % parts.len()]);
            }
            let t = w(&s);
            for k in [Kind::Env, Kind::Ini, Kind::Toml, Kind::Properties, Kind::Yaml, Kind::Xml, Kind::Python, Kind::Rust, Kind::Js, Kind::CLike, Kind::Shell, Kind::Sql, Kind::Css] {
                for from in 0..=t.len() {
                    let sp = spans(k, &t, from, t.len());
                    let mut last = 0;
                    for &(a, b, _) in &sp {
                        assert!(a < b && b <= t.len() && a >= last, "{k:?} {s:?} {sp:?}");
                        last = b;
                    }
                }
            }
        }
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

    #[test]
    fn yaml_and_xml_file_names() {
        for (p, k) in [
            ("ci.yml", Kind::Yaml),
            ("config.yaml", Kind::Yaml),
            ("RENotepad.manifest", Kind::Xml),
            ("App.csproj", Kind::Xml),
            ("icon.svg", Kind::Xml),
            ("web.config", Kind::Xml),
            ("a.xml", Kind::Xml),
        ] {
            assert_eq!(kind(p), Some(k), "{p}");
        }
    }

    #[test]
    fn yaml_colors_keys_values_and_comments() {
        let src = "---\nname: \"RENotepad\"\nport: 8080 # default\nenabled: true\nurl: https://example.com\n- item_key: &anc value\n";
        let t = w(src);
        let sp = spans(Kind::Yaml, &t, 0, t.len());
        let find_role = |needle: &str| {
            let at = src.find(needle).unwrap();
            sp.iter().find(|&&(a, _, _)| a == at).map(|&(_, _, r)| r)
        };
        assert_eq!(find_role("---"), Some(KEYWORD));
        assert_eq!(find_role("name"), Some(KEY));
        assert_eq!(find_role("\"RENotepad\""), Some(STRING));
        assert_eq!(find_role("8080"), Some(CONSTANT));
        assert_eq!(find_role("# default"), Some(COMMENT));
        assert_eq!(find_role("true"), Some(CONSTANT));
        assert_eq!(find_role("url"), Some(KEY));
        assert_eq!(find_role("item_key"), Some(KEY));
        assert_eq!(find_role("&anc"), Some(VARIABLE));
    }

    #[test]
    fn xml_colors_tags_attrs_comments_and_entities() {
        let src = "<?xml version=\"1.0\"?>\n<!-- multi\nline -->\n<root id=\"42\">a &amp; b</root>\n";
        let t = w(src);
        let sp = spans(Kind::Xml, &t, 0, t.len());
        let find_role = |needle: &str| {
            let at = src.find(needle).unwrap();
            sp.iter().find(|&&(a, _, _)| a == at).map(|&(_, _, r)| r)
        };
        assert_eq!(find_role("<?xml"), Some(KEYWORD));
        assert_eq!(find_role("<!-- multi"), Some(COMMENT));
        assert_eq!(find_role("line -->"), Some(COMMENT));
        assert_eq!(find_role("root"), Some(ENTITY));
        assert_eq!(find_role("id"), Some(KEY));
        assert_eq!(find_role("\"42\""), Some(STRING));
        assert_eq!(find_role("&amp;"), Some(CONSTANT));
    }

    #[test]
    fn programming_languages_go_by_file_name() {
        for (p, k) in [
            ("app.py", Kind::Python),
            ("main.rs", Kind::Rust),
            ("index.ts", Kind::Js),
            ("App.tsx", Kind::Js),
            ("server.go", Kind::CLike),
            ("lib.cpp", Kind::CLike),
            ("Program.cs", Kind::CLike),
            ("build.ps1", Kind::Shell),
            ("deploy.sh", Kind::Shell),
            ("schema.sql", Kind::Sql),
            ("styles.css", Kind::Css),
            ("index.html", Kind::Xml),
        ] {
            assert_eq!(kind(p), Some(k), "{p}");
        }
    }

    #[test]
    fn python_and_rust_color_keywords_defs_strings_and_comments() {
        let py = "@cache\ndef greet(name):\n    # say hi\n    msg = \"hello\"\n    return True\n";
        let t = w(py);
        let sp = spans(Kind::Python, &t, 0, t.len());
        let find_role = |needle: &str| {
            let at = py.find(needle).unwrap();
            sp.iter().find(|&&(a, _, _)| a == at).map(|&(_, _, r)| r)
        };
        assert_eq!(find_role("@cache"), Some(ENTITY));
        assert_eq!(find_role("def"), Some(KEYWORD));
        assert_eq!(find_role("greet"), Some(ENTITY));
        assert_eq!(find_role("# say hi"), Some(COMMENT));
        assert_eq!(find_role("\"hello\""), Some(STRING));
        assert_eq!(find_role("True"), Some(CONSTANT));

        let rs = "/* block\ncomment */\npub fn main() {\n    let x: &'static str = \"ok\";\n    println!(\"{}\", x);\n}\n";
        let tr = w(rs);
        let spr = spans(Kind::Rust, &tr, 0, tr.len());
        let fr = |needle: &str| {
            let at = rs.find(needle).unwrap();
            spr.iter().find(|&&(a, _, _)| a == at).map(|&(_, _, r)| r)
        };
        assert_eq!(fr("/* block"), Some(COMMENT));
        assert_eq!(fr("comment */"), Some(COMMENT));
        assert_eq!(fr("pub"), Some(KEYWORD));
        assert_eq!(fr("main"), Some(ENTITY));
        assert_eq!(fr("'static"), Some(VARIABLE));
        assert_eq!(fr("println!"), Some(ENTITY));
    }

    #[test]
    fn org_mode_colors_headings_todos_tags_timestamps_links_and_blocks() {
        assert_eq!(kind("notes.org"), Some(Kind::Org));
        let doc = "#+TITLE: Roadmap\n* TODO Ship v2 :work:release:\n** DONE Archive\nSee <2026-05-01 Fri> and [[https://example.com][Docs]] with *bold* /ital/ ~code~.\n#+BEGIN_SRC rust\nfn main() {}\n#+END_SRC\n";
        let t = w(doc);
        let sp = spans(Kind::Org, &t, 0, t.len());
        let fr = |needle: &str| {
            let at = doc.find(needle).unwrap();
            sp.iter().find(|&&(a, _, _)| a == at).map(|&(_, _, r)| r)
        };
        assert_eq!(fr("#+TITLE:"), Some(KEYWORD));
        assert_eq!(fr("Roadmap"), Some(STRING));
        assert_eq!(fr("TODO"), Some(KEYWORD));
        assert_eq!(fr(":work:release:"), Some(VARIABLE));
        assert_eq!(fr("DONE"), Some(CONSTANT));
        assert_eq!(fr("<2026-05-01 Fri>"), Some(CONSTANT));
        assert_eq!(fr("*bold*"), Some(KEY));
        assert_eq!(fr("/ital/"), Some(VARIABLE));
        assert_eq!(fr("~code~"), Some(STRING));
        assert_eq!(fr("#+BEGIN_SRC"), Some(KEYWORD));
        assert_eq!(fr("fn main() {}"), Some(STRING));
        assert_eq!(fr("#+END_SRC"), Some(KEYWORD));
    }

    #[test]
    fn drive_lookback_stays_within_the_unit_budget_on_minified_lines() {
        // 200 lines of 10k units above the viewport: the lookback must stop
        // at LOOKBACK_UNITS, not walk all 200 lines at each paint.
        let mut src = String::new();
        for _ in 0..200 {
            src.push_str(&"x".repeat(10_000));
            src.push(char::from(10u8));
        }
        src.push_str("/*"); src.push(char::from(10u8)); src.push_str("notdone"); src.push(char::from(10u8));
        let t = w(&src);
        let from = t.windows(7).position(|w| *w == [110u16, 111, 116, 100, 111, 110, 101]).unwrap();
        let t0 = std::time::Instant::now();
        let s = spans(Kind::Rust, &t, from, from + 7);
        let limit = if cfg!(debug_assertions) { std::time::Duration::from_secs(2) } else { std::time::Duration::from_millis(150) };
        assert!(t0.elapsed() < limit, "{:?}", t0.elapsed());
        assert_eq!(s.first().map(|x| x.2), Some(COMMENT));
    }

    #[test]
    fn unterminated_org_links_do_not_rescan_to_eol() {
        let mut src = "[[".repeat(5_000);
        src.push_str("\n[[https://example.com][Docs]]\n");
        let t = w(&src);
        let t0 = std::time::Instant::now();
        let sp = spans(Kind::Org, &t, 0, t.len());
        let limit = if cfg!(debug_assertions) { std::time::Duration::from_secs(2) } else { std::time::Duration::from_millis(150) };
        assert!(t0.elapsed() < limit, "{:?}", t0.elapsed());
        let at = src[..src.rfind("[[https").unwrap()].encode_utf16().count();
        assert!(sp.iter().any(|&(a, _, r)| a == at && r == STRING), "{sp:?}");
        assert_eq!(sp.iter().filter(|&&(_, _, r)| r == ENTITY).count(), 1);
        assert_eq!(sp.iter().filter(|&&(_, _, r)| r == STRING).count(), 1);
        // Behavior on valid links is unchanged.
        let src2 = "See [[https://example.com][Docs]] and [[plain]] here.";
        let t2 = w(src2);
        let sp2 = spans(Kind::Org, &t2, 0, t2.len());
        assert!(sp2.iter().any(|&(a, _, r)| a == 4 && r == STRING));
        assert!(sp2.iter().any(|&(a, _, r)| a == src2.find("[[plain]]").unwrap() && r == ENTITY));
    }

    #[test]
    fn unterminated_block_openers_consume_the_line_once() {
        // The first unterminated opener already consumes to EOL and sets the
        // multi-line state; later openers on the line must not rescan.
        for (kind, src) in [
            (Kind::Xml, "<!-- a <!-- b <!-- c\nrest --> tail"),
            (Kind::Xml, "<![CDATA[ a <![CDATA[ b\nrest ]]> tail"),
            (Kind::Rust, "/* a /* b /* c\nrest */ tail"),
            (Kind::Json, "/* a /* b\n\"k\": 1 */ \"after\": 2"),
        ] {
            let t = w(src);
            let t0 = std::time::Instant::now();
            let sp = spans(kind, &t, 0, t.len());
            let limit = if cfg!(debug_assertions) { std::time::Duration::from_secs(2) } else { std::time::Duration::from_millis(150) };
            assert!(t0.elapsed() < limit, "{:?}", t0.elapsed());
            assert!(sp.iter().any(|&(_, _, r)| r == COMMENT || r == STRING), "{src}: {sp:?}");
        }
        // The line after an unterminated opener is inside the construct.
        let src = "<!-- a\ninside\n-->tail";
        let t = w(src);
        let sp = spans(Kind::Xml, &t, 0, t.len());
        assert!(sp.iter().any(|&(a, _, r)| a == src.find("inside").unwrap() && r == COMMENT));
    }
}
