<div align="center">

<h1><img src="docs/banner.jpg" width="100%" alt="RE:Notepad: a small, fast Notepad for Windows"></h1>

**A small, fast Notepad for Windows 10 and 11, for the files you open every day.**

**English** · [简体中文](README.zh-CN.md) · [日本語](README.ja.md) · [Deutsch](README.de.md) · [Español](README.es.md) · [Português (Brasil)](README.pt-BR.md) · [العربية](README.ar.md)

[![Latest release](https://img.shields.io/github/v/release/nikkoxgonzales/RENotepad?style=flat&label=release)](https://github.com/nikkoxgonzales/RENotepad/releases/latest)
[![Total downloads](https://img.shields.io/github/downloads/nikkoxgonzales/RENotepad/total?style=flat&label=downloads)](https://github.com/nikkoxgonzales/RENotepad/releases)
[![CI build on main](https://img.shields.io/github/actions/workflow/status/nikkoxgonzales/RENotepad/ci.yml?branch=main&style=flat&label=CI)](https://github.com/nikkoxgonzales/RENotepad/actions/workflows/ci.yml?query=branch%3Amain)
[![License: MIT](https://img.shields.io/github/license/nikkoxgonzales/RENotepad?style=flat&label=license)](LICENSE)
[![Windows 10 | 11](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?style=flat)](#download)
[![Made with Rust](https://img.shields.io/badge/made%20with-Rust-B7410E?style=flat)](#build-from-source)

**6 MB** · one file · **no AI** · **no account** · **no telemetry**

[**Download**](https://github.com/nikkoxgonzales/RENotepad/releases/latest) ·
[Features](#features) ·
[Viewers](#viewers) ·
[Shortcuts](#keyboard-shortcuts) ·
[Performance](#performance) ·
[Build from source](#build-from-source) ·
[Changelog](CHANGELOG.md)

</div>

## Quick install

Paste this into PowerShell. It installs RE:Notepad or updates it, and it needs no admin rights:

```powershell
irm https://raw.githubusercontent.com/nikkoxgonzales/RENotepad/main/install.ps1 | iex
```

Or get the installer or the portable zip from the [latest release](https://github.com/nikkoxgonzales/RENotepad/releases/latest). See [Download](#download) for the choices and for Command Prompt.

![RE:Notepad in dark mode: a folder pane at the left, four tabs, and a Python file with syntax colors and line numbers](docs/screenshots/dark.png)

## Highlights

**Split view.** Up to 4 panes in 5 layouts. Each pane has a header with its file name and a close button. Drag a file or a tab into the pane where you want it.

![Split view with three panes: a Python file at the left, a TOML file and an SQL file at the right, each with its own header](docs/screenshots/split-view.png)

**Markdown, side by side.** Write at the left and see the page at the right. It works offline.

![Markdown live preview: the source text at the left, the formatted page with a table, a task list and a tip at the right](docs/screenshots/markdown-live.png)

**Every command, by name.** Press `Ctrl+Shift+P` and type `>`. Without the `>`, the same box finds files.

![Command search with "split" typed: a list of menu commands with their menu and shortcut](docs/screenshots/command-search.png)

**An image editor.** Draw, crop, resize and add text, shapes and layers, then save as PNG, JPEG or BMP.

![Image editor: a ribbon with tools, shapes and colors, a drawing of a garden with a red arrow and circle, and the Layers panel](docs/screenshots/image-editor.png)

**PDF pages you can mark.** Highlight, draw, add text, shapes or a signature, and save it into the PDF.

![PDF viewer: a ribbon with annotation tools, one highlighted sentence and one part circled in red](docs/screenshots/viewer-pdf.png)

<a id="overview"></a>

## How it compares

| | RE:Notepad | Windows 10 Notepad | Windows 11 Notepad |
|---|:---:|:---:|:---:|
| Encodings, line endings, `.LOG` | ✓ | ✓ | ✓ |
| Tabs | ✓ | | ✓ |
| Dark mode | ✓ (default) | | ✓ |
| Restore the last session | ✓ (opt-in) | | ✓ |
| Spell check | | | ✓ |
| Markdown | Live preview | | Formatting toolbar |
| Split view | ✓ (up to 4 panes) | | |
| Syntax colors | ✓ | | |
| Folder pane and Quick open | ✓ | | |
| PDF, spreadsheet, Word and ZIP viewers | ✓ | | |
| Image viewer and editor | ✓ | | |
| Vim and Helix keys | ✓ (opt-in) | | |
| Languages of the interface | English, 简体中文, 日本語, Deutsch, Español, Português (Brasil), العربية | Many | Many |
| AI writing tools | None | | ✓ ([with an account](https://support.microsoft.com/en-us/windows/enhance-your-writing-with-ai-in-notepad-4088b954-c97b-46dc-813f-959be01746d5)) |
| Updates | In the app, or by hand | Windows | Microsoft Store |
| Size | One exe, about 6 MB | Part of Windows | Store app |

Windows 11 Notepad changes often. This table shows what we know of it in December 2026.

## Features

The full list, with every setting and file type, is in [docs/FEATURES.md](docs/FEATURES.md).

**Editing**
- Undo and redo in many steps, find and replace, bookmarks, and line tools (sort, remove duplicates, trim).
- Find marks every match, and searches with regular expressions.
- Syntax colors for more than 20 config and code languages, in dark and light.
- Tab width of 2, 4 or 8, indentation with spaces or tabs, and [`.editorconfig`](docs/FEATURES.md#editorconfig) support.
- Show whitespace, trim it on save, and format JSON.
- Auto-complete: the rest of a word shows in gray while you type, and `Tab` takes it. No AI, no network, and nothing that you type is saved for it.
- Typed arrows such as `->` and `=>` show as real arrows. The text does not change.
- Optional Vim or Helix keys.

**Windows and tabs**
- Tabs with a list of all open tabs, and a right-click menu to close one, several or all of them. `Ctrl+Shift+T` brings back a closed tab, with its unsaved text.
- Light mode, Mica or Acrylic backdrop, and window opacity.
- Optional session restore with autosave, which keeps unsaved text when you close the window, and optional smooth scrolling.

<a id="folder-pane--quick-open"></a>

**Files**
- A folder pane with a filter, and Quick open for any file in the folder.
- ANSI, UTF-8 and UTF-16, detected as Windows 10 Notepad does it. Mixed line endings stay as they are.
- A question before Save writes over a file that another program changed.
- *Follow tail* for log files, and printing for text, images and PDFs.

| Light mode | Folder pane with a filter |
|---|---|
| ![The same Python file in light mode](docs/screenshots/light.png) | ![Folder pane: "harvest" typed in the filter box lists four matching files, beside a Markdown preview](docs/screenshots/folder-pane.png) |
| **Syntax colors** | **Show whitespace** |
| ![A Rust file with syntax colors](docs/screenshots/code-colors.png) | ![A shell script with a dot for each space and an arrow for each tab. The status bar shows "Spaces: 2 *", set by .editorconfig](docs/screenshots/whitespace.png) |

### Markdown preview

Press `Ctrl+Shift+M` to see a `.md` file as a page, or `Ctrl+Alt+M` to write and see it side by side. The page looks as it does on GitHub: tables, task lists, alerts, footnotes, emoji codes, front matter and colored code. Local images show. Images from the web show their alt text, because the preview never uses the network. [More about the preview](docs/FEATURES.md#markdown-preview)

<a id="document--media-preview"></a>
<a id="viewer-showcase"></a>

## Viewers

No browser engine and no extra downloads: the viewers use parts of Windows and small Rust libraries.

| Format | What you can do |
|---|---|
| **PDF** | View, print, and add text, drawings, highlights, shapes, images and signatures |
| **Images**: PNG, JPEG, BMP, GIF, WebP, ICO, TIFF and more | View and edit. Save writes PNG, JPEG and BMP. Other types save as a new PNG |
| **SVG** | View the picture, edit the code |
| **CSV, TSV** | View as a table, edit as text |
| **Spreadsheets**: XLSX, XLSM, XLS, XLSB, ODS | View each sheet, sort, filter, copy rows |
| **Word**: DOCX | View |
| **RTF** | View, edit the code |
| **ZIP** | See the list of files inside |

A viewer never writes over a file that it can only show. Other binary files, and files over 10 MB, first show a card that asks how to open them. [How the viewers work](docs/FEATURES.md#viewers)

| Spreadsheet | CSV |
|---|---|
| ![Spreadsheet viewer: a planting plan with sheet tabs at the bottom](docs/screenshots/viewer-xlsx.png) | ![CSV file shown as a table, with numbers at the right of each column](docs/screenshots/viewer-csv.png) |
| **Word** | **ZIP** |
| ![Word viewer: a report with headings, a table between two paragraphs and a footnote with its mark in the text](docs/screenshots/viewer-docx.png) | ![ZIP viewer: the files in the archive with size, packed size, ratio and date](docs/screenshots/viewer-zip.png) |

![SVG viewer: a drawing of a plant in a pot, with the View code button in the menu bar](docs/screenshots/viewer-svg.png)

## Keyboard shortcuts

| Shortcut | Action |
|---|---|
| `Ctrl+N` or `Ctrl+T`, `Ctrl+W` | New tab, close tab |
| `Ctrl+Shift+T` | Reopen the closed tab |
| `Ctrl+Tab`, `Ctrl+Shift+Tab` | Next tab, previous tab |
| `Ctrl+Shift+P` | Quick open. Type `>` to search the commands |
| `Ctrl+Shift+O` | Jump to a heading (Markdown and Org) |
| `Ctrl+F`, `Ctrl+H`, `Ctrl+G` | Find, Replace, Go to |
| `Ctrl+Backspace`, `Ctrl+Delete` | Delete to the previous word, to the next word |
| `Alt+Up`, `Alt+Down` | Move the line or the selected lines up or down |
| `Ctrl+D` | Duplicate the line |
| `Shift+Alt+F` | Format JSON |
| `Ctrl+F2`, `F2` | Set a bookmark, go to the next one |
| `Ctrl+Shift+M`, `Ctrl+Alt+M` | Markdown preview, live preview |
| `Ctrl+Alt+S` | Split view |
| `Ctrl+B` | Folder pane |
| `Ctrl+Plus`, `Ctrl+Minus`, `Ctrl+0` | Zoom in, out, 100% |

[All shortcuts](docs/FEATURES.md#keyboard-shortcuts), also for PDF, Org-mode and the folder pane.

## Download

Each [release](https://github.com/nikkoxgonzales/RENotepad/releases/latest) has these files, for Windows 10 and 11:

| | x64 | ARM64 |
|---|---|---|
| **Installer** (recommended) | `RENotepad-x.y.z-setup.exe` | `RENotepad-x.y.z-arm64-setup.exe` |
| **Portable** | `RENotepad-x.y.z-portable.zip` | `RENotepad-x.y.z-arm64-portable.zip` |

- **Installer:** installs for you alone, with no admin rights, or for all users. It adds a Start menu entry, *Open with* and *Default apps* for text files, and an uninstaller. Options: a desktop shortcut, *Edit with RENotepad* in the file menu, and the pinned files of Notepad.
- **Portable:** unzip it anywhere and run `RENotepad.exe`. The settings are in the registry, at `HKCU\Software\RENotepad`.

The files have no code signature, so Windows SmartScreen can warn at the first start: *More info › Run anyway*. To check a download, compare it with `SHA256SUMS.txt` or run `gh attestation verify <file> -R nikkoxgonzales/RENotepad`.

<details>
<summary>Install from Command Prompt, and what the install script does</summary>

```cmd
curl -fsSL https://raw.githubusercontent.com/nikkoxgonzales/RENotepad/main/install.cmd -o "%TEMP%\renotepad-install.cmd" && "%TEMP%\renotepad-install.cmd" && del "%TEMP%\renotepad-install.cmd"
```

Both scripts find out if your PC is x64 or ARM64, download the latest release, check its SHA-256 checksum, and install it over an older version. They stop early if you have the latest version. They also add the install folder to your `PATH`.

</details>

## Make it your default

Windows lets only you change a default app:

- **All text files:** open *Settings › Apps › Default apps*, search for **RENotepad**, and set the file types that you want (`.txt`, `.log`, `.ini`, `.md`, `.json`, `.csv` and more). The installer has a checkbox that opens this page.
- **One file type:** right-click a file › *Open with › Choose another app* › **RENotepad** › **Always**.

*Settings › File associations* in the app shows which types are set, and adds your own. *Edit with RENotepad* is an option of the installer for all files. In Windows 11 it is under *Show more options*.

## Jump list and recent files

- **Pin a file** with the pin button or *File › Pin to jump list*. A filled pin means that the file is pinned. Click it again to unpin.
- **Bring over Notepad's pins** in the installer, or later with *Settings › Import pinned files from Notepad*. Notepad's own list does not change. Files that are gone are skipped and reported.
- **Recent files:** *File › Recent files* has the last 10. At the first start it takes over Notepad's recent files. Files also show under *Recent* in the taskbar jump list, if *Show recently opened items* is on in Windows.

<a id="updates-and-privacy"></a>

## Privacy

**Privacy policy:** This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it.

The only network use is the update check:

- At the start, RE:Notepad asks `github.com` for the number of the latest release (and `api.github.com` if that fails). It sends only the app name and version.
- If there is a newer version, a small dot shows on the settings gear. Nothing is downloaded until you click **Update now**.
- To turn the check off, clear *Settings › Check for updates at startup*.

[How an update works](docs/FEATURES.md#updates)

<a id="startup-performance"></a>
<a id="historical-end-to-end-timings"></a>
<a id="viewer-benchmarks"></a>

## Performance

Time to a ready window, measured with v0.19.0 on an Intel Core i5-13500HX with Windows 11 (median of 9 runs):

| Start | Time |
|---|---:|
| Empty window | 86.0 ms |
| 4 KB text file | 85.1 ms |
| 5 MB text file | 156.6 ms |

The numbers for the viewers, typing and memory are in [docs/PERFORMANCE.md](docs/PERFORMANCE.md).

## Known limits

- No spell check and no formatting toolbar.
- In split view, only the active pane shows syntax colors and line numbers.
- The SVG viewer does not draw text.
- A PDF that needs a password opens, but cannot be saved with changes. Text that you add to a PDF can use English and Western European letters only. Saving an annotation breaks a digital signature.
- Screen readers do not see the buttons of the custom dialogs. The keyboard works everywhere.

[The full list](docs/FEATURES.md#known-limits)

<a id="ui-test-suite"></a>
<a id="project-layout"></a>

## Build from source

You need Rust (MSVC toolchain) and the Windows SDK.

```sh
cargo build --release     # target\release\RENotepad.exe
cargo test --locked
```

[docs/BUILDING.md](docs/BUILDING.md) covers packaging, the UI tests, the project layout and the [architecture](docs/BUILDING.md#architecture).

<a id="architecture"></a>

## About the name

"RE" stands for reverse engineered. The core follows [a written specification](docs/WIN10-NOTEPAD-SPEC.md) of how Windows 10 Notepad behaves, and all of its code is new. No Microsoft source or binary code is included. The exe is called `RENotepad` because Windows file names cannot have a colon.

## Roadmap

- **macOS** (Apple Silicon and Intel): planned.
- **Linux** (x64 and ARM64): planned.

## Credits

- [REA](https://github.com/morluto/rea), used to reverse-engineer the behavior of Windows 10 Notepad.
- [pulldown-cmark](https://github.com/pulldown-cmark/pulldown-cmark), the Markdown parser.
- [calamine](https://github.com/tafia/calamine), [lopdf](https://github.com/J-F-Liu/lopdf), [zip](https://github.com/zip-rs/zip2), [quick-xml](https://github.com/tafia/quick-xml) and [regex-lite](https://github.com/rust-lang/regex), for the viewers and the search.
- Everyone who sent an idea or a bug report. The [changelog](CHANGELOG.md) names them.
- Microsoft, for the classic Windows Notepad. RE:Notepad is an independent project, not affiliated with or endorsed by Microsoft. Windows and Notepad are trademarks of Microsoft Corporation.

## Uninstall

Uninstall RE:Notepad in *Settings › Apps*, or delete the folder of a portable copy: [how to uninstall, and what stays on your PC](docs/UNINSTALL.md).

## License

[MIT](LICENSE) © 2026 Nikko Gonzales

Auto-complete in text files is a port of the n-gram engine of [oh-my-pi](https://github.com/can1357/oh-my-pi), © 2025 Mario Zechner, © 2025-2026 Can Bölük, © 2026 Stencil Labs, Inc., under the [MIT license](src/ngram/LICENSE.txt). Its word list (`assets/words-web.bin`) comes from the [word and word pair counts of Peter Norvig](https://norvig.com/ngrams/), also under the MIT license, made from the Google Web Trillion Word Corpus. Changes: packed again, and offensive words marked.
