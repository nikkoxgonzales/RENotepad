//! Property tests of the n-gram engine. The rules are in docs/dev/BUGS.md.

use super::*;
use crate::invariants::{check, same, Rule};
use std::collections::HashMap;
use structures::{Fenwick, IdTable, MaxTree};

/// Judge: a plain list of whole numbers, so each sum is exact.
#[test]
fn prop_prefix_sums_equal_the_sums_of_a_list() {
    check(0x7000_0000, 1500, &[], 0, 40, |c| {
        let mut list: Vec<f64> = c.nums.iter().skip(20).map(|&n| (n % 1000) as f64).collect();
        let mut tree = Fenwick::new(list.iter().copied());
        for step in c.nums.iter().take(20).filter(|_| !list.is_empty()).copied().collect::<Vec<_>>() {
            let (at, more) = (step % list.len(), (step / 64) as f64);
            list[at] += more;
            tree.add(at, more);
        }
        for end in 0..=list.len() {
            same("sum", &tree.prefix(end), &list[..end].iter().sum::<f64>())?;
        }
        Ok(())
    });
}

/// Judge: the range, sorted. Equal values can come in any order.
#[test]
fn prop_the_best_words_of_a_range_equal_a_sorted_list() {
    check(0x7001_0000, 2000, &[], 0, 40, |c| {
        let mut list: Vec<f32> = c.nums.iter().skip(12).map(|&n| (n % 50) as f32).collect();
        let mut tree = MaxTree::new(list.clone());
        for step in c.nums.iter().skip(3).take(9) {
            if !list.is_empty() {
                let at = step % list.len();
                list[at] = (step / 64 % 50) as f32;
                tree.set(at, list[at]);
            }
        }
        let (a, b) = (c.n(0) % (list.len() + 1), c.n(1) % (list.len() + 1));
        let (lo, hi, k) = (a.min(b), a.max(b), c.n(2) % 12);
        let (mut heap, mut out) = (Vec::new(), Vec::new());
        tree.top_k(lo, hi, k, &mut heap, &mut out);
        let mut want = list[lo..hi].to_vec();
        want.sort_by(|x, y| y.total_cmp(x));
        want.truncate(k);
        same("values", &out.iter().map(|&i| list[i as usize]).collect::<Vec<_>>(), &want)?;
        let mut ids = out.clone();
        ids.sort_unstable();
        ids.dedup();
        ensure(ids.len() == out.len() && ids.iter().all(|&i| (lo..hi).contains(&(i as usize))), || format!("ids {out:?} of {lo}..{hi}"))
    });
}

/// Judge: HashMap.
#[test]
fn prop_the_count_table_equals_a_hash_map() {
    check(0x7002_0000, 1500, &[], 0, 80, |c| {
        let mut table: IdTable<u32> = IdTable::with_capacity(c.n(0) % 40);
        let mut map: HashMap<u64, u32> = HashMap::new();
        for &n in &c.nums {
            // Few keys, so that they come again. Large ones too: two word ids make one key.
            let key = if n % 2 == 0 { (n % 97) as u64 } else { (n as u64 % 31) << 32 | 7 };
            let (value, fresh) = table.entry(key);
            same("new key", &fresh, &!map.contains_key(&key))?;
            *value += 1;
            *map.entry(key).or_default() += 1;
        }
        same("length", &table.len(), &map.len())?;
        same("list", &table.iter().collect::<HashMap<_, _>>(), &map)?;
        for key in (0..100).chain((0..32).map(|k| k << 32 | 7)) {
            same("value", &table.get(key), &map.get(&key).copied())?;
        }
        Ok(())
    });
}

const WORDS: [&str; 16] = [
    "the ", "report ", "Refactor ", "parser ", "don't ", "I ", "zqorbit ", "OAuth ", "caf\u{e9} ", "stra\u{df}e ", "\u{130}stanbul ", "PRs ", "go. ", "and, ", "\u{1F600} ", "a ",
];

