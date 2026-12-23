//! The web prior: how often each word and each pair of words is used in English text on the
//! web, and which words a dictionary has. `assets/words-web.bin` has it, made by
//! `assets/pack_words.py`: the 150,000 most frequent words of Peter Norvig's counts in byte
//! order, their pairs, and the sentence starts. Decoded on the worker thread.

use std::io::Read;

const PACKED: &[u8] = include_bytes!("../../assets/words-web.bin");
/// Share of real sentence starts that Norvig's `<S> w` rows cover.
const SENTENCE_COVERAGE: f64 = 0.6;
/// Web count from which a word is trusted as a real spelling even outside
/// the dictionary.
const TRUSTED_WEB_COUNT: f32 = 200_000.0;

/// Sorted word list as one string plus end offsets.
pub struct SortedWords {
    text: String,
    ends: Vec<u32>,
}

impl SortedWords {
    /// `same`: how many bytes each word shares with the word before.
    fn unpack(same: &[u8], rest: &[u8]) -> Self {
        let (mut text, mut ends) = (Vec::with_capacity(rest.len() * 2), Vec::with_capacity(same.len()));
        let mut start = 0;
        for (&n, tail) in same.iter().zip(rest.split(|&b| b == b'\n')) {
            let from = start;
            start = text.len();
            text.extend_from_within(from..from + n as usize);
            text.extend_from_slice(tail);
            ends.push(text.len() as u32);
        }
        text.shrink_to_fit();
        Self { text: String::from_utf8(text).expect("the word list is UTF-8"), ends }
    }

    /// Number of words.
    pub const fn len(&self) -> usize {
        self.ends.len()
    }

    /// Word `i`.
    #[inline]
    pub fn get(&self, i: usize) -> &str {
        let start = if i == 0 { 0 } else { self.ends[i - 1] as usize };
        &self.text[start..self.ends[i] as usize]
    }

    /// Index range of the words starting with `prefix`.
    pub fn range(&self, prefix: &str) -> (usize, usize) {
        let lo = self.lower_bound(prefix);
        // Words starting with `prefix` are contiguous from `lo`.
        let (mut a, mut b) = (lo, self.len());
        while a < b {
            let mid = usize::midpoint(a, b);
            if self.get(mid).starts_with(prefix) {
                a = mid + 1;
            } else {
                b = mid;
            }
        }
        (lo, a)
    }

    /// First index whose word is `>= key`.
    #[inline]
    pub fn lower_bound(&self, key: &str) -> usize {
        let (mut lo, mut hi) = (0, self.len());
        while lo < hi {
            let mid = usize::midpoint(lo, hi);
            if self.get(mid) < key {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo
    }

    /// Index of `word`.
    pub fn find(&self, word: &str) -> Option<usize> {
        let at = self.lower_bound(word);
        (at < self.len() && self.get(at) == word).then_some(at)
    }

    /// Heap bytes held by the list.
    pub const fn heap_bytes(&self) -> usize {
        self.text.capacity() + self.ends.capacity() * 4
    }
}

/// Web unigram and bigram statistics indexed by web id (lexicographic rank).
pub struct WebPrior {
    /// Vocabulary in byte order.
    pub words:    SortedWords,
    /// Norvig count per word.
    pub count:    Vec<f32>,
    /// Unigram share `p0` per word.
    pub p0:       Vec<f32>,
    /// Cumulative `p0` (`p0_cum[i]` = sum over words `< i`).
    pub p0_cum:   Vec<f64>,
    in_dict:      Vec<u64>,
    coarse:       Vec<u64>,
    /// Dictionary words outside the vocabulary.
    dict_only:    SortedWords,
    /// Bigram slot per context word (index `len()` = sentence start).
    slot:         Vec<u32>,
    /// Follower rows per slot: `start[slot]..start[slot + 1]`.
    start:        Vec<u32>,
    /// Follower web ids, ascending within a slot.
    pub follower: Vec<u32>,
    /// `P_web(w | v)` per row.
    pub prob:     Vec<f32>,
    /// Covered mass `S(v) = Σ_w P_web(w | v)` per slot (capped at 1).
    pub covered:  Vec<f32>,
}

/// No bigram slot.
pub const NO_SLOT: u32 = u32::MAX;

/// The parts of the unpacked data, in order. The data is a part of the exe: a wrong
/// length is a build defect, and the tests decode it.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> &'a [u8] {
        let (part, rest) = self.0.split_at(len);
        self.0 = rest;
        part
    }

    fn u32(&mut self) -> usize {
        self.take(4).iter().rev().fold(0, |n, &b| n << 8 | b as usize)
    }

    /// Numbers stored as all first bytes, all second bytes, and so on.
    fn floats(&mut self, n: usize) -> Vec<f32> {
        let b = self.take(4 * n);
        (0..n).map(|i| f32::from_le_bytes([b[i], b[n + i], b[2 * n + i], b[3 * n + i]])).collect()
    }

    fn varint(&mut self) -> u32 {
        let (mut n, mut shift) = (0, 0);
        loop {
            let b = self.take(1)[0];
            n |= u32::from(b & 127) << shift;
            if b < 128 {
                return n;
            }
            shift += 7;
        }
    }

    /// One bit for each word.
    fn bits(&mut self, n: usize) -> Vec<u64> {
        self.take(n.div_ceil(8)).chunks(8).map(|c| c.iter().rev().fold(0, |w, &b| w << 8 | u64::from(b))).collect()
    }
}

