//! Find in files: the text search behind the folder pane, with no window in it.
//!
//! One thread walks the folder and hands the files, in the order of the tree, to
//! the readers. A reader looks at the raw bytes first when the text is plain
//! ASCII, so a file with no match is never decoded. The results come out in the
//! order of the walk, a batch at a time.

use crate::app::{route_doc_kind, DocKind};
use crate::encoding::{self, Encoding};
use crate::text;
use memchr::{memchr, memchr2, memmem};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::{Duration, Instant};
use windows_sys::Win32::Storage::FileSystem::*;

/// The search stops after this many matches.
pub const MAX_HITS: usize = 10_000;
/// A larger file is skipped.
const MAX_FILE: u64 = 50 << 20;
/// A null byte in this many first bytes means a binary file.
const HEAD: usize = 1024;
/// The slow matchers take this many bytes at a time, in whole lines, and look at the stop flag between.
const CHUNK: usize = 1 << 20;
const POST_EVERY: Duration = Duration::from_millis(50);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub text: String,
    pub match_case: bool,
    pub regex: bool,
    /// File names such as "*.md;*.txt". Empty: all files.
    pub pattern: String,
}

/// The matches of one file. The row texts are in one string.
#[derive(Debug, Default)]
pub struct FileHits {
    /// The path under the root, with '/'.
    pub rel: String,
    /// (line, end of its row text in labels)
    hits: Vec<(u32, u32)>,
    labels: String,
}

impl FileHits {
    pub fn len(&self) -> usize {
        self.hits.len()
    }

    pub fn line(&self, i: usize) -> usize {
        self.hits[i].0 as usize
    }

    /// The row text of match i: its line number and the part of the line around it.
    pub fn label(&self, i: usize) -> &str {
        let from = if i == 0 { 0 } else { self.hits[i - 1].1 as usize };
        &self.labels[from..self.hits[i].1 as usize]
    }
}

/// What the search found since the last batch.
#[derive(Debug, Default)]
pub struct Batch {
    pub files: Vec<FileHits>,
    /// Set in the last one.
    pub done: Option<Done>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Done {
    /// The files whose text was searched.
    pub searched: usize,
    /// There are more than MAX_HITS matches.
    pub capped: bool,
}

// ---------------------------------------------------------------- matching

// One for each search, and never in a list: a box would only add a step to each file.
#[allow(clippy::large_enum_variant)]
pub enum Matcher {
    /// The bytes as they are: Match case, or a text with no upper and lower case.
    Exact { find: memmem::Finder<'static>, ascii: bool },
    /// ASCII letters in both cases. rare is the place of the least common byte.
    NoCase { low: Vec<u8>, rare: usize },
    /// Other alphabets in both cases, by the rules of Windows as in Find.
    Nls(Vec<u16>),
    Regex(regex_lite::Regex),
}

/// How common a letter is in text and code. A higher number is less common.
fn rarity(b: u8) -> usize {
    b" etaoinsrlcdupmhfgbyvwkxjqz".iter().position(|&c| c == b).unwrap_or(20)
}

fn find_no_case(hay: &[u8], low: &[u8], rare: usize, mut from: usize) -> Option<usize> {
    let (a, b) = (low[rare], low[rare].to_ascii_uppercase());
    from += rare;
    loop {
        let at = from + memchr2(a, b, hay.get(from..)?)?;
        let start = at - rare;
        if hay.get(start..start + low.len())?.eq_ignore_ascii_case(low) {
            return Some(start);
        }
        from = at + 1;
    }
}

/// text in pieces of whole lines. false = g stopped it.
fn chunks(text: &str, stop: &AtomicBool, g: &mut dyn FnMut(usize, &str) -> bool) {
    let b = text.as_bytes();
    let mut pos = 0;
    while pos < b.len() {
        let want = pos + CHUNK;
        let end = if want >= b.len() { b.len() } else { memchr(b'\n', &b[want..]).map_or(b.len(), |i| want + i + 1) };
        if stop.load(Ordering::Relaxed) || !g(pos, &text[pos..end]) {
            return;
        }
        pos = end;
    }
}

impl Matcher {
    /// Err = the regular expression is not valid.
    pub fn new(q: &Query) -> Result<Matcher, String> {
        if q.regex {
            let opts = text::SearchOpts { match_case: q.match_case, mode: text::SearchMode::Regex, ..Default::default() };
            return text::build_regex(&q.text, opts).map(Matcher::Regex);
        }
        let one_case = |c: char| c.to_lowercase().eq([c]) && c.to_uppercase().eq([c]);
        if q.match_case || q.text.chars().all(one_case) {
            return Ok(Matcher::Exact { find: memmem::Finder::new(q.text.as_bytes()).into_owned(), ascii: q.text.is_ascii() });
        }
        if q.text.is_ascii() {
            let low = q.text.to_ascii_lowercase().into_bytes();
            let rare = (0..low.len()).max_by_key(|&i| rarity(low[i])).unwrap_or(0);
            return Ok(Matcher::NoCase { low, rare });
        }
        Ok(Matcher::Nls(q.text.encode_utf16().collect()))
    }

