//! View › Auto-complete: which rest of a word the editor shows in gray after the
//! caret. Pure text rules; `app/hint.rs` asks, draws and types. The words come from
//! the open tabs and, in plain text, Markdown and Org files, from a list of common
//! English words (`assets/words-en.txt`, made by `assets/make_words.py`). They live in
//! memory only.

use std::collections::HashMap;
use std::sync::OnceLock;

/// The longest word that is offered, in letters.
const MAX_WORD: usize = 30;
/// A hint starts after this many typed letters, and saves at least `MIN_REST`.
pub const MIN_TYPED: usize = 2;
pub const MIN_REST: usize = 2;
/// How much text of a tab is read, in UTF-16 units: around the caret of the tab
/// that is typed in, and at the end of each other tab.
pub const OWN_TEXT: usize = 1_000_000;
pub const OTHER_TEXT: usize = 128 * 1024;
/// How many tabs keep their words. With the limits above: under 10 MB.
pub const MAX_TABS: usize = 12;

/// A letter of a script that separates its words and runs left to right: Latin,
/// Greek, Cyrillic, Armenian. Not Chinese, Japanese, Thai, Hebrew or Arabic.
fn is_letter(c: char) -> bool {
    c.is_alphabetic() && matches!(c as u32, 0..=0x58F | 0x1E00..=0x1FFF)
}

/// What a tab holds, by its file name.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Lang {
    /// Plain text, Markdown and Org: English words help here.
    Prose,
    /// A code file: only words of files of the same language.
    Code(String),
    /// Settings and data (YAML, INI, JSON, ...): a value can be a secret, so
    /// its words stay in their own tab.
    Data(String),
    /// Secrets (.env, keys, certificates): never read, and no hint in it.
    Secret,
}

pub fn lang(path: Option<&str>) -> Lang {
    let Some(path) = path else { return Lang::Prose };
    let name = path.rsplit(['\\', '/']).next().unwrap_or(path).to_lowercase();
    let ext = name.rsplit_once('.').map_or("", |(_, e)| e);
    if crate::syntax::kind(path) == Some(crate::syntax::Kind::Env)
        || name.starts_with(".env")
        || ["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"].iter().any(|s| name.starts_with(s))
        || ["secret", "credential", "password", "passwd", "htpasswd", "netrc", "pgpass", "npmrc", "pypirc", "git-credentials"].iter().any(|s| name.contains(s))
        || matches!(
            ext,
            "env" | "pem" | "key" | "pub" | "crt" | "cer" | "cert" | "der" | "csr" | "crl" | "p7b" | "p7c" | "p7s" | "p8" | "p12" | "pfx" | "ppk" | "asc" | "gpg" | "pgp" | "sig" | "jks" | "keystore" | "kdb" | "kdbx" | "ovpn" | "token" | "tfvars" | "tfstate" | "rdp"
        )
    {
        return Lang::Secret;
    }
    let family = match ext {
        "" => match name.as_str() {
            "makefile" | "dockerfile" | "gemfile" | "rakefile" | "vagrantfile" | "jenkinsfile" => return Lang::Code(name),
            _ => return Lang::Prose,
        },
        "txt" | "text" | "md" | "markdown" | "mdown" | "mkd" | "org" => return Lang::Prose,
        "yaml" | "yml" | "ini" | "inf" | "toml" | "json" | "jsonc" | "json5" | "jsonl" | "ndjson" | "xml" | "config" | "conf" | "cfg" | "cnf" | "properties" | "reg" | "plist" | "log" | "csv" | "tsv" | "sql" | "tf" | "hcl" => return Lang::Data(ext.into()),
        "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts" => "js",
        "c" | "h" | "cc" | "cpp" | "cxx" | "hh" | "hpp" | "hxx" => "c",
        "htm" | "html" | "xhtml" => "html",
        "py" | "pyw" | "pyi" => "py",
        "ps1" | "psm1" | "psd1" => "ps1",
        "bat" | "cmd" => "bat",
        "sh" | "bash" | "zsh" => "sh",
        e => e,
    };
    Lang::Code(family.into())
}

/// The text holds a key or a certificate, in a file of any name.
fn has_key_block(t: &[u16]) -> bool {
    const MARK: &[u8] = b"-----BEGIN ";
    t.windows(MARK.len()).any(|w| w.iter().zip(MARK).all(|(&a, &b)| a == b as u16))
}

// ---------------------------------------------------------------- the word list

