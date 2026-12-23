//! View › Auto-complete in plain text, Markdown and Org files: the n-gram engine of
//! OMP (oh-my-pi), https://github.com/can1357/oh-my-pi, crates/predict/src/ngram and prose.rs.
//! MIT license, see LICENSE.txt here. It joins word and word pair counts of English web
//! text (`web.rs`) with what the user wrote in the open tabs (`model.rs`), and ranks the
//! words that start with the typed letters (`query.rs`).
//!
//! This file is ours: which text of a tab is learned, and what the caret asks. Memory only:
//! OMP's snapshot file is left out. A word near the name of a secret, and each word of
//! a line of a few words (it can be a bare password), is never learned.

mod hygiene;
mod model;
mod prose;
mod query;
mod structures;
#[cfg(test)]
mod tests;
mod text;
mod vocab;
mod web;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use crate::complete;
use structures::{hash_str, FastMap};

/// How much text before the caret is read to know what is code, in UTF-16 units.
const WINDOW: usize = 20_000;
/// How much text before the word the engine gets, in characters.
const BEFORE: usize = 2_000;
/// The longest word that is learned or completed, in letters.
const MAX_WORD: usize = 30;

/// The engine. Ceiling: what a closed tab taught stays until auto-complete is off or
/// the app ends, because the counts cannot be taken back.
struct Engine {
    model: model::Model,
    query: query::QueryState,
    /// For each open tab: the sentences learned from it, and how often.
    seen: HashMap<u32, FastMap<u64, u32>>,
}

static ENGINE: Mutex<Option<Box<Engine>>> = Mutex::new(None);
/// The setting, for a worker that decodes while the user turns it off.
static ON: AtomicBool = AtomicBool::new(false);
/// The editor asked while a worker held the engine: the worker makes a pause.
static ASKED: AtomicBool = AtomicBool::new(false);

fn engine() -> MutexGuard<'static, Option<Box<Engine>>> {
    ENGINE.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Engine {
    fn new() -> Self {
        Engine { model: model::Model::new(model::Params::default(), web::WebPrior::decode()), query: Default::default(), seen: HashMap::new() }
    }

    fn complete(&mut self, tab: u32, before: &str, prefix: &str) -> Option<String> {
        self.model.tab = tab;
        let (rest, sure) = self.query.complete(&self.model, before, prefix)?;
        (sure as f32 >= self.model.params.show_threshold).then_some(rest)
    }

    fn learn(&mut self, tab: u32, sentence: &str, own: bool) {
        self.model.tab = tab;
        self.model.learn(sentence, own);
    }

    fn bytes(&self) -> usize {
        self.model.heap_bytes() + self.model.web.heap_bytes() + self.query.heap_bytes()
    }
}

pub fn turn_on() {
    ON.store(true, Ordering::SeqCst);
}

/// Forget all that was learned, and give the memory back.
pub fn turn_off() {
    ON.store(false, Ordering::SeqCst);
    *engine() = None;
}

/// Learn the new sentences of a tab, on a worker thread. The first call unpacks the
/// word list. `caret`: only in the tab that the user types in. `open`: the open tabs.
pub fn read_tab(tab: u32, open: &[u32], text: &[u16], caret: Option<usize>) {
    if engine().is_none() {
        let fresh = Box::new(Engine::new());
        let mut e = engine();
        if ON.load(Ordering::SeqCst) && e.is_none() {
            *e = Some(fresh);
        }
    }
    let list = sentences(text, caret);
    let mut seen = match engine().as_mut() {
        Some(e) => {
            e.seen.retain(|t, _| open.contains(t));
            e.seen.remove(&tab).unwrap_or_default()
        }
        None => return,
    };
    let mut counts: FastMap<u64, u32> = FastMap::default();
    for s in &list {
        let key = hash_str(s);
        let n = counts.entry(key).or_default();
        *n += 1;
        let known = seen.entry(key).or_default();
        if *n <= *known {
            continue;
        }
        *known = *n;
        match engine().as_mut() {
            Some(e) => e.learn(tab, s, caret.is_some()),
            None => return,
        }
        if ASKED.swap(false, Ordering::SeqCst) {
            // Longer than the timer that asks again.
            std::thread::sleep(Duration::from_millis(30));
        }
    }
    if let Some(e) = engine().as_mut() {
        e.seen.insert(tab, seen);
    }
}

pub enum Answer {
    Rest(String),
    Nothing,
    /// The word list is not unpacked yet, or a worker learns: ask again in a moment.
    Busy,
}

/// The rest of the word `prefix` after `before` (from `query`). Never waits.
pub fn ask(tab: u32, before: &str, prefix: &str) -> Answer {
    match ENGINE.try_lock().ok().as_deref_mut() {
        Some(Some(e)) => e.complete(tab, before, prefix).map_or(Answer::Nothing, Answer::Rest),
        _ => {
            ASKED.store(true, Ordering::SeqCst);
            Answer::Busy
        }
    }
}

/// About how much memory the word list and the learned words take.
pub fn bytes() -> usize {
    engine().as_ref().map_or(0, |e| e.bytes())
}

