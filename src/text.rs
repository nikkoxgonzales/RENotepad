//! Text rules that don't touch windows: .LOG, find, replace-all, command line.

use crate::lines;
use windows_sys::Win32::Globalization::{
    FindNLSString, GetDateFormatW, GetTimeFormatW, FIND_FROMEND, FIND_FROMSTART, NORM_IGNORECASE,
};

const LOCALE_USER_DEFAULT: u32 = 0x400;
const DATE_SHORTDATE: u32 = 1;
const TIME_NOSECONDS: u32 = 2;

/// Documents whose first four characters are exactly ".LOG" (case-sensitive)
/// get a timestamp appended every time they are opened.
pub fn is_log_file(text: &[u16]) -> bool {
    text.starts_with(&[b'.' as u16, b'L' as u16, b'O' as u16, b'G' as u16])
}

/// "h:mm tt M/d/yyyy" in the user's locale: time without seconds, short date.
/// F5 inserts it bare; the .LOG feature wraps it in CRLFs.
pub fn timestamp(for_log: bool) -> Vec<u16> {
    let mut time = [0u16; 80];
    let mut date = [0u16; 80];
    unsafe {
        let t = GetTimeFormatW(LOCALE_USER_DEFAULT, TIME_NOSECONDS, std::ptr::null(), std::ptr::null(), time.as_mut_ptr(), 80);
        let d = GetDateFormatW(LOCALE_USER_DEFAULT, DATE_SHORTDATE, std::ptr::null(), std::ptr::null(), date.as_mut_ptr(), 80);
        let crlf = [13u16, 10];
        let mut out = Vec::new();
        if for_log {
            out.extend_from_slice(&crlf);
        }
        out.extend_from_slice(&time[..(t.max(1) - 1) as usize]);
        out.push(b' ' as u16);
        out.extend_from_slice(&date[..(d.max(1) - 1) as usize]);
        if for_log {
            out.extend_from_slice(&crlf);
        }
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    pub start: usize,
    pub len: usize,
    /// The search ran off one end and continued from the other.
    pub wrapped: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchMode {
    #[default]
    Normal,
    Extended,
    Regex,
}

/// Where Find next goes. All searches down and goes on at the top, so it always wraps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Direction {
    #[default]
    All,
    Up,
    Down,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SearchOpts {
    pub match_case: bool,
    pub wrap: bool,
    pub mode: SearchMode,
    pub dot_matches_newline: bool,
    /// Only matches that no letter, digit or _ of the same word touches from outside.
    pub whole_word: bool,
}

/// Decode Extended search/replace escape sequences: \n, \r, \t, \0, \\, \xHH.
/// \0 (and \x00) decode to nothing: the EDIT control takes NUL-terminated
/// text (EM_REPLACESEL), so an embedded NUL would silently drop the rest of
/// the replacement. Dropping the NUL itself keeps the tail visible.
pub fn unescape_extended(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            // \0 has no representation in the EDIT control; drop it instead of
            // truncating everything after it.
            Some('0') => {}
            Some('\\') => out.push('\\'),
            Some('x') => {
                let mut look = chars.clone();
                match (look.next(), look.next()) {
                    (Some(h1), Some(h2)) if h1.is_ascii_hexdigit() && h2.is_ascii_hexdigit() => {
                        chars.next();
                        chars.next();
                        let hex = [h1 as u8, h2 as u8];
                        if let Ok(hex_s) = std::str::from_utf8(&hex) {
                            if let Ok(val) = u8::from_str_radix(hex_s, 16) {
                                // \x00: same NUL rule as \0 above.
                                if val != 0 {
                                    out.push(val as char);
                                }
                            }
                        }
                    }
                    _ => {
                        out.push('\\');
                        out.push('x');
                    }
                }
            }
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// The last line of a regex error, which says what is wrong, in one line.
pub fn regex_error(err: &str) -> String {
    let line = err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or(err).trim();
    format!("{} {}", crate::i18n::tr().find_invalid_regex_prefix, line)
}

/// Copy of text with NULs removed, for the EDIT control boundary:
/// EM_REPLACESEL reads a NUL-terminated string, so an embedded NUL would
/// truncate the text. Extended-mode decoding already drops \0; this guards
/// the remaining paths at the one place that hands text to the control.
pub fn sanitize_for_edit(text: &[u16]) -> Vec<u16> {
    text.iter().copied().filter(|&ch| ch != 0).collect()
}

/// Decode common backslash escapes (\n, \r, \t, \\) in regex replacement strings
/// while keeping $0/$1/${name}/$$ intact for capture expansion.
fn unescape_regex_replacement(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

pub(crate) fn build_regex(pat: &str, opts: SearchOpts) -> Result<regex_lite::Regex, String> {
    let build = |pat: &str| {
        regex_lite::RegexBuilder::new(pat)
            .case_insensitive(!opts.match_case)
            .dot_matches_new_line(opts.dot_matches_newline)
            .multi_line(true)
            // ^ $ and . know CR LF, LF and CR as line ends, as the editor does.
            .crlf(true)
            .build()
            .map_err(|e| e.to_string())
    };
    // The pattern alone first: its error is the one to show.
    let re = build(pat)?;
    if !opts.whole_word {
        return Ok(re);
    }
    // An edge that does not lie between two letters. With it in the pattern, "a|ab" takes
    // the word that stands alone. The library knows ASCII letters only, so it lets more
    // through than whole words, and Inside looks at each match again.
    // Ceiling: before a letter that is not ASCII, "a|a\u{e9}" takes the first and gives up.
    const EDGE: &str = r"(?:\b{start-half}|\b{end-half})";
    Ok(build(&format!("{EDGE}(?:{pat}){EDGE}")).unwrap_or(re))
}

fn utf16_to_utf8_offset(s: &str, u16_off: usize) -> usize {
    let mut acc = 0usize;
    for (b, ch) in s.char_indices() {
        if acc >= u16_off {
            return b;
        }
        acc += ch.len_utf16();
    }
    s.len()
}

fn utf8_to_utf16_offset(s: &str, byte_off: usize) -> usize {
    s[..byte_off.min(s.len())].encode_utf16().count()
}

/// `find_at`, without an empty match between a CR and its LF: a replacement there
/// would cut the line break in two.
fn find_from<'h>(re: &regex_lite::Regex, hay: &'h str, mut pos: usize) -> Option<regex_lite::Match<'h>> {
    loop {
        let m = re.find_at(hay, pos)?;
        let at = m.start();
        if m.end() > at || at == 0 || hay.as_bytes().get(at - 1..=at) != Some(b"\r\n") {
            return Some(m);
        }
        pos = at + 1;
    }
}

/// Where the search goes on after a match: behind it, or one character on when it is empty.
fn after_match(hay: &str, start: usize, end: usize) -> usize {
    if end > start { end } else { end + hay[end..].chars().next().map_or(1, char::len_utf8) }
}

/// How much text after the selection a regex sees, in bytes. One character is enough
/// for ^ $ and \b at the end of the selection, but not to know which way of an "a|b"
/// wins: with "abcd|a" and the selection "ab" it depends on the text behind.
const LOOK: usize = 4096;
/// How many bytes the matches that leave the selection can cost, in all. The engine reads
/// about 4 MB in a second with "(a+)+$" and 5.5 MB with ".*", so this is about 0.13 s.
const CROSS_BUDGET: usize = 512 << 10;

/// The text up to `LOOK` bytes behind `hi`, with whole characters and whole CR LF.
fn cut_after(hay: &str, hi: usize) -> &str {
    let mut end = hay.ceil_char_boundary((hi + LOOK).min(hay.len()));
    if hay[..end].ends_with('\r') && hay[end..].starts_with('\n') {
        end += 1;
    }
    &hay[..end]
}

/// The matches of a regex that lie inside a range that ends at `hi`. Each command uses
/// this, so Count, Replace all and Find next see the same matches. `hay` comes from `cut_after`. A match
/// that goes past `hi` does not count: the search goes on one character after its start.
/// Ceiling: each such match reads to the end of `hay`, so a pattern can do that from each
/// character of the range. When the budget is used up, the search ends, and what it
/// found so far counts.
struct Inside<'a> {
    re: &'a regex_lite::Regex,
    hay: &'a str,
    pos: usize,
    hi: usize,
    budget: usize,
    whole_word: bool,
    /// What the matches that are no whole word can cost, in bytes.
    refused: usize,
    /// Asked at each match that does not count: false ends the search, and stopped says so.
    go_on: &'a dyn Fn() -> bool,
    stopped: bool,
}

impl<'a> Inside<'a> {
    fn new(re: &'a regex_lite::Regex, hay: &'a str, lo: usize, hi: usize, whole_word: bool) -> Self {
        Inside { re, hay, pos: lo, hi, budget: CROSS_BUDGET, whole_word, refused: hay.len() + CROSS_BUDGET, go_on: &|| true, stopped: false }
    }
}

impl Iterator for Inside<'_> {
    type Item = (usize, usize);

    fn next(&mut self) -> Option<(usize, usize)> {
        while self.pos <= self.hi && self.budget > 0 {
            if self.stopped {
                return None;
            }
            let m = find_from(self.re, self.hay, self.pos)?;
            let (start, end) = (m.start(), m.end());
            if start > self.hi || (start == self.hi && self.hi < self.hay.len()) {
                return None;
            }
            if self.whole_word && !whole_word_in(self.hay, start, end) {
                self.refused = self.refused.checked_sub(end - start)?;
                self.pos = after_match(self.hay, start, start);
                self.stopped = !(self.go_on)();
                continue;
            }
            if end <= self.hi {
                self.pos = after_match(self.hay, start, end);
                return Some((start, end));
            }
            self.budget = self.budget.saturating_sub(self.hay.len() - self.pos);
            self.pos = after_match(self.hay, start, start);
            self.stopped = !(self.go_on)();
        }
        None
    }
}