/// The list of common English words, sorted by key.
pub struct Dict {
    words: Vec<Listed>,
    /// For a word: how likely each next word is. Sorted by the first index.
    pairs: Vec<(u32, u32, f32)>,
}

struct Listed {
    key: Box<str>,
    /// Always starts with a capital: London.
    name: bool,
    p: f32,
}

/// The list as it is in the exe. A line of the first part is the length of the
/// start that it shares with the line before (as '0' + n), the rest of the word,
/// and its frequency. A line of the second part is a word, then each next word
/// with its frequency. A frequency is one character, a fifth of an octave each.
static WORDS: &str = include_str!("../assets/words-en.txt");

/// The list, once something has read it (`Dict::load` takes about 1 ms).
static DICT: OnceLock<Dict> = OnceLock::new();

impl Dict {
    pub fn load() -> &'static Dict {
        DICT.get_or_init(|| Dict::parse(WORDS))
    }

    /// None until `load` ran on the worker thread.
    pub fn ready() -> Option<&'static Dict> {
        DICT.get()
    }

    fn parse(s: &str) -> Dict {
        let level = |c: u8| 2f32.powf(-((c - b'!') as f32) / 5.0);
        let mut words: Vec<Listed> = Vec::with_capacity(s.len() / 6);
        let mut last = String::new();
        let mut lines = s.lines().filter(|l| !l.starts_with('#'));
        for line in lines.by_ref().take_while(|l| !l.is_empty()) {
            let b = line.as_bytes();
            last.truncate((b[0] - b'0') as usize);
            let rest = &line[1..line.len() - 1];
            let name = rest.starts_with(' ');
            last.push_str(rest.trim_start());
            words.push(Listed { key: last.as_str().into(), name, p: level(b[b.len() - 1]) });
        }
        let at = |w: &str| words.binary_search_by(|l| (*l.key).cmp(w)).ok().map(|i| i as u32);
        let mut pairs = Vec::new();
        for line in lines {
            let mut it = line.split(' ');
            let Some(first) = it.next().and_then(at) else { continue };
            for w in it {
                if let Some(second) = at(&w[..w.len() - 1]) {
                    pairs.push((first, second, level(w.as_bytes()[w.len() - 1])));
                }
            }
        }
        pairs.sort_by_key(|p| p.0);
        Dict { words, pairs }
    }

    fn has(&self, key: &str) -> bool {
        self.words.binary_search_by(|l| (*l.key).cmp(key)).is_ok()
    }
}

// ---------------------------------------------------------------- the words of a tab

struct Word {
    key: Box<str>,
    /// Where its uses start in `Index::uses`.
    from: u32,
    /// Written with a capital each time.
    name: bool,
    /// Another tab can offer it.
    share: bool,
}

/// The words of one tab, sorted by key, with the place of each use.
pub struct Index {
    words: Vec<Word>,
    /// (place in the text, index of the word before or NONE), by word.
    uses: Vec<(u32, u32)>,
}

const NONE: u32 = u32::MAX;

/// The key of a word in prose: "Word" counts as "word", other capitals stay.
fn fold(w: &str) -> (String, bool) {
    let mut it = w.chars();
    let first = it.next().unwrap_or(' ');
    if first.is_uppercase() && it.clone().all(char::is_lowercase) {
        (first.to_lowercase().chain(it).collect(), true)
    } else {
        (w.to_string(), false)
    }
}

/// Words that name a secret: a word on such a line, or on the line under it,
/// stays in its own tab.
const SECRET_MARKS: [&str; 26] = [
    "pass", "pwd", "pw:", "pw=", "secret", "token", "key", "credential", "auth", "login", "user", "pin", "cvv", "wifi", "wi-fi", "ssid", "bearer", "private", "code", "seed", "recovery", "密码", "口令", "密钥", "令牌", "パスワード",
];

fn names_a_secret(line: &str) -> bool {
    let l = line.to_lowercase();
    SECRET_MARKS.iter().any(|m| l.contains(m))
}