#[test]
fn prop_a_chance_lies_between_zero_and_one() {
    // Few inputs: each one unpacks the word list again, so that a seed stands alone.
    check(0x7003_0000, 12, &WORDS, 60, 40, |c| {
        let mut e = Engine::new();
        for (k, words) in c.atoms.chunks(6).enumerate() {
            for _ in 0..1 + c.n(k) % 5 {
                e.learn(1 + (c.n(k) % 3) as u32, &words.concat(), c.n(k) % 2 == 0);
            }
        }
        for &n in &c.nums {
            e.model.tab = 1 + (n % 3) as u32;
            let before: String = (0..n % 4).map(|k| WORDS[(n / 16 + k * 5) % WORDS.len()]).collect();
            let word = WORDS[n / 256 % WORDS.len()].trim();
            let typed: String = word.chars().take(1 + n / 4096 % 4).collect();
            if let Some((rest, chance)) = e.query.complete(&e.model, &before, &typed) {
                ensure((0.0..=1.0).contains(&chance), || format!("chance {chance} for {before:?} + {typed:?}"))?;
                ensure(!rest.is_empty() && !rest.contains(char::is_whitespace), || format!("rest {rest:?} for {before:?} + {typed:?}"))?;
            }
        }
        Ok(())
    });
}

/// "hunterword" is only on a line that names a secret, or on the line after it.
#[test]
fn prop_a_secret_line_is_never_learned() {
    let atoms = [
        "The password of the box is hunterword and nothing more. ",
        "Here is the PIN for all of us:\nhunterword goes in the second field of the page. ",
        "Here is the PIN for all of us:\r\nhunterword goes in the second field of the page. ",
        "Here is the PIN for all of us:\r\r\nhunterword goes in the second field of the page. ",
        "We went to the hills in spring. ", "He said that it\u{2019}s fine to go now! ", "short line", "\n", "\r\n", "\r", "`", "```\n", "<b>", "\u{1F600}", "\u{4E2D}\u{6587} ",
    ];
    check(0x7004_0000, 3000, &atoms, 14, 1, |c| {
        let t = c.units();
        for caret in [None, Some(c.pos(0, &t))] {
            for s in sentences(&t, caret) {
                ensure(!s.contains("hunterword"), || format!("learned {s:?}, caret {caret:?}"))?;
            }
        }
        Ok(())
    });
    // The rule is not empty: the same kind of line with no secret is learned.
    let plain: Vec<u16> = "We went to the hunterword hills in spring.".encode_utf16().collect();
    assert_eq!(sentences(&plain, None).len(), 1);
}

#[test]
fn prop_masked_text_keeps_each_place_and_any_caret_can_ask() {
    let atoms = [
        "`", "``", "```", "~~~", "<", ">", "</b>", "<b ", "<!--", "-->", "=\"", "word", " it\u{2019}s", "\n", "\r\n", "\r", " ", "\u{e9}", "\u{1F600}", "\u{4E2D}", "#", "'",
    ];
    check(0x7005_0000, 4000, &atoms, 24, 0, |c| {
        let text = c.text();
        let masked = prose::mask_non_prose(&text);
        same("length", &masked.len(), &text.len())?;
        for (k, (a, b)) in text.bytes().zip(masked.bytes()).enumerate() {
            ensure(a == b || b == b' ' && a != b'\n', || format!("byte {k}: {a} became {b}"))?;
        }
        let t = c.units();
        // Also inside a surrogate pair: the caret comes from the control.
        for at in 0..=t.len() + 1 {
            if let Some((_, word)) = query(&t, at) {
                ensure(!word.is_empty() && !word.contains(char::is_whitespace), || format!("asks for {word:?} at {at}"))?;
            }
        }
        Ok(())
    });
}

fn ensure(ok: bool, why: impl FnOnce() -> String) -> Rule {
    if ok { Ok(()) } else { Err(why()) }
}