/// Is s..e a whole word: no edge of it lies between two letters of one word? A word is
/// what the editor takes as a word everywhere (lines::is_word_u16).
fn whole_word(text: &[u16], s: usize, e: usize) -> bool {
    let word = |i: usize| text.get(i).is_some_and(|&c| lines::is_word_u16(c));
    let edge = |i: usize| i == 0 || !(word(i - 1) && word(i));
    edge(s) && edge(e)
}

/// The same rule for a regex match, in bytes.
fn whole_word_in(hay: &str, s: usize, e: usize) -> bool {
    let word = |c: Option<char>| c.and_then(|c| u16::try_from(c as u32).ok()).is_some_and(lines::is_word_u16);
    let edge = |i: usize| !(word(hay[..i].chars().next_back()) && word(hay[i..].chars().next()));
    edge(s) && edge(e)
}

/// The text to look for in Normal and Extended mode.
fn plain_pattern(pat: &str, mode: SearchMode) -> Vec<u16> {
    if mode == SearchMode::Extended { unescape_extended(pat).encode_utf16().collect() } else { pat.encode_utf16().collect() }
}

/// The matches of a plain text from pos to hi, from the top, for each command.
struct Plain<'a> {
    text: &'a [u16],
    pat: &'a [u16],
    pos: usize,
    hi: usize,
    opts: SearchOpts,
}