impl Index {
    /// Read `text`, which starts at `base` in its tab. `dict` for prose only.
    /// `caret`: the word there is not finished, so it does not count.
    pub fn build(text: &[u16], base: usize, caret: Option<usize>, lang: &Lang, dict: Option<&Dict>) -> Index {
        struct Seen {
            id: u32,
            count: u32,
            lower: bool,
            /// Beside the name of a secret, or in quotes in code.
            secret: bool,
            /// On a line of a few words, which can be a bare password.
            bare: bool,
        }
        let mut called: Vec<bool> = Vec::new(); // by id
        let mut seen: HashMap<String, Seen> = HashMap::new();
        let mut uses: Vec<(u32, u32, u32)> = Vec::new(); // (id, place, id before)
        let empty = Index { words: Vec::new(), uses: Vec::new() };
        if *lang == Lang::Secret || has_key_block(text) {
            return empty;
        }
        let prose = *lang == Lang::Prose;
        let mut secret_above = false;
        let mut at = base;
        for row in text.split(|&c| c == 10 || c == 13) {
            let place = at;
            at += row.len() + 1;
            if row.is_empty() {
                continue;
            }
            let line = String::from_utf16_lossy(row);
            let names = names_a_secret(&line);
            let secret = names || secret_above;
            let bare = prose && line.split_whitespace().count() < 5;
            secret_above = names;
            let mut before = NONE;
            let mut quote = None;
            let mut units = 0; // UTF-16 length before the token
            for (token, glued) in tokens(&line, prose) {
                let here = place + units;
                units += token.chars().map(char::len_utf16).sum::<usize>();
                let first = token.chars().next().unwrap_or(' ');
                if !(is_letter(first) || first == '_') {
                    if !prose && before != NONE && quote.is_none() && first == '(' {
                        called[before as usize] = true;
                    }
                    for c in token.chars() {
                        if !prose && matches!(c, '"' | '\'' | '`') {
                            quote = if quote == Some(c) { None } else { quote.or(Some(c)) };
                        }
                        if !c.is_whitespace() {
                            before = NONE;
                        }
                    }
                    continue;
                }
                let letters = token.chars().count();
                let open = caret.is_some_and(|c| (here..=base_end(here, token)).contains(&c));
                if open || glued || letters > MAX_WORD || !token.chars().any(is_letter) {
                    before = NONE;
                    continue;
                }
                let (key, title) = if prose { fold(token) } else { (token.to_string(), false) };
                let next = seen.len() as u32;
                let s = seen.entry(key).or_insert_with(|| {
                    called.push(false);
                    Seen { id: next, count: 0, lower: false, secret: false, bare: false }
                });
                s.count += 1;
                s.lower |= !title;
                s.secret |= secret || quote.is_some();
                s.bare |= bare;
                uses.push((s.id, here as u32, before));
                before = s.id;
            }
        }
        let mut list: Vec<(String, Seen)> = seen.into_iter().collect();
        list.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        let mut rank = vec![0u32; list.len()];
        for (i, (_, s)) in list.iter().enumerate() {
            rank[s.id as usize] = i as u32;
        }
        for u in uses.iter_mut() {
            u.0 = rank[u.0 as usize];
            if u.2 != NONE {
                u.2 = rank[u.2 as usize];
            }
        }
        uses.sort_unstable();
        let mut from = 0;
        let words = list
            .into_iter()
            .map(|(key, s)| {
                let known = dict.is_some_and(|d| d.has(&key));
                // Another tab offers a word of the list, a function that is called, or
                // a word used three times or more, always in sentences.
                let share = !s.secret && !matches!(lang, Lang::Data(_)) && (known || called[s.id as usize] || s.count >= 3 && !s.bare);
                let w = Word { key: key.into(), from, name: !s.lower, share };
                from += s.count;
                w
            })
            .collect();
        Index { words, uses: uses.into_iter().map(|u| (u.1, u.2)).collect() }
    }

    fn uses_of(&self, i: usize) -> &[(u32, u32)] {
        let to = self.words.get(i + 1).map_or(self.uses.len(), |w| w.from as usize);
        &self.uses[self.words[i].from as usize..to]
    }

    fn find(&self, key: &str) -> Option<u32> {
        self.words.binary_search_by(|w| (*w.key).cmp(key)).ok().map(|i| i as u32)
    }

    /// About how much memory it takes.
    pub fn bytes(&self) -> usize {
        self.uses.capacity() * 8 + self.words.iter().map(|w| std::mem::size_of::<Word>() + w.key.len() + 16).sum::<usize>()
    }
}

/// Where a token that starts at `here` ends, in UTF-16 units.
fn base_end(here: usize, token: &str) -> usize {
    here + token.encode_utf16().count()
}

