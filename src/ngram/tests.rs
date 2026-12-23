use super::*;

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn learn(e: &mut Engine, sentence: &str, times: usize) {
    for _ in 0..times {
        e.learn(1, sentence, true);
    }
}

fn hint(e: &mut Engine, before: &str, prefix: &str) -> Option<String> {
    e.complete(1, before, prefix)
}

#[test]
fn finished_word_holds_its_own_mass() {
    let mut e = Engine::new();
    assert_eq!(hint(&mut e, "", "th").as_deref(), Some("e"));
    // `the` is itself the likeliest word, so no longer word clears the gate.
    assert_eq!(hint(&mut e, "", "the"), None);
}

#[test]
fn hint_stays_while_typing_through_it() {
    let mut e = Engine::new();
    learn(&mut e, "can you refactor the parser module", 20);
    learn(&mut e, "the refactoring went well overall", 8);
    assert_eq!(hint(&mut e, "can you ", "re").as_deref(), Some("factor"));
    assert_eq!(hint(&mut e, "can you ", "ref").as_deref(), Some("actor"));
    assert_eq!(hint(&mut e, "can you ", "refa").as_deref(), Some("ctor"));
}

#[test]
fn one_off_typos_are_never_offered() {
    let mut e = Engine::new();
    learn(&mut e, "please check the iterastion count and the zqorbit value", 1);
    let typo = "iterastion";
    for k in 2..typo.len() {
        assert_ne!(hint(&mut e, "check the ", &typo[..k]).as_deref(), Some(&typo[k..]));
    }
    assert_ne!(hint(&mut e, "the ", "zq").as_deref(), Some("orbit"));
    learn(&mut e, "please check the zqorbit value", 2);
    assert_eq!(hint(&mut e, "the ", "zq").as_deref(), Some("orbit"));
}

#[test]
fn learned_casing_beats_the_allcaps_rule() {
    let mut e = Engine::new();
    learn(&mut e, "log in with OAuth and open the PRs page", 4);
    assert_eq!(hint(&mut e, "log in with ", "OA").as_deref(), Some("uth"));
    assert_eq!(hint(&mut e, "open the ", "PR").as_deref(), Some("s"));
    assert_eq!(hint(&mut e, "log in with ", "oa").as_deref(), Some("uth"));
}

#[test]
fn single_letters_complete_from_context() {
    let mut e = Engine::new();
    learn(&mut e, "can you help me figure out why the build fails", 3);
    learn(&mut e, "I need to figure out the release notes", 2);
    assert_eq!(hint(&mut e, "Can you help me figure ", "o").as_deref(), Some("ut"));
    assert_eq!(hint(&mut e, "", "I"), None);
}

#[test]
fn new_words_survive_a_compaction() {
    let mut e = Engine::new();
    learn(&mut e, "please check the zqorbit value", 3);
    e.model.compact();
    assert_eq!(e.complete(2, "the ", "zq").as_deref(), Some("orbit"));
}

#[test]
fn a_new_word_crosses_tabs_after_three_uses() {
    let mut e = Engine::new();
    learn(&mut e, "we went to see zqorbit in the spring", 2);
    assert_eq!(e.complete(2, "went to ", "zqo"), None);
    learn(&mut e, "we went to see zqorbit in the spring", 1);
    assert_eq!(e.complete(2, "went to ", "zqo").as_deref(), Some("rbit"));
}

#[test]
fn a_tab_that_comes_back_does_not_count_again() {
    let mut e = Engine::new();
    for tab in 1..5 {
        e.learn_new(tab, "we went to see zqorbit in the spring", 1, true);
    }
    assert_eq!(e.complete(5, "went to ", "zqo"), None);
}

#[test]
fn a_secret_never_leaves_its_tab() {
    for other in [
        "password: zqorbit and more words here",
        "my password is on the line below:\nzqorbit is the word for the door",
        "zqorbit\nzqorbit\nzqorbit\nzqorbit",
        "https://a.example/zqorbit and https://a.example/zqorbit and https://a.example/zqorbit then",
        "me@zqorbit.example wrote to me@zqorbit.example about me@zqorbit.example and so on",
        "-----BEGIN RSA PRIVATE KEY-----\nzqorbit is zqorbit is zqorbit is zqorbit and zqorbit",
        "run `zqorbit` and `zqorbit` and `zqorbit` and then stop here",
    ] {
        let list = sentences(&w(&format!("{other}\n\n").repeat(3)), None);
        assert!(!list.iter().any(|s| s.contains("zqorbit")), "{other}");
    }
    // The words of a pass phrase are in the word list: their order must not be learned.
    let phrase = "correct horse battery staple\n".repeat(9);
    assert!(sentences(&w(&phrase), None).is_empty());
}

#[test]
fn the_sentence_at_the_caret_is_not_learned() {
    let t = "This is the first one of all. This is the second one of all.\nAnd this is the third of them.";
    assert_eq!(sentences(&w(t), None).len(), 3);
    assert_eq!(sentences(&w(t), Some(40)), ["And this is the third of them.", "This is the first one of all."]);
    assert_eq!(sentences(&w(t), Some(t.len())).len(), 2);
}

#[test]
fn a_coarse_word_waits_for_the_user() {
    let mut e = Engine::new();
    assert_ne!(hint(&mut e, "this is ", "shi").as_deref(), Some("t"));
    learn(&mut e, "this is shit and I say it again", 5);
    assert_eq!(hint(&mut e, "this is ", "shi").as_deref(), Some("t"));
}

#[test]
fn no_question_in_code_a_path_or_a_script_with_no_spaces() {
    let ask = |s: &str| query(&w(s), s.encode_utf16().count());
    for s in ["me@impor", "C:\\impor", "a/impor", "x.impor", "file_impor", "3impor", "see `impor", "```\nimpor", "~~~\na\n\nimpor", "<a href=\"impor", "中文", "重要impor", "カタカナ", "שלום", "สวัสดี", "word "] {
        assert_eq!(ask(s), None, "{s}");
    }
    for s in ["impor", "I don’t", "- impor", "```\na\n```\nimpor", "a `b` impor", "a<br> impor"] {
        assert!(ask(s).is_some(), "{s}");
    }
    // A code block that starts far above.
    assert_eq!(ask(&format!("```\n{}impor", "some code here\n".repeat(3000))), None);
    assert!(ask(&format!("```\na\n```\n{}impor", "some text here\n".repeat(3000))).is_some());
}

/// Time and memory: cargo test --release ngram_cost -- --ignored --nocapture
#[test]
#[ignore]
fn ngram_cost() {
    let t0 = std::time::Instant::now();
    let mut e = Engine::new();
    println!("unpacked in {:?}, {} KB", t0.elapsed(), e.bytes() / 1024);
    let t = w(include_str!("../../tests/fixtures/autocomplete/emma.txt"));
    let t0 = std::time::Instant::now();
    for s in sentences(&t, None) {
        e.learn(1, &s, true);
    }
    println!("{} KB learned in {:?}, {} KB", t.len() / 1024, t0.elapsed(), e.bytes() / 1024);
    for line in ["She was a", "in th", "the co"] {
        let t0 = std::time::Instant::now();
        for _ in 0..100 {
            let (before, prefix) = query(&w(line), line.len()).unwrap();
            std::hint::black_box(e.complete(1, &before, &prefix));
        }
        println!("{line}: {:?}", t0.elapsed() / 100);
    }
}