impl Iterator for Plain<'_> {
    type Item = (usize, usize);

    fn next(&mut self) -> Option<(usize, usize)> {
        while self.pos < self.hi && !self.pat.is_empty() {
            let (at, len) = nls_find(&self.text[self.pos..self.hi], self.pat, false, self.opts.match_case)?;
            let (s, e) = (self.pos + at, self.pos + at + len);
            if !self.opts.whole_word || whole_word(self.text, s, e) {
                self.pos = e;
                return Some((s, e));
            }
            self.pos = s + 1;
        }
        None
    }
}

/// The last match of a plain text from lo to hi.
fn last_plain(text: &[u16], pat: &[u16], lo: usize, mut hi: usize, opts: SearchOpts) -> Option<(usize, usize)> {
    while lo < hi && !pat.is_empty() {
        let (at, len) = nls_find(&text[lo..hi], pat, true, opts.match_case)?;
        let (s, e) = (lo + at, lo + at + len);
        if !opts.whole_word || whole_word(text, s, e) {
            return Some((s, e));
        }
        hi = e - 1;
    }
    None
}

/// Find next (down) or Find previous, from the selection. Down starts at the end of the
/// selection, up before its start, as in Windows 10. With a range, nothing outside it counts.
pub fn find_with_mode(
    text: &[u16],
    pat: &str,
    sel: (usize, usize),
    down: bool,
    opts: SearchOpts,
    range: Option<(usize, usize)>,
) -> Result<Option<Hit>, String> {
    let (lo, hi) = part(text, range);
    if pat.is_empty() || lo == hi {
        return Ok(None);
    }
    let (from, to) = (sel.1.clamp(lo, hi), sel.0.clamp(lo, hi));
    if opts.mode != SearchMode::Regex {
        let pat = &plain_pattern(pat, opts.mode);
        let find = |lo, hi| if down { Plain { text, pat, pos: lo, hi, opts }.next() } else { last_plain(text, pat, lo, hi, opts) };
        // The other part of the text goes a bit over the start, for a match that lies across it.
        let (here, there) = if down { ((from, hi), (lo, (from + pat.len()).min(hi))) } else { ((lo, to), (to.saturating_sub(pat.len()).max(lo), hi)) };
        let hit = |(s, e): (usize, usize), wrapped| Hit { start: s, len: e - s, wrapped };
        return Ok(find(here.0, here.1).map(|m| hit(m, false)).or_else(|| if opts.wrap { find(there.0, there.1).map(|m| hit(m, true)) } else { None }));
    }
    let re = build_regex(pat, opts)?;
    // The whole text, so that ^ and $ keep their true meaning.
    let hay = String::from_utf16_lossy(text);
    let (lo, hi) = (utf16_to_utf8_offset(&hay, lo), utf16_to_utf8_offset(&hay, hi));
    let all = |pos| Inside::new(&re, cut_after(&hay, hi), pos, hi, opts.whole_word);
    let here = if down {
        let from = utf16_to_utf8_offset(&hay, from);
        let mut it = all(from);
        // An empty match at the caret is where the search already is: the next one counts.
        match it.next() {
            Some(m) if sel.0 == sel.1 && m == (from, from) => it.next(),
            m => m,
        }
    } else {
        // An empty match at the start of the selection does not count: the caret would
        // stay where it is.
        let to = utf16_to_utf8_offset(&hay, to);
        all(lo).take_while(|m| m.0 < to).filter(|m| m.1 <= to).last()
    };
    let there = || {
        if down {
            return all(lo).next();
        }
        // An empty match right behind another match is not the last one.
        let (mut last, mut end) = (None, None);
        for (s, e) in all(lo) {
            if e > s || end != Some(s) {
                last = Some((s, e));
            }
            end = Some(e);
        }
        last
    };
    let hit = |(s, e): (usize, usize), wrapped| Hit { start: utf8_to_utf16_offset(&hay, s), len: hay[s..e].encode_utf16().count(), wrapped };
    Ok(here.map(|m| hit(m, false)).or_else(|| if opts.wrap { there().map(|m| hit(m, true)) } else { None }))
}

/// The part of the text that a command works on: the selection, or all of it.
fn part(text: &[u16], range: Option<(usize, usize)>) -> (usize, usize) {
    let (s, e) = range.unwrap_or((0, text.len()));
    let e = e.min(text.len());
    (s.min(e), e)
}

/// Count all non-overlapping matches in the text (or within the range when In selection is active).
pub fn count_matches(
    text: &[u16],
    pat: &str,
    opts: SearchOpts,
    range: Option<(usize, usize)>,
) -> Result<usize, String> {
    let (lo, hi) = part(text, range);
    if pat.is_empty() || lo == hi && range.is_some() {
        return Ok(0);
    }
    if opts.mode != SearchMode::Regex {
        return Ok(Plain { text, pat: &plain_pattern(pat, opts.mode), pos: lo, hi, opts }.count());
    }
    // Run on the full document, bounded by the range: ^ and $ must
    // keep their true line-boundary meaning at the selection edges.
    let re = build_regex(pat, opts)?;
    let hay = String::from_utf16_lossy(text);
    let (lo, hi) = (utf16_to_utf8_offset(&hay, lo), utf16_to_utf8_offset(&hay, hi));
    Ok(Inside::new(&re, cut_after(&hay, hi), lo, hi, opts.whole_word).count())
}

/// Where the search stands: the number of a match, from 1, and how many there are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub at: Option<usize>,
    pub count: usize,
}

/// All matches of a text.
#[derive(Debug, PartialEq, Eq)]
pub struct Found {
    pub place: Place,
    /// Where each match starts and ends, from the top. An empty match (x*) is only in the count.
    pub hits: Vec<(u32, u32)>,
}