/// Cut a line into words and what is between them. The flag: the word is glued
/// to a digit or a sign that makes it no plain word (a name, a path, a token).
fn tokens(line: &str, prose: bool) -> impl Iterator<Item = (&str, bool)> {
    let part = move |c: char| is_letter(c) || c == '_' || c.is_numeric();
    let mut rest = line;
    let mut before = ' ';
    std::iter::from_fn(move || {
        let first = rest.chars().next()?;
        let word = part(first);
        let end = rest.find(|c: char| part(c) != word).unwrap_or(rest.len());
        let (token, tail) = rest.split_at(end);
        rest = tail;
        let prev = std::mem::replace(&mut before, token.chars().next_back().unwrap_or(' '));
        if !word {
            return Some((token, false));
        }
        let mut next = tail.chars();
        let after = next.next().unwrap_or(' ');
        let joins = next.next().is_some_and(|c| part(c) || !c.is_whitespace() && !")]}>\"'*_,;:!?".contains(c));
        let glued = token.chars().any(char::is_numeric)
            || token.chars().all(|c| c == '_')
            || prose && (token.contains('_') || GLUE.contains(prev) || prev.is_alphabetic() || after.is_alphabetic() || GLUE.contains(after) && (after != '.' || joins) || "'’".contains(after) && joins && !tail[after.len_utf8()..].starts_with(['s', 'S']) || "'’".contains(prev) && token.chars().count() < 4);
        Some((token, glued))
    })
}

/// Next to one of these a word in prose is part of a name, a path or a token.
const GLUE: &str = "@/\\._~$%&=+#|<";

// ---------------------------------------------------------------- the hint

/// What the caret stands after.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Typed {
    /// The letters of the word so far.
    pub word: String,
    /// The word before, on the same line with only spaces between.
    prev: Option<String>,
    /// The word starts a sentence.
    start: bool,
}

/// Read the line `before` the caret. None: no hint here.
pub fn typed(before: &str, prose: bool) -> Option<Typed> {
    let part = |c: char| is_letter(c) || !prose && c == '_';
    let from = before.char_indices().rev().take_while(|&(_, c)| part(c)).last()?.0;
    let (head, word) = before.split_at(from);
    let letters = word.chars().filter(|&c| is_letter(c)).count();
    if letters < MIN_TYPED || word.chars().count() > MAX_WORD || !word.chars().next_back().is_some_and(is_letter) {
        return None;
    }
    if let Some(c) = head.chars().next_back() {
        if c.is_alphanumeric() || prose && (GLUE.contains(c) || "'’".contains(c) && head.trim_end_matches(c).ends_with(char::is_alphanumeric)) {
            return None;
        }
    }
    let gap = head.trim_end();
    let prev = (gap.len() < head.len()).then(|| &gap[gap.char_indices().rev().take_while(|&(_, c)| part(c)).last().map_or(gap.len(), |(i, _)| i)..]).filter(|w| !w.is_empty());
    let prev = prev.map(|w| if prose { fold(w).0 } else { w.to_string() });
    let bare = head.trim_end_matches(|c: char| c.is_whitespace() || "\"'“‘([*_>#-".contains(c));
    let start = bare.is_empty() || bare.ends_with(['.', '!', '?', ':']);
    Some(Typed { word: word.to_string(), prev, start })
}

/// The numbers of the ranking, from a search over texts that are not in the replay test.
#[derive(Clone, Copy, Debug)]
struct Tune {
    /// How sure a hint must be: its share of all words that can follow.
    sure: f32,
    /// The same after a wrong hint in the same word.
    sure_again: f32,
    /// The word list counts as this many words of the tab.
    list: f32,
    /// A use near the caret counts more: by how much, and how far (in characters).
    near: f32,
    reach: f32,
    /// A use in another tab.
    other: f32,
    /// The word before, as the tab uses it, and how many uses of it count half.
    pair: f32,
    pair_half: f32,
    /// The word before, as the list has it.
    list_pair: f32,
    /// The words that no source knows: a share, and a fixed part.
    unknown: f32,
    unknown_min: f32,
}

const TUNE: Tune = Tune { sure: 0.4, sure_again: 0.55, list: 8000.0, near: 5.0, reach: 1000.0, other: 0.3, pair: 0.07, pair_half: 3.0, list_pair: 0.5, unknown: 0.05, unknown_min: 2e-6 };

/// The rest of the word at the caret, or None when no word is sure enough.
/// `tabs`: the tab itself first (true), then others. `at`: the caret in the tab.
/// `again`: this word already had a wrong hint.
pub fn suggest(t: &Typed, tabs: &[(&Index, bool)], dict: Option<&Dict>, at: usize, prose: bool, again: bool) -> Option<String> {
    suggest_with(&TUNE, t, tabs, dict, at, prose, again)
}