/// Text as the engine reads it: one kind of line end, and ’ in a word as '.
fn plain(t: &[u16]) -> String {
    let s = String::from_utf16_lossy(t).replace('\r', "\n");
    if !s.contains('’') {
        return s;
    }
    let mut last = ' ';
    s.chars()
        .map(|c| {
            let c = if c == '’' && last.is_alphabetic() { '\'' } else { c };
            last = c;
            c
        })
        .collect()
}

/// A word that is part of a path, a name with signs or a token, or has letters of a
/// script with no spaces between words. Nothing of it is learned.
fn is_token(word: &str) -> bool {
    let core = word.trim_matches(|c: char| "\"'()[]{}*_,;:!?.…“”‘’-–—".contains(c));
    core.chars().any(|c| c.is_numeric() || "@/\\._~$%&=+#|<^!?".contains(c) || c.is_alphabetic() && !complete::is_letter(c)) || core.split(|c: char| !c.is_alphabetic()).any(|w| w.chars().count() > MAX_WORD)
}

/// The sentences of a tab's text that can be learned. The one with the caret is not
/// finished. The text before the caret comes last: the engine counts the last ones more.
fn sentences(text: &[u16], caret: Option<usize>) -> Vec<String> {
    let mut list = Vec::new();
    if complete::has_key_block(text) {
        return list;
    }
    let all = plain(text);
    let caret = caret.map(|c| plain(&text[..c.min(text.len())]).len());
    let masked = prose::mask_non_prose(&all);
    let mut before_caret = 0;
    let mut secret_above = false;
    let place = |s: &str| s.as_ptr() as usize - all.as_ptr() as usize;
    for line in all.split('\n').filter(|l| !l.is_empty()) {
        let names = complete::names_a_secret(line);
        let secret = std::mem::replace(&mut secret_above, names) || names;
        if secret || line.split_whitespace().count() < 5 {
            continue;
        }
        let mut words = line.split_whitespace().peekable();
        let (mut sentence, mut from) = (String::new(), place(line));
        while let Some(word) = words.next() {
            let (at, end) = (place(word), place(word) + word.len());
            if !sentence.is_empty() {
                sentence.push(' ');
            }
            // A sign that breaks the chain of words, and is no word itself.
            let hidden = masked.as_bytes()[at..end].contains(&b' ');
            sentence.push_str(if hidden || is_token(word) { "=" } else { word });
            let ends = word.trim_end_matches(|c: char| "\"')]*_”’".contains(c)).ends_with(['.', '!', '?']);
            if !ends && words.peek().is_some() {
                continue;
            }
            let done = std::mem::take(&mut sentence);
            if !caret.is_some_and(|c| (from..=end + 1).contains(&c)) {
                list.push(done);
            }
            if caret.is_some_and(|c| end < c) {
                before_caret = list.len();
            }
            from = end + 1;
        }
    }
    list.rotate_left(before_caret);
    list
}

/// The code block that is open at the end of `t`: its fence.
fn open_fence(t: &[u16]) -> Option<String> {
    let mut open: Option<(u16, usize)> = None;
    for line in t.split(|&c| c == 10 || c == 13) {
        let indent = line.iter().take_while(|&&c| c == 32).count();
        let Some(&c) = line.get(indent).filter(|&&c| indent < 4 && (c == 96 || c == 126)) else { continue };
        let n = line[indent..].iter().take_while(|&&x| x == c).count();
        match open {
            None if n >= 3 => open = Some((c, n)),
            Some((o, m)) if o == c && n >= m && line[indent + n..].iter().all(|&c| c == 32 || c == 9) => open = None,
            _ => {}
        }
    }
    open.map(|(c, n)| String::from_utf16_lossy(&vec![c; n]))
}

/// What the engine is asked at the caret `at`: the text before the word, and its letters
/// so far. None: no hint here (code, a path, a script that has no spaces).
pub fn query(t: &[u16], at: usize) -> Option<(String, String)> {
    let head = &t[..at.min(t.len())];
    // From a line start, so that a code block is seen.
    let cut = head.len().saturating_sub(WINDOW);
    let cut = if cut == 0 { 0 } else { head[cut..].iter().position(|&c| c == 10 || c == 13).map_or(cut, |i| cut + i) };
    let mut text = plain(&head[cut..]);
    if let Some(fence) = open_fence(&head[..cut]) {
        text.insert_str(0, &fence);
    }
    let start = text.char_indices().rev().take_while(|&(_, c)| prose::is_word_char(c)).last()?.0;
    let (before, word) = text.split_at(start);
    if word.chars().count() > MAX_WORD || !word.chars().all(|c| c == '\'' || complete::is_letter(c)) || before.ends_with(['.', '#', '$', '%', '&', '+', '~']) {
        return None;
    }
    let from = before.rfind('\n').map_or(0, |i| i + 1);
    let line = &text[from..];
    let (at, end) = (start - from, line.len());
    // Inside inline code that has no end yet.
    if line.matches('`').count() % 2 == 1 || !prose::is_prose_word(line, &prose::mask_non_prose(line), at, end) || !prose::is_prose_word(line, &prose::mask_non_prose(&text)[from..], at, end) {
        return None;
    }
    let keep = before.char_indices().rev().take(BEFORE).last().map_or(0, |(i, _)| i);
    Some((before[keep..].to_string(), word.to_string()))
}