/// The matches that Count and Find next see, and the place of the selected one. When the
/// selection is no match, the place of the match that Find next would take. None: go_on
/// said no.
pub fn find_all(
    text: &[u16],
    pat: &str,
    sel: (usize, usize),
    down: bool,
    opts: SearchOpts,
    range: Option<(usize, usize)>,
    go_on: &dyn Fn() -> bool,
) -> Result<Option<Found>, String> {
    let (lo, hi) = part(text, range);
    let (mut count, mut here, mut next, mut hits) = (0, None, None, Vec::new());
    let mut each = |(s, e): (usize, usize)| {
        count += 1;
        if s < e {
            hits.push((s as u32, e as u32));
        }
        if (s, e) == sel {
            here = Some(count);
        }
        if if down { next.is_none() && s >= sel.1 } else { e <= sel.0 } {
            next = Some(count);
        }
        go_on()
    };
    let done = if pat.is_empty() || lo == hi {
        true
    } else if opts.mode != SearchMode::Regex {
        Plain { text, pat: &plain_pattern(pat, opts.mode), pos: lo, hi, opts }.all(&mut each)
    } else {
        let re = build_regex(pat, opts)?;
        let hay = String::from_utf16_lossy(text);
        let (from, to) = (utf16_to_utf8_offset(&hay, lo), utf16_to_utf8_offset(&hay, hi));
        let (mut byte, mut unit) = (from, lo);
        let mut units = |to: usize| {
            unit += hay[byte..to].encode_utf16().count();
            byte = to;
            unit
        };
        let mut it = Inside { go_on, ..Inside::new(&re, cut_after(&hay, to), from, to, opts.whole_word) };
        it.all(|(s, e)| each((units(s), units(e)))) && !it.stopped
    };
    let first = (opts.wrap && count > 0).then_some(if down { 1 } else { count });
    Ok(done.then_some(Found { place: Place { at: here.or(next).or(first), count }, hits }))
}

#[cfg(test)]
pub fn place(text: &[u16], pat: &str, sel: (usize, usize), down: bool, opts: SearchOpts, range: Option<(usize, usize)>, go_on: &dyn Fn() -> bool) -> Result<Option<Place>, String> {
    Ok(find_all(text, pat, sel, down, opts, range, go_on)?.map(|f| f.place))
}

/// If the selection of the text is a match, return the replacement text (expanding
/// Extended escapes or Regex capture groups). It reads the text beside the selection too:
/// ^, \b and Whole word need it.
pub fn replace_selection_with_mode(
    text: &[u16],
    sel: (usize, usize),
    pat: &str,
    with: &str,
    opts: SearchOpts,
) -> Result<Option<Vec<u16>>, String> {
    let (s, e) = part(text, Some(sel));
    if pat.is_empty() || s == e {
        return Ok(None);
    }
    if opts.mode != SearchMode::Regex {
        let same = nls_find(&text[s..e], &plain_pattern(pat, opts.mode), false, opts.match_case) == Some((0, e - s));
        return Ok((same && (!opts.whole_word || whole_word(text, s, e))).then(|| plain_pattern(with, opts.mode)));
    }
    let re = build_regex(pat, opts)?;
    let hay = String::from_utf16_lossy(text);
    let (s, e) = (utf16_to_utf8_offset(&hay, s), utf16_to_utf8_offset(&hay, e));
    let Some(caps) = re.captures_at(cut_after(&hay, e), s) else { return Ok(None) };
    let same = caps.get(0).is_some_and(|m| (m.start(), m.end()) == (s, e)) && (!opts.whole_word || whole_word_in(&hay, s, e));
    Ok(same.then(|| {
        let mut out = String::new();
        caps.expand(&unescape_regex_replacement(with), &mut out);
        out.encode_utf16().collect()
    }))
}

/// Replace all non-overlapping matches in the text (or within the range when In selection is
/// active). Returns (new text of the range, count).
pub fn replace_all_with_mode(
    text: &[u16],
    pat: &str,
    with: &str,
    opts: SearchOpts,
    range: Option<(usize, usize)>,
) -> Result<(Vec<u16>, usize), String> {
    let (lo, hi) = part(text, range);
    if pat.is_empty() || lo == hi && range.is_some() {
        return Ok((text[lo..hi].to_vec(), 0));
    }
    let mut count = 0;
    if opts.mode != SearchMode::Regex {
        let with = plain_pattern(with, opts.mode);
        let (mut out, mut last) = (Vec::with_capacity(hi - lo), lo);
        for (s, e) in (Plain { text, pat: &plain_pattern(pat, opts.mode), pos: lo, hi, opts }) {
            out.extend_from_slice(&text[last..s]);
            out.extend_from_slice(&with);
            last = e;
            count += 1;
        }
        out.extend_from_slice(&text[last..hi]);
        return Ok((out, count));
    }
    // Full haystack, bounded by the range: ^ and $ keep their true
    // line-boundary meaning (see count_matches).
    let re = build_regex(pat, opts)?;
    let hay = String::from_utf16_lossy(text);
    let (lo, hi) = (utf16_to_utf8_offset(&hay, lo), utf16_to_utf8_offset(&hay, hi));
    let rep = unescape_regex_replacement(with);
    let (mut out, mut last) = (String::new(), lo);
    let hay = cut_after(&hay, hi);
    for (start, end) in Inside::new(&re, hay, lo, hi, opts.whole_word) {
        // The same match again, now with its groups.
        let Some(caps) = re.captures_at(hay, start) else { break };
        out.push_str(&hay[last..start]);
        caps.expand(&rep, &mut out);
        last = end;
        count += 1;
    }
    out.push_str(&hay[last..hi]);
    Ok((out.encode_utf16().collect(), count))
}