fn suggest_with(k: &Tune, t: &Typed, tabs: &[(&Index, bool)], dict: Option<&Dict>, at: usize, prose: bool, again: bool) -> Option<String> {
    // In prose the keys are in small letters. "Wo" and "WO" look for "wo".
    let upper = prose && t.word.chars().all(char::is_uppercase);
    let (low, title) = if upper { (t.word.to_lowercase(), true) } else if prose { fold(&t.word) } else { (t.word.clone(), false) };
    let low = low.as_str();
    // A word with a capital inside a sentence is a name.
    let fits = |name: bool| match (title, name) {
        (false, true) => 0.0,
        (true, false) if !upper && !t.start => 0.1,
        _ => 1.0,
    };
    let words = tabs.iter().map(|&(ix, own)| ix.uses.len() as f32 * if own { 1.0 } else { k.other }).sum::<f32>() + if dict.is_some() { k.list } else { 1.0 };
    let mut score: HashMap<&str, f32> = HashMap::new();
    for &(ix, own) in tabs {
        let weight = if own { 1.0 } else { k.other };
        let prev = t.prev.as_deref().and_then(|p| ix.find(p));
        let pair = prev.map_or(0.0, |p| weight * k.pair / (ix.uses_of(p as usize).len() as f32 + k.pair_half));
        let from = ix.words.partition_point(|w| *w.key < *low);
        for (i, w) in ix.words.iter().enumerate().skip(from).take_while(|(_, w)| w.key.starts_with(low)) {
            let f = fits(w.name);
            if f == 0.0 || !own && !w.share {
                continue;
            }
            let uses = ix.uses_of(i);
            let mut s = uses.len() as f32;
            if own {
                // Farther away a use adds less than 1 in 400.
                let far = (6.0 * k.reach) as usize;
                let from = uses.partition_point(|u| (u.0 as usize) < at.saturating_sub(far));
                s += uses[from..].iter().take_while(|u| (u.0 as usize) < at + far).map(|u| k.near * (-(at.abs_diff(u.0 as usize) as f32) / k.reach).exp()).sum::<f32>();
            }
            s *= weight / words;
            if prev.is_some() {
                s += pair * uses.iter().filter(|u| Some(u.1) == prev).count() as f32;
            }
            *score.entry(&w.key).or_default() += s * f;
        }
    }
    if let Some(d) = dict {
        let from = d.words.partition_point(|w| *w.key < *low);
        let to = from + d.words[from..].partition_point(|w| w.key.starts_with(low));
        for w in &d.words[from..to] {
            let f = fits(w.name);
            if f > 0.0 {
                *score.entry(&w.key).or_default() += k.list * w.p * LIST_SHARE * f / words;
            }
        }
        if let Some(p) = t.prev.as_deref().and_then(|p| d.words.binary_search_by(|l| (*l.key).cmp(p)).ok()) {
            let a = d.pairs.partition_point(|x| x.0 < p as u32);
            for x in d.pairs[a..].iter().take_while(|x| x.0 == p as u32).filter(|x| (from..to).contains(&(x.1 as usize))) {
                let w = &d.words[x.1 as usize];
                *score.entry(&w.key).or_default() += k.list_pair * x.2 * fits(w.name);
            }
        }
    }
    let sum: f32 = score.values().sum::<f32>() * (1.0 + k.unknown) + k.unknown_min;
    // On a tie the first word, so that a hint does not depend on the map's order.
    let (best, s) = score.into_iter().max_by(|a, b| a.1.total_cmp(&b.1).then_with(|| b.0.cmp(a.0)))?;
    let rest = &best[low.len()..];
    if s < sum * if again { k.sure_again } else { k.sure } || rest.chars().count() < MIN_REST {
        return None;
    }
    Some(if upper { rest.to_uppercase() } else { rest.to_string() })
}

/// The share of the most frequent word of the list ("the") in English text.
const LIST_SHARE: f32 = 0.051;

/// What a typed letter does to the hint on screen.
pub enum Kept {
    /// It was the next letter of the hint: the same word stays, this is its rest.
    Same(String),
    /// The word is typed as shown, and the rest is too short to show.
    Gone,
    /// There was no hint, or the letter is another one: ask again.
    Ask,
}