    /// The raw bytes of a file that is not UTF-16 show that it has no match.
    fn rejects(&self, raw: &[u8]) -> bool {
        match self {
            Matcher::Exact { find, ascii } => *ascii && find.find(raw).is_none(),
            Matcher::NoCase { low, rare } => find_no_case(raw, low, *rare, 0).is_none(),
            _ => false,
        }
    }

    /// Give each match (start, end) in bytes to f, until it says false. An empty
    /// match of a regular expression does not count.
    fn each(&self, text: &str, stop: &AtomicBool, f: &mut dyn FnMut(usize, usize) -> bool) {
        match self {
            Matcher::Exact { find, .. } => {
                let n = find.needle().len();
                for at in find.find_iter(text.as_bytes()) {
                    if stop.load(Ordering::Relaxed) || !f(at, at + n) {
                        return;
                    }
                }
            }
            Matcher::NoCase { low, rare } => {
                let mut pos = 0;
                while let Some(at) = find_no_case(text.as_bytes(), low, *rare, pos) {
                    pos = at + low.len();
                    if stop.load(Ordering::Relaxed) || !f(at, pos) {
                        return;
                    }
                }
            }
            Matcher::Nls(pat) => chunks(text, stop, &mut |base, part| {
                let units: Vec<u16> = part.encode_utf16().collect();
                let (mut chars, mut unit, mut byte) = (part.chars(), 0, 0);
                let mut byte_at = |to: usize| {
                    while unit < to {
                        let Some(c) = chars.next() else { break };
                        unit += c.len_utf16();
                        byte += c.len_utf8();
                    }
                    byte
                };
                let mut pos = 0;
                while let Some((s, l)) = units.get(pos..).and_then(|u| text::nls_find(u, pat, false, false)) {
                    let (a, b) = (byte_at(pos + s), byte_at(pos + s + l));
                    pos += s + l;
                    if stop.load(Ordering::Relaxed) || !f(base + a, base + b) {
                        return false;
                    }
                }
                true
            }),
            Matcher::Regex(re) => chunks(text, stop, &mut |base, part| {
                for m in re.find_iter(part) {
                    if stop.load(Ordering::Relaxed) || (m.end() > m.start() && !f(base + m.start(), base + m.end())) {
                        return false;
                    }
                }
                true
            }),
        }
    }
}

/// Counts the lines up to a match, as the editor does: CRLF, LF and CR end one.
#[derive(Default)]
struct Lines {
    line: usize,
    start: usize,
    pos: usize,
}

impl Lines {
    fn advance(&mut self, t: &[u8], to: usize) {
        while self.pos < to {
            let Some(i) = memchr2(b'\n', b'\r', &t[self.pos..to]) else {
                self.pos = to;
                return;
            };
            let at = self.pos + i;
            self.pos = if t[at] == b'\r' && t.get(at + 1) == Some(&b'\n') { at + 2 } else { at + 1 };
            self.start = self.pos;
            self.line += 1;
        }
    }
}

/// The row text of the match at a: the line number, then the line from its first
/// letter. A match far in the line starts it a few letters before the match, so
/// a narrow pane shows it. It never reads more than a short part of a long line.
fn push_label(out: &mut String, line: usize, text: &str, start: usize, a: usize) {
    const FAR: usize = 24;
    const LEAD: usize = 12;
    const MAX: usize = 160;
    let before = &text[start.min(a)..a];
    let back = |n: usize| before.char_indices().rev().nth(n - 1).map(|(i, _)| i);
    let indent = |i: usize| i <= 512 && before[..i].trim_start().is_empty();
    let (mut from, mut cut) = (0, false);
    if let Some(i) = back(FAR).filter(|&i| !indent(i)) {
        (from, cut) = (back(LEAD).unwrap_or(i), true);
    }
    if !cut {
        let i = back(FAR).unwrap_or(0);
        from = i + (before[i..].len() - before[i..].trim_start().len());
    }
    out.push_str(&line.to_string());
    out.push_str(": ");
    if cut {
        out.push('\u{2026}');
    }
    for (n, c) in text[start.min(a) + from..].chars().enumerate() {
        if c == '\n' || c == '\r' {
            break;
        }
        if n == MAX {
            out.push('\u{2026}');
            break;
        }
        out.push(if c.is_control() { ' ' } else { c });
    }
}

/// All matches of a text, or None. One more than MAX_HITS shows that there are more.
fn search_text(m: &Matcher, text: &str, rel: &str, stop: &AtomicBool) -> Option<FileHits> {
    let mut out = FileHits::default();
    let mut lines = Lines::default();
    m.each(text, stop, &mut |a, _| {
        lines.advance(text.as_bytes(), a);
        push_label(&mut out.labels, lines.line + 1, text, lines.start, a);
        out.hits.push((lines.line as u32 + 1, out.labels.len() as u32));
        out.hits.len() <= MAX_HITS
    });
    if out.hits.is_empty() {
        return None;
    }
    out.rel = rel.to_string();
    Some(out)
}

/// Where a match is in the text of its tab now, as (start, end) in UTF-16 units.
/// The tab can differ from what was searched (an edit, JSON opened with new line
/// breaks): the match of the same number, else the one with the nearest line.
pub fn locate(q: &Query, tab: &[u16], line: usize, nth: usize, total: usize) -> Option<(usize, usize)> {
    let m = Matcher::new(q).ok()?;
    let s = String::from_utf16_lossy(tab);
    let mut all: Vec<(usize, usize, usize)> = Vec::new();
    let mut lines = Lines::default();
    m.each(&s, &AtomicBool::new(false), &mut |a, b| {
        lines.advance(s.as_bytes(), a);
        all.push((lines.line + 1, a, b));
        all.len() <= MAX_HITS
    });
    let same = all.get(nth).filter(|h| h.0 == line || all.len() == total);
    let &(_, a, b) = same.or_else(|| all.iter().min_by_key(|h| h.0.abs_diff(line)))?;
    let start = s[..a].encode_utf16().count();
    Some((start, start + s[a..b].encode_utf16().count()))
}

// ---------------------------------------------------------------- file names

/// "*.md; src/*.rs" as lowercase patterns. ".md" means "*.md".
struct Names(Vec<Vec<char>>);

impl Names {
    fn new(pattern: &str) -> Names {
        let one = |p: &str| {
            let p = p.trim().replace('\\', "/").to_lowercase();
            if p.starts_with('.') && !p.contains(['*', '?']) { format!("*{p}") } else { p }
        };
        Names(pattern.split([';', ',']).map(one).filter(|p| !p.is_empty()).map(|p| p.chars().collect()).collect())
    }

