# Translate RE:Notepad

[Back to the README](../README.md)

Corrections are welcome, also for one word. Open an [issue](https://github.com/nikkoxgonzales/RENotepad/issues) with the old text and the better text, or change the file and send a pull request.

## Which file to edit

Each language has one file in `src/i18n/`. It holds all texts of the app, of Setup and of the uninstaller.

| Language | File | README |
|---|---|---|
| English | `en.rs` | [README.md](../README.md) |
| 简体中文 | `zh_cn.rs` | [README.zh-CN.md](../README.zh-CN.md) |
| 日本語 | `ja.rs` | [README.ja.md](../README.ja.md) |
| Deutsch | `de.rs` | [README.de.md](../README.de.md) |
| Español | `es.rs` | [README.es.md](../README.es.md) |
| Português (Brasil) | `pt_br.rs` | [README.pt-BR.md](../README.pt-BR.md) |
| العربية | `ar.rs` | [README.ar.md](../README.ar.md) |

A line has a name and a text:

```rust
    file_open: "Öffn&en...\tStrg+O",
```

Change only the text between the quotes. Keep the name. `en.rs` has the same names with the English texts. Comments in `mod.rs` explain some of them.

## Rules for the words

- Use the words of Windows 11 and of its Notepad in your language.
- Use a polite and neutral tone.
- Keep a text short. Menus, buttons and the status bar have little space.
- Use one word for one thing in all texts.
- Do not translate `RE:Notepad`, `RENotepad`, `Markdown` or the names of file formats.

## Rules for the signs

- **`{n}`, `{name}` and other names in braces:** the app puts a value there. Keep each one. You can move it in the sentence.
- **`&`:** the letter after it is the access key. The user presses it to choose the item.
  - Use a letter from A to Z or a digit.
  - Use each letter only once in a menu or dialog.
  - In Chinese, Japanese and Arabic, put it at the end: `保存(&S)`.
- **`\t`:** the shortcut comes after it. Do not change the shortcut itself. Write the key names as Windows shows them in your language, for example `Strg` for `Ctrl`. The `key_...` texts at the end of the file have the same names.
- **`...`:** keep it at the end of a menu text when the English text has it.
- **`|`:** it separates the items of a list. Keep the number and the order of the items.
- **`\n`:** it starts a new line. In a `tip_...` text, the first line is the name and the second line is the sentence.
- **`\"` and `\\`:** write a quote and a backslash in this way.
- **A space at the start or the end:** the app joins this text to another one. Keep the space if your language needs it. Names with `_prefix`, `_mid` or `_suffix` are such parts.

## How to check it

[BUILDING.md](BUILDING.md) tells you what to install. Then do these steps:

1. Run `cargo test --locked`. The tests find an empty text, a missing `{n}`, a double access key and a wrong shortcut. They find a text that is still in English. They also measure if the texts fit in the dialogs.
2. If a word is the same in English and in your language, add its name to `same_as_english` in `src/i18n/mod.rs`.
3. Run `cargo run` and choose the language in *Settings › Language*.
4. Look at the menus, the tooltips, Find, Replace and the status bar. Open an image and a PDF to see their ribbons.
5. Close the app. Run `cargo run -- /Setup` to see Setup in the same language. Click **Cancel**. Setup changes nothing before you click **Install**.

If you have no build tools, send the text change only. The tests run on the pull request.

## Add a language

1. Copy `en.rs` to a new file, translate it, and give the constant at the top a new name.
2. In `src/i18n/mod.rs`, add the language to `LangPref`, `CHOICES`, `Lang`, `ALL`, `resolve_lang_from_langid` and `strings_for`. Use a new number in `LangPref`, because the settings of each user keep the old numbers.
3. In `src/app/mod.rs`, add a free menu number to `IDM_LANG`.
4. If Segoe UI does not have the letters of your language, add a font in `src/theme.rs`, as for Japanese.
5. Add a README, and add the language to the language line of each README.