pub fn next_after(rest: Option<String>, typed: char) -> Kept {
    match rest.as_deref().and_then(|r| r.strip_prefix(typed)) {
        Some(r) if r.chars().count() >= MIN_REST => Kept::Same(r.to_string()),
        Some(_) => Kept::Gone,
        None => Kept::Ask,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    /// The result of a replay.
    #[derive(Default, Debug, Clone, Copy)]
    struct Score {
        words: usize,
        /// Words with at least one wrong hint.
        wrong: usize,
        taken: usize,
        keys: usize,
        saved: usize,
    }

    impl Score {
        fn wrong_per_100(&self) -> f32 {
            self.wrong as f32 * 100.0 / self.words as f32
        }
        fn saved_share(&self) -> f32 {
            self.saved as f32 * 100.0 / self.keys as f32
        }
    }

    /// Type `text` key by key as the editor sees it. A right hint is taken with Tab at
    /// once (one key). The tab's words are read again each 100 words.
    fn replay(k: &Tune, text: &str, lang: &Lang, out: &mut Score) {
        let prose = *lang == Lang::Prose;
        let dict = prose.then(Dict::load);
        let part = |c: char| is_letter(c) || !prose && c == '_';
        let units = w(text);
        let mut ix = Index::build(&[], 0, None, lang, dict);
        let mut since = 0;
        let mut at = 0; // UTF-16
        for line in text.split_inclusive('\n') {
            let mut from = 0;
            while from < line.len() {
                let rest = &line[from..];
                let end = rest.find(|c| !part(c)).unwrap_or(rest.len());
                if end == 0 {
                    let c = rest.chars().next().unwrap();
                    from += c.len_utf8();
                    at += c.len_utf16();
                    out.keys += 1;
                    continue;
                }
                let word = &rest[..end];
                out.words += 1;
                since += 1;
                let (mut wrong, mut hint): (bool, Option<String>) = (false, None);
                let mut typed_len = 0;
                for c in word.chars() {
                    out.keys += 1;
                    typed_len += c.len_utf8();
                    at += c.len_utf16();
                    let before = &line[..from + typed_len];
                    hint = match next_after(hint, c) {
                        Kept::Same(h) => Some(h),
                        Kept::Gone => None,
                        Kept::Ask => typed(before, prose).filter(|_| is_letter(c)).and_then(|t| suggest_with(k, &t, &[(&ix, true)], dict, at, prose, wrong)),
                    };
                    if let Some(h) = &hint {
                        if word[typed_len..] == **h {
                            out.taken += 1;
                            out.saved += h.chars().count() - 1;
                            at += h.encode_utf16().count();
                            break;
                        }
                        wrong = true;
                    }
                }
                // The keys of a taken rest count too: a share of all keys without hints.
                out.keys += word[typed_len..].chars().count();
                out.wrong += wrong as usize;
                from += end;
                if since >= 100 {
                    since = 0;
                    ix = Index::build(&units[..at], 0, None, lang, dict);
                }
            }
        }
    }

    fn texts(dir: &str) -> Vec<String> {
        let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "txt")).collect();
        files.sort();
        files.iter().map(|p| std::fs::read_to_string(p).unwrap()).collect()
    }

    fn index(s: &str, lang: Lang) -> Index {
        let prose = lang == Lang::Prose;
        Index::build(&w(s), 0, None, &lang, prose.then(Dict::load))
    }

    /// The hint after TYPED, in a tab with the text OWN and another tab with OTHER.
    fn hint(typed_line: &str, own: &str, other: &str, lang: Lang) -> Option<String> {
        let prose = lang == Lang::Prose;
        let (a, b) = (index(own, lang.clone()), index(other, lang));
        suggest(&typed(typed_line, prose)?, &[(&a, true), (&b, false)], prose.then(Dict::load), own.len(), prose, false)
    }

    fn prose(typed_line: &str, own: &str, other: &str) -> Option<String> {
        hint(typed_line, own, other, Lang::Prose)
    }

    fn code() -> Lang {
        Lang::Code("rs".into())
    }

    #[test]
    fn a_common_word_is_offered_after_a_few_letters() {
        assert_eq!(prose("this is impor", "", "").as_deref(), Some("tant"));
        assert_eq!(prose("Impor", "", "").as_deref(), Some("tant"));
        assert_eq!(prose("IMPOR", "", "").as_deref(), Some("TANT"));
    }

    #[test]
    fn no_hint_for_one_letter_or_for_one_letter_saved() {
        assert_eq!(typed("a w", true), None);
        assert_eq!(prose("importan", "", ""), None);
    }

    #[test]
    fn a_word_of_the_tab_wins_when_it_is_used_near() {
        assert_eq!(prose("the Zanz", "We went to Zanzibar.", "").as_deref(), Some("ibar"));
        assert_eq!(prose("the zanz", "We went to Zanzibar.", ""), None, "a name keeps its capital");
    }

    #[test]
    fn the_word_at_the_caret_does_not_count() {
        let t = w("This is impor");
        let d = Dict::load();
        for (caret, found) in [(Some(13), false), (Some(10), false), (Some(3), true), (None, true)] {
            assert_eq!(Index::build(&t, 0, caret, &Lang::Prose, Some(d)).find("impor").is_some(), found, "{caret:?}");
        }
    }

    #[test]
    fn the_word_before_helps() {
        let own = "red marble, red marble, red marble, blue market, blue market, blue market";
        assert_eq!(prose("the red mar", own, "").as_deref(), Some("ble"));
        assert_eq!(prose("the blue mar", own, "").as_deref(), Some("ket"));
    }

    #[test]
    fn a_code_file_gets_no_english_and_keeps_its_case() {
        assert_eq!(hint("let impor", "", "", code()), None);
        assert_eq!(hint("x = read_fi", "fn read_file_now() {}", "", code()).as_deref(), Some("le_now"));
        assert_eq!(hint("x = Read_fi", "fn read_file_now() {}", "", code()), None);
    }

    #[test]
    fn a_word_with_a_digit_and_a_long_word_are_never_offered() {
        assert_eq!(prose("the xylo", "the xylophon3 xylophon3 xylophon3", ""), None);
        assert_eq!(hint("xylo", "xylophon3(); xylophon3_x();", "", code()), None);
        let long = "q".repeat(31);
        assert_eq!(prose("the qqq", &format!("{long} {long} {long}"), ""), None);
        assert_eq!(prose("the ghp", "ghpAbCdEf9ghIjK/ghpSecretPart+ghpOther", ""), None);
    }

    #[test]
    fn a_secret_stays_in_its_own_tab() {
        for other in [
            "password: swordfish",
            "password:\nswordfish",
            "swordfish",
            "swordfish\nswordfish\nswordfish\nswordfish",
            "the wifi password of the house is swordfish, yes swordfish, always swordfish",
            "door code swordfish and gate swordfish and roof swordfish and more words",
            "my own word for this one is swordfish",
            "https://a.example/swordfish and https://a.example/swordfish and https://a.example/swordfish",
            "me@swordfish.example wrote to me@swordfish.example about me@swordfish.example",
        ] {
            assert_eq!(prose("the swordf", "", other), None, "{other}");
        }
        for other in ["let k = \"swordfish\"; let j = \"swordfish\"; f(\"swordfish\");", "let password = swordfish; let b = swordfish; let c = swordfish;", "let x = swordfish;"] {
            assert_eq!(hint("the swordf", "", other, code()), None, "{other}");
        }
    }

    #[test]
    fn an_ordinary_word_crosses_tabs() {
        let notes = "We met the people of Quuxford in spring. Then Quuxford sent us a letter. All of Quuxford came to see it.";
        assert_eq!(prose("we saw Quux", "", notes).as_deref(), Some("ford"));
        assert_eq!(hint("x = parse_he", "", "fn parse_header(b: u8) {}", code()).as_deref(), Some("ader"));
    }

    #[test]
    fn a_settings_file_keeps_its_words_and_a_secret_file_has_none() {
        let yaml = Lang::Data("yaml".into());
        let t = "db: swordfish\na: swordfish\nb: swordfish\nc: swordfish";
        assert_eq!(hint("d: swordf", "", t, yaml.clone()), None);
        assert_eq!(hint("d: swordf", t, "", yaml).as_deref(), Some("ish"));
        assert!(index("swordfish and swordfish", Lang::Secret).words.is_empty());
        assert!(index("-----BEGIN RSA PRIVATE KEY-----\nabcd", Lang::Prose).words.is_empty());
    }

    #[test]
    fn the_file_name_gives_the_language() {
        for p in ["C:\\a\\.env", ".env.local", "prod.env", "a.pem", "server.KEY", "x.crt", "id_rsa", "id_ed25519.pub", "secrets.yaml", ".npmrc", "my passwords.txt", ".git-credentials"] {
            assert_eq!(lang(Some(p)), Lang::Secret, "{p}");
        }
        for p in ["a.txt", "b.MD", "c.org", "README", "d.markdown"] {
            assert_eq!(lang(Some(p)), Lang::Prose, "{p}");
        }
        assert_eq!(lang(None), Lang::Prose);
        assert_eq!(lang(Some("a.tsx")), lang(Some("b.js")));
        assert_ne!(lang(Some("a.rs")), lang(Some("b.py")));
        assert_eq!(lang(Some("a.yml")), Lang::Data("yml".into()));
    }

    #[test]
    fn no_hint_in_a_name_a_path_or_a_script_with_no_spaces() {
        for s in ["me@impor", "C:\\impor", "a/impor", "x.impor", "file_impor", "3impor", "don't impor'impor", "中文", "重要impor", "カタカナ", "שלום", "สวัสดี"] {
            assert_eq!(prose(s, "", ""), None, "{s}");
        }
        assert!(index("这是一个 重要 重要 重要 カタカナ カタカナ", Lang::Prose).words.is_empty());
    }

    #[test]
    fn typing_the_shown_letters_keeps_the_word() {
        assert!(matches!(next_after(Some("tant".into()), 't'), Kept::Same(r) if r == "ant"));
        assert!(matches!(next_after(Some("nt".into()), 'n'), Kept::Gone));
        assert!(matches!(next_after(Some("tant".into()), 'x'), Kept::Ask));
        assert!(matches!(next_after(None, 'x'), Kept::Ask));
    }

    #[test]
    fn the_word_list_is_small_and_clean() {
        assert!(WORDS.len() <= 150 * 1024, "{}", WORDS.len());
        let d = Dict::load();
        assert!(d.words.len() > 10_000 && d.pairs.len() > 3_000);
        assert!(d.words.windows(2).all(|w| w[0].key < w[1].key));
        assert!(d.words.iter().all(|w| w.key.chars().all(|c| c.is_ascii_lowercase())));
        for w in ["fuck", "shit", "bitch", "nude", "rape", "whore", "bastard"] {
            assert!(!d.has(w));
        }
        for w in ["class", "skill", "assess", "title", "therapist"] {
            assert!(d.has(w), "{w}");
        }
        assert_eq!(Dict::parse(&WORDS.replace("\r\n", "\n").replace('\n', "\r\n")).words.len(), d.words.len());
    }

    /// Normal English that the list and the numbers in TUNE were not made with
    /// (tests/fixtures/autocomplete/README.md). A wrong hint is worse than none.
    #[test]
    fn replay_of_normal_text_has_few_wrong_hints() {
        let mut s = Score::default();
        for t in texts(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/autocomplete")) {
            replay(&TUNE, &t, &Lang::Prose, &mut s);
        }
        println!("{} words: {:.1} wrong hints per 100 words, {:.1}% of the keys saved", s.words, s.wrong_per_100(), s.saved_share());
        assert!(s.words > 5_000 && s.wrong_per_100() <= 22.0 && s.saved_share() >= 8.0, "{s:?}");
    }

    /// How the two numbers move with TUNE.sure: cargo test --release curve -- --ignored --nocapture
    #[test]
    #[ignore]
    fn curve() {
        for sure in [0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8] {
            let mut s = Score::default();
            for t in texts(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/autocomplete")) {
                replay(&Tune { sure, sure_again: sure + 0.15, ..TUNE }, &t, &Lang::Prose, &mut s);
            }
            println!("sure {sure}: {:.1} wrong hints per 100 words, {:.1}% of the keys saved", s.wrong_per_100(), s.saved_share());
        }
    }

    /// A tab of 500 KB: its words are small and a hint is fast.
    #[test]
    #[ignore]
    fn cost() {
        let t = texts(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/autocomplete")).concat().repeat(9);
        let t = w(&t);
        let t0 = std::time::Instant::now();
        let ix = Index::build(&t, 0, None, &Lang::Prose, Some(Dict::load()));
        println!("{} KB: read in {:?}, {} KB kept", t.len() / 1024, t0.elapsed(), ix.bytes() / 1024);
        for line in ["the th", "the co", "in st", "of impor"] {
            let t0 = std::time::Instant::now();
            for _ in 0..100 {
                std::hint::black_box(suggest(&typed(line, true).unwrap(), &[(&ix, true)], Some(Dict::load()), t.len(), true, false));
            }
            println!("{line}: {:?}", t0.elapsed() / 100);
        }
    }
}