/// Locale-aware search (FindNLSString, as Notepad uses): (start, length) of the first
/// match, or of the last one with from_end.
pub(crate) fn nls_find(hay: &[u16], pat: &[u16], from_end: bool, match_case: bool) -> Option<(usize, usize)> {
    if hay.is_empty() {
        return None;
    }
    let mut flags = if from_end { FIND_FROMEND } else { FIND_FROMSTART };
    if !match_case {
        flags |= NORM_IGNORECASE;
    }
    let mut found_len: i32 = 0;
    let idx = unsafe {
        FindNLSString(LOCALE_USER_DEFAULT, flags, hay.as_ptr(), hay.len() as i32, pat.as_ptr(), pat.len() as i32, &mut found_len)
    };
    (idx >= 0 && found_len > 0).then_some((idx as usize, found_len as usize))
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Args {
    /// /A or /W: force ANSI / UTF-16 LE when opening.
    pub force_ansi: bool,
    pub force_unicode: bool,
    /// /P: print the file to the default printer and exit.
    pub print: bool,
    /// /ImportNotepadPins: copy Notepad's jump list pins, no window (RENotepad only).
    pub import_pins: bool,
    /// /ImportNotepadRecent: add Notepad's recent files to ours, no window (RENotepad only).
    pub import_recent: bool,
    /// /PinToJumpList file: pin the file to the jump list, no window (RENotepad only).
    pub pin: bool,
    /// /ToggleJumpListPin file: pin the file, or unpin it when it is pinned, no window (RENotepad only).
    pub toggle_pin: bool,
    /// /ListJumpListPins: write the jump list's pinned files to stdout, no window (RENotepad only).
    pub list_pins: bool,
    /// --new-window / /NewWindow: always open a fresh window.
    pub new_window: bool,
    /// --test-instance: isolate from single-instance forwarding.
    pub test_instance: bool,
    pub file: Option<String>,
    pub files: Vec<String>,
}

/// The long switch at the start of `rest`, if it's `name` as a whole word:
/// what follows it.
fn long_switch<'a>(rest: &'a str, name: &str) -> Option<&'a str> {
    let (head, tail) = (rest.get(..name.len())?, rest.get(name.len()..)?);
    (head.eq_ignore_ascii_case(name) && tail.chars().next().is_none_or(|c| c == ' ' || c == '\t')).then_some(tail)
}

/// Notepad takes the rest of the command line as one filename, quoted or not
/// ("notepad my notes.txt" works), after optional /A, /W or /P switches.
pub fn parse_args(cmdline: &str) -> Args {
    let mut rest = skip_program_name(cmdline).trim_start();
    let mut args = Args::default();
    loop {
        if let Some(tail) = long_switch(rest, "/ImportNotepadPins") {
            args.import_pins = true;
            rest = tail.trim_start();
            continue;
        }
        if let Some(tail) = long_switch(rest, "/ImportNotepadRecent") {
            args.import_recent = true;
            rest = tail.trim_start();
            continue;
        }
        if let Some(tail) = long_switch(rest, "/PinToJumpList") {
            args.pin = true;
            rest = tail.trim_start();
            continue;
        }
        if let Some(tail) = long_switch(rest, "/ToggleJumpListPin") {
            args.toggle_pin = true;
            rest = tail.trim_start();
            continue;
        }
        if let Some(tail) = long_switch(rest, "/ListJumpListPins") {
            args.list_pins = true;
            rest = tail.trim_start();
            continue;
        }
        if let Some(tail) = long_switch(rest, "--new-window").or_else(|| long_switch(rest, "/NewWindow")) {
            args.new_window = true;
            rest = tail.trim_start();
            continue;
        }
        if let Some(tail) = long_switch(rest, "--test-instance") {
            args.test_instance = true;
            rest = tail.trim_start();
            continue;
        }
        let lower = rest.get(..2).map(str::to_ascii_lowercase);
        let switch_end = rest.as_bytes().get(2).is_none_or(|c| *c == b' ' || *c == b'\t');
        match lower.as_deref() {
            Some("/a") if switch_end => args.force_ansi = true,
            Some("/w") if switch_end => args.force_unicode = true,
            Some("/p") if switch_end => args.print = true,
            _ => break,
        }
        rest = rest[2..].trim_start();
    }
    let trimmed = rest.trim();
    if !trimmed.is_empty() {
        if trimmed.starts_with('"') {
            let mut cur = trimmed;
            while !cur.is_empty() {
                cur = cur.trim_start();
                if let Some(after_q) = cur.strip_prefix('"') {
                    if let Some(end) = after_q.find('"') {
                        let item = &after_q[..end];
                        if !item.is_empty() {
                            args.files.push(item.to_string());
                        }
                        cur = &after_q[end + 1..];
                    } else {
                        if !after_q.is_empty() {
                            args.files.push(after_q.to_string());
                        }
                        break;
                    }
                } else {
                    if !cur.is_empty() {
                        args.files.push(cur.to_string());
                    }
                    break;
                }
            }
        } else {
            args.files.push(trimmed.to_string());
        }
    }
    args.file = args.files.first().cloned();
    args
}