impl WebPrior {
    /// Takes some hundredths of a second: never on the UI thread.
    pub fn decode() -> Self {
        let size = u32::from_le_bytes([PACKED[0], PACKED[1], PACKED[2], PACKED[3]]) as usize;
        let mut raw = Vec::with_capacity(size);
        flate2::read::DeflateDecoder::new(&PACKED[4..]).read_to_end(&mut raw).expect("the word list unpacks");
        let mut r = Reader(&raw);
        let (n, n_dict, n_ctx, n_rows) = (r.u32(), r.u32(), r.u32(), r.u32());
        let sentence_total = f64::from_bits(r.u32() as u64 | (r.u32() as u64) << 32);
        let count = r.floats(n);
        let in_dict = r.bits(n);
        let coarse = r.bits(n);
        let mut last = 0;
        let contexts: Vec<u32> = (0..n_ctx)
            .map(|_| {
                last += r.varint();
                last
            })
            .collect();
        let lengths: Vec<u32> = (0..n_ctx).map(|_| r.varint()).collect();
        let deltas: Vec<u32> = (0..n_rows).map(|_| r.varint()).collect();
        let counts = r.floats(n_rows);
        let (same, same_dict) = (r.take(n), r.take(n_dict));
        let end = r.0.iter().enumerate().filter(|(_, &b)| b == b'\n').nth(n - 1).map_or(0, |(i, _)| i + 1);
        let words = SortedWords::unpack(same, r.take(end));
        let dict_only = SortedWords::unpack(same_dict, r.0);

        let total: f64 = count.iter().map(|&c| f64::from(c)).sum();
        let p0: Vec<f32> = count.iter().map(|&c| (f64::from(c) / total) as f32).collect();
        let mut p0_cum = Vec::with_capacity(n + 1);
        let mut acc = 0.0f64;
        p0_cum.push(0.0);
        for &p in &p0 {
            acc += f64::from(p);
            p0_cum.push(acc);
        }
        let mut slot = vec![NO_SLOT; n + 1];
        let mut start = Vec::with_capacity(n_ctx + 1);
        let mut follower = Vec::with_capacity(n_rows);
        let mut prob = Vec::with_capacity(n_rows);
        let mut covered = Vec::with_capacity(n_ctx);
        let mut row = 0usize;
        for (s, (&ctx, &len)) in contexts.iter().zip(&lengths).enumerate() {
            let ctx = ctx as usize;
            slot[ctx] = s as u32;
            start.push(row as u32);
            let denominator = if ctx == n { sentence_total / SENTENCE_COVERAGE } else { f64::from(count[ctx]) };
            let (mut id, mut mass) = (0u32, 0.0f64);
            for i in row..row + len as usize {
                id += deltas[i];
                let p = f64::from(counts[i]) / denominator;
                follower.push(id);
                prob.push(p as f32);
                mass += p;
            }
            covered.push(mass.min(1.0) as f32);
            row += len as usize;
        }
        start.push(row as u32);
        Self { words, count, p0, p0_cum, in_dict, coarse, dict_only, slot, start, follower, prob, covered }
    }

    /// Number of vocabulary words.
    pub const fn len(&self) -> usize {
        self.words.len()
    }

    /// Whether web word `id` is a dictionary word.
    #[inline]
    pub fn in_dict(&self, id: usize) -> bool {
        self.in_dict[id / 64] >> (id % 64) & 1 == 1
    }

    /// A coarse word: not offered before the user typed it.
    pub fn coarse(&self, id: usize) -> bool {
        self.coarse[id / 64] >> (id % 64) & 1 == 1
    }

    /// Whether `word` (lowercase) is a real spelling: in the dictionary, or
    /// at least [`TRUSTED_WEB_COUNT`] on the web. `web_id` is its web id.
    pub fn trusted(&self, word: &str, web_id: Option<usize>) -> bool {
        match web_id {
            Some(id) => self.in_dict(id) || self.count[id] >= TRUSTED_WEB_COUNT,
            None => self.dict_only.find(word).is_some(),
        }
    }

    /// Bigram slot of context web id `id` (`len()` = sentence start).
    #[inline]
    pub fn slot(&self, id: usize) -> u32 {
        self.slot[id]
    }

    /// Row range of `slot`.
    #[inline]
    pub fn rows(&self, slot: u32) -> (usize, usize) {
        (self.start[slot as usize] as usize, self.start[slot as usize + 1] as usize)
    }

    /// First row of `slot` whose follower id is `>= id`.
    #[inline]
    pub fn lower_row(&self, slot: u32, id: u32) -> usize {
        let (lo, hi) = self.rows(slot);
        lo + self.follower[lo..hi].partition_point(|&x| x < id)
    }

    /// `P_web(id | slot)`, 0 when absent.
    #[inline]
    pub fn prob_of(&self, slot: u32, id: u32) -> f32 {
        let at = self.lower_row(slot, id);
        if at < self.rows(slot).1 && self.follower[at] == id {
            self.prob[at]
        } else {
            0.0
        }
    }

    /// Heap bytes held by the prior.
    pub const fn heap_bytes(&self) -> usize {
        self.words.heap_bytes()
            + self.dict_only.heap_bytes()
            + self.count.capacity() * 4
            + self.p0.capacity() * 4
            + self.p0_cum.capacity() * 8
            + (self.in_dict.capacity() + self.coarse.capacity()) * 8
            + self.slot.capacity() * 4
            + self.start.capacity() * 4
            + self.follower.capacity() * 4
            + self.prob.capacity() * 4
            + self.covered.capacity() * 4
    }
}