    /// A pattern with a folder in it looks at the path under the root, else at the name.
    fn takes(&self, name: &str, rel: &str) -> bool {
        self.0.is_empty() || self.0.iter().any(|p| {
            let on: Vec<char> = if p.contains(&'/') { rel } else { name }.chars().flat_map(char::to_lowercase).collect();
            wildcard(p, &on)
        })
    }
}

fn wildcard(p: &[char], t: &[char]) -> bool {
    let (mut i, mut j) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while j < t.len() {
        if p.get(i) == Some(&'*') {
            star = Some((i, j));
            i += 1;
        } else if p.get(i).is_some_and(|&c| c == '?' || c == t[j]) {
            i += 1;
            j += 1;
        } else if let Some((si, sj)) = star {
            star = Some((si, sj + 1));
            (i, j) = (si + 1, sj + 1);
        } else {
            return false;
        }
    }
    p[i..].iter().all(|&c| c == '*')
}

// ---------------------------------------------------------------- the folder

struct Job {
    index: usize,
    path: PathBuf,
    rel: String,
}

/// Hand out the files under root: folders first, then files, each in the order
/// of the tree. It stops when send says false.
fn walk(root: &Path, names: &Names, show_hidden: bool, stop: &AtomicBool, send: &mut dyn FnMut(PathBuf, String) -> bool) {
    use std::os::windows::fs::MetadataExt;
    enum Step {
        Dir(PathBuf, String),
        Files(Vec<(PathBuf, String)>),
    }
    let mut stack = vec![Step::Dir(root.to_path_buf(), String::new())];
    while let Some(step) = stack.pop() {
        let (dir, prefix) = match step {
            Step::Dir(d, p) => (d, p),
            Step::Files(files) => {
                for (path, rel) in files {
                    if stop.load(Ordering::Relaxed) || !send(path, rel) {
                        return;
                    }
                }
                continue;
            }
        };
        let Ok(list) = std::fs::read_dir(&dir) else { continue };
        let (mut dirs, mut files) = (Vec::new(), Vec::new());
        for e in list.flatten() {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            // From the directory listing itself: no extra disk access per entry.
            let Ok(md) = e.metadata() else { continue };
            let attrs = md.file_attributes();
            let hidden = attrs & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0;
            // is_symlink: symbolic links and junctions, not OneDrive's cloud folders.
            if md.file_type().is_symlink() || (hidden && (md.is_dir() || !show_hidden)) {
                continue;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            let rel = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
            if md.is_dir() {
                if !crate::quick_open::SKIP_DIRS.iter().any(|s| s.eq_ignore_ascii_case(&name)) {
                    dirs.push((e.path(), rel));
                }
                continue;
            }
            // A file that is only in the cloud: reading it would download it.
            let away = attrs & (FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS) != 0;
            let viewer = match route_doc_kind(&name) {
                DocKind::Image(k) => !k.is_svg(),
                k => matches!(k, DocKind::Pdf | DocKind::Spreadsheet | DocKind::Docx | DocKind::Zip),
            };
            if !away && !viewer && md.file_size() <= MAX_FILE && names.takes(&name, &rel) {
                files.push((e.path(), rel));
            }
        }
        let key = |v: &(PathBuf, String)| crate::explorer::LogicalKey::new(&v.1);
        dirs.sort_by_cached_key(key);
        files.sort_by_cached_key(key);
        stack.push(Step::Files(files));
        stack.extend(dirs.into_iter().rev().map(|(p, rel)| Step::Dir(p, rel)));
    }
}

/// The text of a file, or None: binary, not readable, or the bytes show no match
/// (then searched is true).
fn read_text<'a>(path: &Path, buf: &'a mut Vec<u8>, m: &Matcher, searched: &mut bool) -> Option<Cow<'a, str>> {
    let mut f = std::fs::File::open(path).ok()?;
    buf.clear();
    (&mut f).take(HEAD as u64).read_to_end(buf).ok()?;
    let utf16 = buf.starts_with(&[0xFF, 0xFE]) || buf.starts_with(&[0xFE, 0xFF]);
    if !utf16 && memchr(0, buf).is_some() {
        return None;
    }
    if buf.len() == HEAD {
        f.take(MAX_FILE).read_to_end(buf).ok()?;
    }
    *searched = true;
    if !utf16 && m.rejects(buf) {
        return None;
    }
    let enc = encoding::detect(buf);
    if matches!(enc, Encoding::Utf8 | Encoding::Utf8Bom) {
        let b = buf.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(buf);
        return Some(String::from_utf8_lossy(b));
    }
    Some(Cow::Owned(String::from_utf16_lossy(&encoding::decode(buf, enc))))
}

/// The results so far, put back in the order of the walk.
#[derive(Default)]
struct Out {
    next: usize,
    early: BTreeMap<usize, Option<FileHits>>,
    batch: Vec<FileHits>,
    hits: usize,
    capped: bool,
    posted: Option<Instant>,
}

impl Out {
    fn add(&mut self, index: usize, r: Option<FileHits>, sink: &(dyn Fn(Batch) + Sync)) {
        self.early.insert(index, r);
        while let Some(r) = self.early.remove(&self.next) {
            self.next += 1;
            let Some(mut f) = r.filter(|_| !self.capped) else { continue };
            let room = MAX_HITS - self.hits;
            if f.len() > room {
                f.hits.truncate(room);
                self.capped = true;
            }
            self.hits += f.len();
            if f.len() > 0 {
                self.batch.push(f);
            }
        }
        if !self.batch.is_empty() && self.posted.is_none_or(|t| t.elapsed() >= POST_EVERY) {
            self.posted = Some(Instant::now());
            sink(Batch { files: std::mem::take(&mut self.batch), done: None });
        }
    }
}

/// Search the files under root and give the matches to sink as they come. open has
/// the text of the tabs with changes that are not saved, by the lowercase path.
/// It returns when all is done, or soon after stop: then with no last batch.
pub fn run(root: &Path, q: &Query, m: &Matcher, open: &HashMap<String, Vec<u16>>, show_hidden: bool, stop: &AtomicBool, sink: &(dyn Fn(Batch) + Sync)) {
    let names = Names::new(&q.pattern);
    let readers = std::thread::available_parallelism().map_or(4, |n| n.get()).saturating_sub(1).clamp(1, 8);
    let (tx, rx) = mpsc::sync_channel::<Job>(256);
    let rx = Mutex::new(rx);
    let out = Mutex::new(Out::default());
    let (found, searched) = (AtomicUsize::new(0), AtomicUsize::new(0));
    std::thread::scope(|s| {
        for _ in 0..readers {
            s.spawn(|| {
                let mut buf = Vec::new();
                loop {
                    let next = rx.lock().unwrap().recv();
                    let Ok(job) = next else { return };
                    if stop.load(Ordering::Relaxed) {
                        continue; // empty the queue, so the walk never waits for room
                    }
                    let mut read = false;
                    let tab = if open.is_empty() { None } else { open.get(&job.path.to_string_lossy().to_lowercase()) };
                    let text = match tab {
                        Some(t) => {
                            read = true;
                            Some(Cow::Owned(String::from_utf16_lossy(t)))
                        }
                        None => read_text(&job.path, &mut buf, m, &mut read),
                    };
                    let r = text.and_then(|t| search_text(m, &t, &job.rel, stop));
                    searched.fetch_add(read as usize, Ordering::Relaxed);
                    found.fetch_add(r.as_ref().map_or(0, FileHits::len), Ordering::Relaxed);
                    if !stop.load(Ordering::Relaxed) {
                        out.lock().unwrap().add(job.index, r, sink);
                    }
                }
            });
        }
        let mut index = 0;
        walk(root, &names, show_hidden, stop, &mut |path, rel| {
            index += 1;
            // Enough: the files before this one have more than the limit.
            found.load(Ordering::Relaxed) <= MAX_HITS && tx.send(Job { index: index - 1, path, rel }).is_ok()
        });
        drop(tx);
    });
    if !stop.load(Ordering::Relaxed) {
        let o = out.into_inner().unwrap();
        sink(Batch { files: o.batch, done: Some(Done { searched: searched.into_inner(), capped: o.capped }) });
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn q(text: &str) -> Query {
        Query { text: text.into(), ..Default::default() }
    }

    fn labels(q: &Query, text: &str) -> Vec<String> {
        let m = Matcher::new(q).unwrap();
        search_text(&m, text, "a", &AtomicBool::new(false)).map_or(Vec::new(), |f| (0..f.len()).map(|i| f.label(i).to_string()).collect())
    }

    /// The whole search with no window: the files, and the last word on it.
    pub fn search(root: &Path, q: &Query) -> (Vec<FileHits>, Done) {
        let all = Mutex::new((Vec::new(), None));
        let m = Matcher::new(q).unwrap();
        run(root, q, &m, &HashMap::new(), false, &AtomicBool::new(false), &|b| {
            let mut a = all.lock().unwrap();
            a.0.extend(b.files);
            a.1 = a.1.or(b.done);
        });
        let (files, done) = all.into_inner().unwrap();
        (files, done.unwrap())
    }

    #[test]
    fn rows_have_the_line_number_and_the_match() {
        assert_eq!(labels(&q("foo"), "a\r\n\t Foo x\rfoo\n"), ["2: Foo x", "3: foo"]);
        assert_eq!(labels(&Query { match_case: true, ..q("foo") }, "Foo\nfoo"), ["2: foo"]);
        assert_eq!(labels(&Query { regex: true, ..q(r"f\w+|x*") }, "a far\nb"), ["1: a far"]);
        assert_eq!(labels(&q("ÄB"), "x äb"), ["1: x äb"]);
        let long = format!("{}needle{}", "abc ".repeat(100), "z".repeat(500));
        let l = &labels(&q("needle"), &long)[0];
        assert!(l.starts_with("1: \u{2026}") && l.find("needle").unwrap() < 24 && l.len() < 200, "{l}");
        let deep = format!("{}needle", " ".repeat(60));
        assert_eq!(labels(&q("needle"), &deep), ["1: needle"]);
    }

    #[test]
    fn no_case_finds_at_both_ends() {
        let m = |t: &str| labels(&q("Zebra"), t).len();
        assert_eq!((m("zebra"), m("xZEBRA"), m("zebr"), m("zezebrazebra")), (1, 1, 0, 2));
    }

    #[test]
    fn file_patterns() {
        let n = Names::new("*.md; .TXT, src/*.rs");
        assert!(n.takes("A.MD", "x/A.MD") && n.takes("b.txt", "b.txt") && n.takes("m.rs", "src/app/m.rs"));
        assert!(!n.takes("m.rs", "m.rs") && !n.takes("a.mdx", "a.mdx") && Names::new(" ; ").takes("x", "x"));
    }

    #[test]
    fn a_match_is_found_again_in_the_tab() {
        let tab: Vec<u16> = "é foo\nfoo\nbar\nfoo".encode_utf16().collect();
        assert_eq!(locate(&q("foo"), &tab, 2, 1, 3), Some((6, 9)));
        assert_eq!(locate(&q("foo"), &tab, 9, 2, 3), Some((14, 17)), "the same number of matches: by number");
        assert_eq!(locate(&q("foo"), &tab, 4, 0, 1), Some((14, 17)), "else the nearest line");
        assert_eq!(locate(&q("none"), &tab, 1, 0, 1), None);
    }

    #[test]
    fn a_folder_is_searched_in_order_and_skips_what_is_not_text() {
        let dir = std::env::temp_dir().join(format!("renotepad_files_{}", std::process::id()));
        for d in ["sub", "node_modules"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let w = |n: &str, b: &[u8]| std::fs::write(dir.join(n), b).unwrap();
        w("a10.txt", b"foo foo");
        w("a2.txt", b"Foo");
        w("sub/z.txt", b"\xFF\xFEf\0o\0o\0");
        w("bin.dat", b"foo\0");
        w("node_modules/x.js", b"foo");
        w("p.png", b"foo");
        let (files, done) = search(&dir, &q("foo"));
        let got: Vec<(&str, usize)> = files.iter().map(|f| (f.rel.as_str(), f.len())).collect();
        assert_eq!(got, [("sub/z.txt", 1), ("a2.txt", 1), ("a10.txt", 2)]);
        assert_eq!(done, Done { searched: 3, capped: false });
        w("many.txt", "foo\n".repeat(MAX_HITS + 5).as_bytes());
        let (files, done) = search(&dir, &q("foo"));
        assert!(done.capped && files.iter().map(FileHits::len).sum::<usize>() == MAX_HITS);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