fn skip_program_name(cmdline: &str) -> &str {
    let s = cmdline.trim_start();
    if let Some(r) = s.strip_prefix('"') {
        r.find('"').map_or("", |i| &r[i + 1..])
    } else {
        s.find([' ', '\t']).map_or("", |i| &s[i..])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn s(t: &[u16]) -> String {
        String::from_utf16(t).unwrap()
    }

    fn find(text: &[u16], pat: &[u16], sel: (usize, usize), down: bool, match_case: bool, wrap: bool) -> Option<Hit> {
        find_with_mode(text, &s(pat), sel, down, SearchOpts { match_case, wrap, ..Default::default() }, None).unwrap()
    }

    fn replace_all(text: &[u16], pat: &[u16], with: &[u16], match_case: bool) -> (Vec<u16>, usize) {
        replace_all_with_mode(text, &s(pat), &s(with), SearchOpts { match_case, ..Default::default() }, None).unwrap()
    }

    fn selection_matches(sel: &[u16], pat: &[u16], match_case: bool) -> bool {
        replace_selection_with_mode(sel, (0, sel.len()), &s(pat), "", SearchOpts { match_case, ..Default::default() }).unwrap().is_some()
    }

    #[test]
    fn log_needs_exact_prefix() {
        assert!(is_log_file(&w(".LOG\r\nfirst")));
        assert!(!is_log_file(&w(".log\r\n")));
        assert!(!is_log_file(&w(" .LOG")));
        assert!(!is_log_file(&w(".LO")));
    }

    #[test]
    fn timestamp_shapes() {
        let bare = String::from_utf16(&timestamp(false)).unwrap();
        assert!(!bare.contains('\n') && bare.contains(' '), "{bare:?}");
        let log = String::from_utf16(&timestamp(true)).unwrap();
        assert!(log.starts_with("\r\n") && log.ends_with("\r\n"));
    }

    #[test]
    fn find_down_and_up() {
        let t = w("one two one two");
        let p = w("two");
        assert_eq!(find(&t, &p, (0, 0), true, false, false).unwrap().start, 4);
        assert_eq!(find(&t, &p, (4, 7), true, false, false).unwrap().start, 12);
        assert_eq!(find(&t, &p, (12, 15), false, false, false).unwrap().start, 4);
    }

    #[test]
    fn find_wraps_only_when_asked() {
        let t = w("abc xyz abc");
        let p = w("xyz");
        assert_eq!(find(&t, &p, (8, 11), true, false, false), None);
        assert_eq!(find(&t, &p, (8, 11), true, false, true), Some(Hit { start: 4, len: 3, wrapped: true }));
        assert_eq!(find(&t, &p, (0, 0), false, false, true), Some(Hit { start: 4, len: 3, wrapped: true }));
    }

    #[test]
    fn find_case() {
        let t = w("Hello hello");
        assert_eq!(find(&t, &w("hello"), (0, 0), true, true, false).unwrap().start, 6);
        assert_eq!(find(&t, &w("hello"), (0, 0), true, false, false).unwrap().start, 0);
    }

    #[test]
    fn replace_all_counts() {
        let (out, n) = replace_all(&w("a-b-c"), &w("-"), &w("--"), true);
        assert_eq!((String::from_utf16(&out).unwrap(), n), ("a--b--c".into(), 2));
        let (out, n) = replace_all(&w("Cat cat"), &w("cat"), &w("dog"), false);
        assert_eq!((String::from_utf16(&out).unwrap(), n), ("dog dog".into(), 2));
    }

    #[test]
    fn args_new_window_test_instance_and_multi_quoted() {
        let a = parse_args(r#""C:\x\np.exe" --new-window "C:\a.txt" "C:\b c.txt""#);
        assert!(a.new_window);
        assert!(!a.test_instance);
        assert_eq!(a.files, vec![r"C:\a.txt", r"C:\b c.txt"]);
        assert_eq!(a.file.as_deref(), Some(r"C:\a.txt"));

        let b = parse_args(r#""C:\x\np.exe" --test-instance C:\my notes.txt"#);
        assert!(b.test_instance);
        assert_eq!(b.files, vec![r"C:\my notes.txt"]);
        assert_eq!(b.file.as_deref(), Some(r"C:\my notes.txt"));
    }

    #[test]
    fn args_quoted_and_unquoted() {
        assert_eq!(parse_args(r#""C:\x\np.exe" "C:\my notes.txt""#).file.as_deref(), Some(r"C:\my notes.txt"));
        assert_eq!(parse_args(r#"np.exe my notes.txt"#).file.as_deref(), Some("my notes.txt"));
        assert_eq!(parse_args(r#"np.exe"#).file, None);
        let a = parse_args(r#"np.exe /A /p "f.txt""#);
        assert!(a.force_ansi && a.print && a.file.as_deref() == Some("f.txt"));
        // a path starting with /a... is not a switch
        assert_eq!(parse_args("np.exe /apple.txt").file.as_deref(), Some("/apple.txt"));
    }

    #[test]
    fn import_pins_switch() {
        let a = parse_args(r#""C:\x\RENotepad.exe" /ImportNotepadPins"#);
        assert!(a.import_pins && a.file.is_none());
        assert!(parse_args("np.exe /importnotepadpins").import_pins);
        let a = parse_args(r#""C:\x\RENotepad.exe" /ImportNotepadRecent"#);
        assert!(a.import_recent && !a.import_pins && a.file.is_none());
        // only as a whole word: a file name that starts with it stays a file
        let a = parse_args("np.exe /ImportNotepadPins.txt");
        assert!(!a.import_pins && a.file.as_deref() == Some("/ImportNotepadPins.txt"));
    }

    #[test]
    fn pin_switch_takes_the_file() {
        let a = parse_args(r#""C:\x\RENotepad.exe" /PinToJumpList "C:\my notes.txt""#);
        assert!(a.pin && a.file.as_deref() == Some(r"C:\my notes.txt"));
        assert!(!parse_args("np.exe /PinToJumpListX.txt").pin);
        let t = parse_args(r#""C:\x\RENotepad.exe" /ToggleJumpListPin "C:\my notes.txt""#);
        assert!(t.toggle_pin && !t.pin && t.file.as_deref() == Some(r"C:\my notes.txt"));
        assert!(!parse_args("np.exe /ToggleJumpListPinX.txt").toggle_pin);
        let l = parse_args(r#""C:\x\RENotepad.exe" /ListJumpListPins"#);
        assert!(l.list_pins && l.file.is_none() && !l.pin && !l.toggle_pin);
    }

    #[test]
    fn timestamp_has_no_embedded_nuls() {
        let ts = timestamp(false);
        assert!(!ts.is_empty());
        assert!(!ts.contains(&0));
    }

    #[test]
    fn find_handles_empty_inputs_and_straddling_wrap() {
        assert_eq!(find(&w(""), &w("a"), (0, 0), true, false, false), None);
        assert_eq!(find(&w("abc"), &w(""), (0, 0), true, false, false), None);
        // Match "oba" straddles sel_end = 3 in "foobar" (indices 2..5)
        let h = find(&w("foobar"), &w("oba"), (3, 3), true, true, true).unwrap();
        assert_eq!((h.start, h.len, h.wrapped), (2, 3, true));
    }

    #[test]
    fn selection_matches_checks_case_length_and_empty() {
        assert!(selection_matches(&w("Hello"), &w("Hello"), true));
        assert!(!selection_matches(&w("Hello"), &w("hello"), true));
        assert!(selection_matches(&w("Hello"), &w("hello"), false));
        assert!(!selection_matches(&w("Hell"), &w("Hello"), false));
        assert!(!selection_matches(&w("Hello"), &w(""), false));
        assert!(!selection_matches(&w("Hello"), &w("World"), false));
    }

    #[test]
    fn parse_args_switch_boundaries_and_unclosed_or_mixed_quotes() {
        let w_sw = parse_args(r#"np.exe /W "f.txt""#);
        assert!(w_sw.force_unicode && w_sw.file.as_deref() == Some("f.txt"));
        // Paths starting with /w or /p must not be parsed as switches.
        let w_path = parse_args("np.exe /work/file.txt");
        assert!(!w_path.force_unicode && w_path.file.as_deref() == Some("/work/file.txt"));
        let p_path = parse_args("np.exe /projects/a.txt");
        assert!(!p_path.print && p_path.file.as_deref() == Some("/projects/a.txt"));
        // Unclosed quote and mixed quoted + unquoted arguments.
        let unclosed = parse_args(r#"np.exe "unclosed.txt"#);
        assert_eq!(unclosed.files, vec!["unclosed.txt"]);
        let empty_unclosed = parse_args(r#"np.exe ""#);
        assert!(empty_unclosed.files.is_empty());
        let mixed = parse_args(r#"np.exe "a.txt" b.txt"#);
        assert_eq!(mixed.files, vec!["a.txt", "b.txt"]);
    }

    #[test]
    fn unescape_extended_handles_all_escapes() {
        assert_eq!(unescape_extended(r"a\nb\rc\td\0e\\f\x41\x62"), "a\nb\rc\tde\\fAb");
        assert_eq!(unescape_extended(r"\q\xZZ\x1\"), r"\q\xZZ\x1\");
    }

    #[test]
    fn extended_find_count_and_replace_newlines_and_tabs() {
        let doc = w("alpha,beta,gamma");
        let opts = SearchOpts { match_case: true, wrap: true, mode: SearchMode::Extended, dot_matches_newline: false, whole_word: false };
        let (out, n) = replace_all_with_mode(&doc, ",", r"\r\n\t", opts, None).unwrap();
        assert_eq!(n, 2);
        assert_eq!(String::from_utf16(&out).unwrap(), "alpha\r\n\tbeta\r\n\tgamma");
        assert_eq!(count_matches(&out, r"\r\n\t", opts, None).unwrap(), 2);
        let hit = find_with_mode(&out, r"\t", (0, 0), true, opts, None).unwrap().unwrap();
        assert_eq!(hit.start, 7);
        assert_eq!(hit.len, 1);
    }

    #[test]
    fn regex_find_capture_replace_and_dot_newline() {
        let doc = w("id=10\r\nid=25\r\nend");
        let opts = SearchOpts { match_case: false, wrap: true, mode: SearchMode::Regex, dot_matches_newline: false, whole_word: false };
        assert_eq!(count_matches(&doc, r"id=(\d+)", opts, None).unwrap(), 2);
        let (out, n) = replace_all_with_mode(&doc, r"id=(\d+)", r"NUM:$1", opts, None).unwrap();
        assert_eq!(n, 2);
        assert_eq!(String::from_utf16(&out).unwrap(), "NUM:10\r\nNUM:25\r\nend");

        let rep = replace_selection_with_mode(&w("id=42"), (0, 5), r"id=(\d+)", r"[$1]", opts).unwrap();
        assert_eq!(String::from_utf16(&rep.unwrap()).unwrap(), "[42]");

        let multi = w("start\r\nmiddle\r\nend");
        assert!(find_with_mode(&multi, "start.*end", (0, 0), true, opts, None).unwrap().is_none());
        let opts_dot = SearchOpts { dot_matches_newline: true, ..opts };
        let hit = find_with_mode(&multi, "start.*end", (0, 0), true, opts_dot, None).unwrap().unwrap();
        assert_eq!((hit.start, hit.len), (0, multi.len()));
    }

    #[test]
    fn regex_invalid_pattern_returns_err_instead_of_panicking() {
        let doc = w("hello world");
        let opts = SearchOpts { match_case: false, wrap: false, mode: SearchMode::Regex, dot_matches_newline: false, whole_word: false };
        assert!(find_with_mode(&doc, "[unclosed", (0, 0), true, opts, None).is_err());
        assert!(count_matches(&doc, "(abc", opts, None).is_err());
        assert!(replace_all_with_mode(&doc, "*bad", "x", opts, None).is_err());
    }

    #[test]
    fn in_selection_bounds_for_count_and_replace_all() {
        let doc = w("foo bar foo baz foo");
        let opts = SearchOpts { match_case: true, wrap: false, mode: SearchMode::Normal, dot_matches_newline: false, whole_word: false };
        assert_eq!(count_matches(&doc, "foo", opts, None).unwrap(), 3);
        assert_eq!(count_matches(&doc, "foo", opts, Some((4, 15))).unwrap(), 1);
        let (rep_slice, n) = replace_all_with_mode(&doc, "foo", "QUX", opts, Some((4, 15))).unwrap();
        assert_eq!(n, 1);
        assert_eq!(String::from_utf16(&rep_slice).unwrap(), "bar QUX baz");
    }

    #[test]
    fn regex_find_up_and_wrap() {
        let doc = w("cat 1 dog 2 cat 3");
        let opts = SearchOpts { match_case: true, wrap: true, mode: SearchMode::Regex, dot_matches_newline: false, whole_word: false };
        let h1 = find_with_mode(&doc, r"cat \d", (12, 17), false, opts, None).unwrap().unwrap();
        assert_eq!((h1.start, h1.len, h1.wrapped), (0, 5, false));
        let h2 = find_with_mode(&doc, r"cat \d", (0, 5), false, opts, None).unwrap().unwrap();
        assert_eq!((h2.start, h2.len, h2.wrapped), (12, 5, true));
    }

    #[test]
    fn regex_upward_empty_match_advances_past_caret() {
        let doc = w("abx");
        let opts = SearchOpts { match_case: true, wrap: true, mode: SearchMode::Regex, dot_matches_newline: false, whole_word: false };
        let h1 = find_with_mode(&doc, "x*", (3, 3), false, opts, None).unwrap().unwrap();
        assert_eq!((h1.start, h1.len, h1.wrapped), (2, 1, false));
        let h2 = find_with_mode(&doc, "x*", (h1.start, h1.start + h1.len), false, opts, None).unwrap().unwrap();
        assert_eq!((h2.start, h2.len, h2.wrapped), (1, 0, false));
        let h3 = find_with_mode(&doc, "x*", (h2.start, h2.start + h2.len), false, opts, None).unwrap().unwrap();
        assert_eq!((h3.start, h3.len, h3.wrapped), (0, 0, false));
        let h4 = find_with_mode(&doc, "x*", (0, 0), false, opts, None).unwrap().unwrap();
        assert_eq!((h4.start, h4.len, h4.wrapped), (2, 1, true));
        let opts_nowrap = SearchOpts { wrap: false, ..opts };
        assert_eq!(find_with_mode(&doc, "x*", (0, 0), false, opts_nowrap, None).unwrap(), None);
        let doc2 = w("bb");
        let g1 = find_with_mode(&doc2, "a?", (2, 2), false, opts, None).unwrap().unwrap();
        assert_eq!((g1.start, g1.len), (1, 0));
        let g2 = find_with_mode(&doc2, "a?", (g1.start, g1.start + g1.len), false, opts, None).unwrap().unwrap();
        assert_eq!((g2.start, g2.len), (0, 0));
    }

    #[test]
    fn regex_range_keeps_true_line_anchors() {
        let doc = w("one\ntwox\nthree");
        let opts = SearchOpts { match_case: true, wrap: false, mode: SearchMode::Regex, dot_matches_newline: false, whole_word: false };
        assert_eq!(count_matches(&doc, "^wo", opts, Some((5, 9))).unwrap(), 0);
        assert_eq!(count_matches(&doc, "^two", opts, Some((4, 9))).unwrap(), 1);
        assert_eq!(count_matches(&doc, "two$", opts, Some((4, 7))).unwrap(), 0);
        assert_eq!(count_matches(&doc, "twox$", opts, Some((4, 9))).unwrap(), 1);
        let (slice_out, n) = replace_all_with_mode(&doc, "^wo", "WO", opts, Some((5, 9))).unwrap();
        assert_eq!(n, 0);
        assert_eq!(String::from_utf16(&slice_out).unwrap(), "wox\n");
        let (slice_out, n) = replace_all_with_mode(&doc, "^two", "TWO", opts, Some((4, 9))).unwrap();
        assert_eq!(n, 1);
        assert_eq!(String::from_utf16(&slice_out).unwrap(), "TWOx\n");
        let (slice_out, n) = replace_all_with_mode(&doc, "two$", "TWO", opts, Some((4, 7))).unwrap();
        assert_eq!(n, 0);
        assert_eq!(String::from_utf16(&slice_out).unwrap(), "two");
    }

    #[test]
    fn extended_nul_escape_does_not_truncate_replacement() {
        assert_eq!(unescape_extended(r"a\0b"), "ab");
        assert_eq!(unescape_extended(r"a\x00b"), "ab");
        assert_eq!(sanitize_for_edit(&[97, 0, 98]), vec![97, 98]);
        let doc = w("one two");
        let opts = SearchOpts { match_case: true, wrap: false, mode: SearchMode::Extended, dot_matches_newline: false, whole_word: false };
        let (out, n) = replace_all_with_mode(&doc, " ", r"X\0Y", opts, None).unwrap();
        assert_eq!(n, 1);
        assert_eq!(String::from_utf16(&out).unwrap(), "oneXYtwo");
        let rep = replace_selection_with_mode(&w("two"), (0, 3), "two", r"X\0Y", opts).unwrap().unwrap();
        assert_eq!(String::from_utf16(&rep).unwrap(), "XY");
        assert!(!rep.contains(&0));
    }
}
