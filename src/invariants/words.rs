//! Rules of auto-complete in code files. The rules of its engine for text files are
//! in src/ngram/props.rs, because the engine is private.

use super::{check, same, w};
use crate::complete::{self, Index, Lang};

/// The secret is in no line that another tab may show. The word "hunterword" is only
/// beside the name of a secret, on the line after it, or in quotes.
#[test]
fn prop_a_hint_never_shows_a_word_of_a_secret_line_of_another_tab() {
    const LINES: &[&str] = &[
        "let hungry = eat(hungry);\n", "hunting(hunting, hunting)\n", "password = hunterword(1)\n", "api_key:\n\nhunterword(hunterword)\n",
        "x = \"hunterword(\" + y\n", "token\r\nhunterword(3)\r\n", "\n", "f(a)\n",
    ];
    check(0x6000_0000, 3000, LINES, 24, 1, |c| {
        let other = Index::build(&c.units(), 0, None, &Lang::Code("rs".into()));
        let own = Index::build(&w("fn main() { }"), 0, None, &Lang::Code("rs".into()));
        for typed in ["hun", "hunt", "hunte", "x = hu"] {
            let Some(t) = complete::typed(typed) else { continue };
            for again in [false, true] {
                let hint = complete::suggest(&t, &[(&own, true), (&other, false)], 4, again);
                ensure!(!hint.as_deref().is_some_and(|h| format!("{}{h}", t.word) == "hunterword"), "{typed} offers the secret");
            }
        }
        Ok(())
    });
}

/// A hint is the rest of a word that is in the text, and typing it keeps the word.
#[test]
fn prop_a_hint_completes_a_word_of_the_text() {
    check(0x6001_0000, 3000, &["counter", "country", "count", "print", "private", " ", "(", ")", "\n", ".", "= ", "7"], 40, 1, |c| {
        let text = c.text();
        let ix = Index::build(&w(&text), 0, None, &Lang::Code("rs".into()));
        for typed in ["co", "coun", "pri", "priv"] {
            let t = complete::typed(typed).ok_or("not typed")?;
            let Some(hint) = complete::suggest(&t, &[(&ix, true)], c.n(0) % (text.len() + 1), false) else { continue };
            let word = format!("{typed}{hint}");
            ensure!(text.split(|c: char| !c.is_alphabetic() && c != '_').any(|x| x == word), "{word} is not in the text");
            let first = hint.chars().next().ok_or("empty hint")?;
            if let complete::Kept::Same(rest) = complete::next_after(Some(hint.clone()), first, 1) {
                same("typed on", &format!("{first}{rest}"), &hint)?;
            }
        }
        Ok(())
    });
}

/// A file with secrets gives no words at all, whatever is in it.
#[test]
fn prop_a_secret_file_has_no_words() {
    check(0x6002_0000, 500, &["abcdef(", "word ", "\n", "-----BEGIN KEY-----", "x"], 20, 0, |c| {
        for name in ["C:\\p\\.env", ".env.local", "id_rsa", "server.pem", "my-Passwords.txt"] {
            ensure!(matches!(complete::lang(Some(name)), Lang::Secret), "{name} is read");
        }
        let lang = if c.text().contains("-----BEGIN ") { Lang::Code("rs".into()) } else { Lang::Secret };
        let ix = Index::build(&c.units(), 0, None, &lang);
        let t = complete::typed("abc").ok_or("not typed")?;
        same("hint", &complete::suggest(&t, &[(&ix, true)], 0, true), &None)
    });
}
