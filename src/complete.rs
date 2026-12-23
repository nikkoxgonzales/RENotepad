//! View › Auto-complete: which rest of a word the editor shows in gray after the
//! caret in a code, settings or data file. Pure text rules; `app/hint.rs` asks, draws and
//! types. The words come from the open tabs and live in memory only. Plain text, Markdown
//! and Org files have another engine: `ngram`.

use std::collections::HashMap;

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
pub fn is_letter(c: char) -> bool {
    c.is_alphabetic() && matches!(c as u32, 0..=0x58F | 0x1E00..=0x1FFF)
}

/// What a tab holds, by its file name.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Lang {
    /// Plain text, Markdown and Org: `ngram` has their words.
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
pub fn has_key_block(t: &[u16]) -> bool {
    const MARK: &[u8] = b"-----BEGIN ";
    t.windows(MARK.len()).any(|w| w.iter().zip(MARK).all(|(&a, &b)| a == b as u16))
}

// ---------------------------------------------------------------- the words of a tab

struct Word {
    key: Box<str>,
    /// Where its uses start in `Index::uses`.
    from: u32,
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

/// Words that name a secret: a word on such a line, or on the line under it,
/// stays in its own tab.
const SECRET_MARKS: [&str; 26] = [
    "pass", "pwd", "pw:", "pw=", "secret", "token", "key", "credential", "auth", "login", "user", "pin", "cvv", "wifi", "wi-fi", "ssid", "bearer", "private", "code", "seed", "recovery", "密码", "口令", "密钥", "令牌", "パスワード",
];

pub fn names_a_secret(line: &str) -> bool {
    let l = line.to_lowercase();
    SECRET_MARKS.iter().any(|m| l.contains(m))
}

impl Index {
    /// Read `text`, which starts at `base` in its tab.
    /// `caret`: the word there is not finished, so it does not count.
    pub fn build(text: &[u16], base: usize, caret: Option<usize>, lang: &Lang) -> Index {
        struct Seen {
            id: u32,
            count: u32,
            /// Beside the name of a secret, or in quotes.
            secret: bool,
        }
        let mut called: Vec<bool> = Vec::new(); // by id
        let mut seen: HashMap<String, Seen> = HashMap::new();
        let mut uses: Vec<(u32, u32, u32)> = Vec::new(); // (id, place, id before)
        let empty = Index { words: Vec::new(), uses: Vec::new() };
        if matches!(lang, Lang::Secret | Lang::Prose) || has_key_block(text) {
            return empty;
        }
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
            secret_above = names;
            let mut before = NONE;
            let mut quote = None;
            let mut units = 0; // UTF-16 length before the token
            for (token, glued) in tokens(&line) {
                let here = place + units;
                units += token.chars().map(char::len_utf16).sum::<usize>();
                let first = token.chars().next().unwrap_or(' ');
                if !(is_letter(first) || first == '_') {
                    if before != NONE && quote.is_none() && first == '(' {
                        called[before as usize] = true;
                    }
                    for c in token.chars() {
                        if matches!(c, '"' | '\'' | '`') {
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
                let next = seen.len() as u32;
                let s = seen.entry(token.to_string()).or_insert_with(|| {
                    called.push(false);
                    Seen { id: next, count: 0, secret: false }
                });
                s.count += 1;
                s.secret |= secret || quote.is_some();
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
                // Another tab offers a function that is called, or a word used three
                // times or more.
                let share = !s.secret && !matches!(lang, Lang::Data(_)) && (called[s.id as usize] || s.count >= 3);
                let w = Word { key: key.into(), from, share };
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

/// Cut a line into words and what is between them. The flag: the word has a digit,
/// or is only a line of `_`.
fn tokens(line: &str) -> impl Iterator<Item = (&str, bool)> {
    let part = |c: char| is_letter(c) || c == '_' || c.is_numeric();
    let mut rest = line;
    std::iter::from_fn(move || {
        let first = rest.chars().next()?;
        let word = part(first);
        let end = rest.find(|c: char| part(c) != word).unwrap_or(rest.len());
        let (token, tail) = rest.split_at(end);
        rest = tail;
        Some((token, word && (token.chars().any(char::is_numeric) || token.chars().all(|c| c == '_'))))
    })
}

// ---------------------------------------------------------------- the hint

/// What the caret stands after.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Typed {
    /// The letters of the word so far.
    pub word: String,
    /// The word before, on the same line with only spaces between.
    prev: Option<String>,
}

/// Read the line `before` the caret. None: no hint here.
pub fn typed(before: &str) -> Option<Typed> {
    let part = |c: char| is_letter(c) || c == '_';
    let from = before.char_indices().rev().take_while(|&(_, c)| part(c)).last()?.0;
    let (head, word) = before.split_at(from);
    let letters = word.chars().filter(|&c| is_letter(c)).count();
    if letters < MIN_TYPED || word.chars().count() > MAX_WORD || !word.chars().next_back().is_some_and(is_letter) {
        return None;
    }
    if head.chars().next_back().is_some_and(char::is_alphanumeric) {
        return None;
    }
    let gap = head.trim_end();
    let prev = (gap.len() < head.len()).then(|| &gap[gap.char_indices().rev().take_while(|&(_, c)| part(c)).last().map_or(gap.len(), |(i, _)| i)..]).filter(|w| !w.is_empty());
    Some(Typed { word: word.to_string(), prev: prev.map(str::to_string) })
}

/// The numbers of the ranking, from a search over texts.
#[derive(Clone, Copy, Debug)]
struct Tune {
    /// How sure a hint must be: its share of all words that can follow.
    sure: f32,
    /// The same after a wrong hint in the same word.
    sure_again: f32,
    /// A use near the caret counts more: by how much, and how far (in characters).
    near: f32,
    reach: f32,
    /// A use in another tab.
    other: f32,
    /// The word before, as the tab uses it, and how many uses of it count half.
    pair: f32,
    pair_half: f32,
    /// The words that no source knows: a share, and a fixed part.
    unknown: f32,
    unknown_min: f32,
}

const TUNE: Tune = Tune { sure: 0.4, sure_again: 0.55, near: 5.0, reach: 1000.0, other: 0.3, pair: 0.07, pair_half: 3.0, unknown: 0.05, unknown_min: 2e-6 };

/// The rest of the word at the caret, or None when no word is sure enough.
/// `tabs`: the tab itself first (true), then others. `at`: the caret in the tab.
/// `again`: this word already had a wrong hint.
pub fn suggest(t: &Typed, tabs: &[(&Index, bool)], at: usize, again: bool) -> Option<String> {
    let (k, low) = (&TUNE, t.word.as_str());
    let words = tabs.iter().map(|&(ix, own)| ix.uses.len() as f32 * if own { 1.0 } else { k.other }).sum::<f32>() + 1.0;
    let mut score: HashMap<&str, f32> = HashMap::new();
    for &(ix, own) in tabs {
        let weight = if own { 1.0 } else { k.other };
        let prev = t.prev.as_deref().and_then(|p| ix.find(p));
        let pair = prev.map_or(0.0, |p| weight * k.pair / (ix.uses_of(p as usize).len() as f32 + k.pair_half));
        let from = ix.words.partition_point(|w| *w.key < *low);
        for (i, w) in ix.words.iter().enumerate().skip(from).take_while(|(_, w)| w.key.starts_with(low)) {
            if !own && !w.share {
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
            *score.entry(&w.key).or_default() += s;
        }
    }
    let sum: f32 = score.values().sum::<f32>() * (1.0 + k.unknown) + k.unknown_min;
    // On a tie the first word, so that a hint does not depend on the map's order.
    let (best, s) = score.into_iter().max_by(|a, b| a.1.total_cmp(&b.1).then_with(|| b.0.cmp(a.0)))?;
    let rest = &best[low.len()..];
    if s < sum * if again { k.sure_again } else { k.sure } || rest.chars().count() < MIN_REST {
        return None;
    }
    Some(rest.to_string())
}

/// What a typed letter does to the hint on screen.
pub enum Kept {
    /// It was the next letter of the hint: the same word stays, this is its rest.
    Same(String),
    /// The word is typed as shown, and the rest is too short to show.
    Gone,
    /// There was no hint, or the letter is another one: ask again.
    Ask,
}

/// `least`: the shortest rest to show, in letters.
pub fn next_after(rest: Option<String>, typed: char, least: usize) -> Kept {
    match rest.as_deref().and_then(|r| r.strip_prefix(typed)) {
        Some(r) if r.chars().count() >= least => Kept::Same(r.to_string()),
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

    fn index(s: &str, lang: Lang) -> Index {
        Index::build(&w(s), 0, None, &lang)
    }

    /// The hint after TYPED, in a tab with the text OWN and another tab with OTHER.
    fn hint(typed_line: &str, own: &str, other: &str, lang: Lang) -> Option<String> {
        let (a, b) = (index(own, lang.clone()), index(other, lang));
        suggest(&typed(typed_line)?, &[(&a, true), (&b, false)], own.len(), false)
    }

    fn code() -> Lang {
        Lang::Code("rs".into())
    }

    #[test]
    fn no_hint_for_one_letter_or_for_one_letter_saved() {
        assert_eq!(typed("a w"), None);
        assert_eq!(hint("x = importan", "fn important() {}", "", code()), None);
    }

    #[test]
    fn the_word_at_the_caret_does_not_count() {
        let t = w("this is impor");
        for (caret, found) in [(Some(13), false), (Some(10), false), (Some(3), true), (None, true)] {
            assert_eq!(Index::build(&t, 0, caret, &code()).find("impor").is_some(), found, "{caret:?}");
        }
    }

    #[test]
    fn the_word_before_helps() {
        // In turns, so that both words are as near to the caret: nearness counts more.
        let own = "red marble, blue market, red marble, blue market, red marble, blue market";
        assert_eq!(hint("the mar", own, "", code()).as_deref(), Some("ket"));
        assert_eq!(hint("the red mar", own, "", code()).as_deref(), Some("ble"));
        assert_eq!(hint("the blue mar", own, "", code()).as_deref(), Some("ket"));
    }

    #[test]
    fn a_code_file_keeps_its_case() {
        assert_eq!(hint("let impor", "", "", code()), None);
        assert_eq!(hint("x = read_fi", "fn read_file_now() {}", "", code()).as_deref(), Some("le_now"));
        assert_eq!(hint("x = Read_fi", "fn read_file_now() {}", "", code()), None);
    }

    #[test]
    fn a_word_with_a_digit_and_a_long_word_are_never_offered() {
        assert_eq!(hint("xylo", "xylophon3(); xylophon3_x();", "", code()), None);
        let long = "q".repeat(31);
        assert_eq!(hint("the qqq", &format!("{long} {long} {long}"), "", code()), None);
    }

    #[test]
    fn a_secret_stays_in_its_own_tab() {
        for other in ["let k = \"swordfish\"; let j = \"swordfish\"; f(\"swordfish\");", "let password = swordfish; let b = swordfish; let c = swordfish;", "let x = swordfish;"] {
            assert_eq!(hint("the swordf", "", other, code()), None, "{other}");
        }
    }

    #[test]
    fn a_called_function_crosses_tabs() {
        assert_eq!(hint("x = parse_he", "", "fn parse_header(b: u8) {}", code()).as_deref(), Some("ader"));
    }

    #[test]
    fn a_settings_file_keeps_its_words_and_a_secret_file_has_none() {
        let yaml = Lang::Data("yaml".into());
        let t = "db: swordfish\na: swordfish\nb: swordfish\nc: swordfish";
        assert_eq!(hint("d: swordf", "", t, yaml.clone()), None);
        assert_eq!(hint("d: swordf", t, "", yaml).as_deref(), Some("ish"));
        assert!(index("swordfish and swordfish", Lang::Secret).words.is_empty());
        assert!(index("-----BEGIN RSA PRIVATE KEY-----\nabcd", code()).words.is_empty());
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
    fn typing_the_shown_letters_keeps_the_word() {
        assert!(matches!(next_after(Some("tant".into()), 't', MIN_REST), Kept::Same(r) if r == "ant"));
        assert!(matches!(next_after(Some("nt".into()), 'n', MIN_REST), Kept::Gone));
        assert!(matches!(next_after(Some("tant".into()), 'x', MIN_REST), Kept::Ask));
        assert!(matches!(next_after(None, 'x', MIN_REST), Kept::Ask));
    }
}
