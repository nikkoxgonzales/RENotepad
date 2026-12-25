# Build RE:Notepad

[English](BUILDING.md) · [简体中文](BUILDING.zh-CN.md) · [Back to the README](../README.md)

## What you need

- Windows 10 or 11
- [Rust](https://rustup.rs/) with the MSVC toolchain
- The Windows SDK. Its `rc.exe` builds the icon and the version details into the exe.

## Build and test

```sh
cargo build --release          # target\release\RENotepad.exe
cargo test --locked            # unit, encoding, syntax, Markdown and invariant tests
pwsh scripts/package.ps1       # dist\: installer, portable zip, SHA256SUMS.txt
```

There is no separate installer program. `RENotepad.exe` installs itself when its file name contains `-setup`, or with `/Install`. So `scripts/package.ps1` builds the exe and copies it as the setup file, and nothing else is packed inside.

A pushed `v*` tag starts GitHub Actions, which builds and publishes the x64 and ARM64 installers, the portable zips and `SHA256SUMS.txt`.

## UI tests

The scripts in `tests/ui/` drive the real exe with window messages. They do not take the focus or the mouse, so you can work while they run. [tests/ui/README.md](../tests/ui/README.md) describes each one. These are the main ones:

```sh
pwsh tests/ui/smoke.ps1                     # find, replace, go to, dialogs, layout, tabs, settings
pwsh tests/ui/menus.ps1                     # the menu bar with the keyboard
pwsh tests/ui/syntax.ps1                    # syntax colors, by the pixels
pwsh tests/ui/editorconfig_whitespace.ps1   # .editorconfig, Show whitespace, trim on save
pwsh tests/ui/preview.ps1                   # Markdown preview
pwsh tests/ui/folderpane.ps1                # folder pane: tree, watcher, rename, delete
pwsh tests/ui/recent.ps1                    # File > Recent files
pwsh tests/ui/scrollbars.ps1                # scroll bars while the window changes size
pwsh tests/ui/repaint.ps1                   # no flicker, no needless repaint
pwsh tests/ui/update.ps1                    # update check (needs the network)
pwsh tests/ui/pins.ps1                      # import of Notepad's pins
pwsh tests/ui/installer.ps1                 # install and uninstall
```

`tests/perf/` measures speed. See [PERFORMANCE.md](PERFORMANCE.md).

`scripts/readme-shots.ps1` takes all pictures of the README again, on files that it makes up.

## Architecture

RE:Notepad is written from scratch in Rust, directly on Win32 and GDI (`windows-sys`). It has no Electron, WebView or XAML. The result is one exe of about 6 MB that needs no other DLL than those of Windows.

The core follows [WIN10-NOTEPAD-SPEC.md](WIN10-NOTEPAD-SPEC.md), a description of what `notepad.exe` of Windows 10 22H2 (10.0.19041.5856) does. The description comes from reverse engineering. The code does not: it contains no Microsoft source or binary code.

- **Encoding detection:** first the byte order mark. Then `IsTextUnicode`, with the classic guard for files under 100 bytes, which prevents the old "Bush hid the facts" mistake. Then strict UTF-8, and last ANSI.
- **Line endings:** CRLF, LF and CR stay as they are, also when a file mixes them, as in Windows 10 Notepad since 2018.
- **Classic behavior:** `.LOG`, the edge cases of Find, Replace and Go to, word wrap, zoom and print.
- **Window:** the title bar with tabs, the menu bar, the status bar and the dialogs are drawn by the app. The text is in a standard Win32 `EDIT` control, and the Markdown preview is in a RichEdit (`Msftedit.dll`).
- **PDF:** `windows.data.pdf.dll` loads only when a PDF opens, for Windows 10 22H2 and LTSC.
- **Syntax colors:** only the visible lines are read, and the result is kept until the text changes.
- **Viewers:** tables are virtual lists (`SysListView32` with `LVS_OWNERDATA`), so only the visible rows are asked for. RTF is streamed into RichEdit (`EM_STREAMIN`, `SF_RTF`). SVG is drawn by Direct2D (`ID2D1DeviceContext5::CreateSvgDocument`). An image that you add to a PDF keeps its transparency in an `/SMask`.
- **Jump list:** the import of Notepad's pins reads Explorer's undocumented AutomaticDestinationList.

## Project layout

| Path | What it holds |
|---|---|
| `src/main.rs`, `src/app/` | Start, message loop, tabs, menus, painting, files, find and replace, folder pane, split panes |
| `src/chrome.rs`, `src/status.rs`, `src/gutter.rs` | Title bar, menu bar, status bar, line numbers |
| `src/content_dialog.rs`, `src/dialogs.rs` | Windows 11 style dialogs, Find and Replace |
| `src/split.rs`, `src/pane_overlay.rs` | Split view layout, pane headers, "Open here" and "Closes this pane" |
| `src/dragdrop.rs`, `src/drag_picture.rs` | Drag and drop with the drag picture of Windows |
| `src/i18n/` | The texts of the app, one file per language ([how to translate](TRANSLATING.md)) |
| `src/markdown.rs`, `src/preview.rs`, `src/frontmatter.rs`, `src/mdhtml.rs`, `src/highlight.rs` | Markdown to RTF, and the read-only RichEdit that shows it |
| `src/org.rs`, `src/outline.rs` | Org-mode, and the outline of headings |
| `src/explorer.rs` | Folder tree, listing in the background, and the `ReadDirectoryChangesW` watcher |
| `src/quick_open.rs`, `src/commands.rs` | Quick open and Command search |
| `src/syntax.rs` | Syntax colors for config and code files |
| `src/encoding.rs`, `src/text.rs`, `src/lines.rs`, `src/json.rs`, `src/undo.rs` | Encodings, text rules, line commands, JSON, undo |
| `src/editorconfig.rs`, `src/whitespace.rs`, `src/arrows.rs`, `src/complete.rs`, `src/ngram/`, `src/bookmarks.rs`, `src/vim.rs` | `.editorconfig`, Show whitespace, Show arrows, auto-complete, bookmarks, Vim and Helix keys |
| `src/session.rs`, `src/closed_tabs.rs` | Session restore, Reopen closed tab |
| `src/pdf_view.rs`, `src/pdf_edit.rs` | PDF viewer and annotations |
| `src/image_view.rs`, `src/image_view/`, `src/image_edit.rs`, `src/ribbon.rs` | Image and SVG viewer, image editor, ribbon |
| `src/table_view.rs`, `src/docx_view.rs`, `src/gate.rs` | CSV, spreadsheet and ZIP tables, Word, and the card for binary and large files |
| `src/theme.rs`, `src/smooth_scroll.rs`, `src/print.rs`, `src/filedlg.rs`, `src/settings.rs`, `src/assoc.rs`, `src/jumplist.rs`, `src/ipc.rs` | Dark mode, scrolling, print, file dialogs, settings, file types, jump list, one window for all files |
| `src/update.rs`, `src/setup.rs` | Updater, installer and uninstaller |
| `src/invariants.rs`, `src/perf.rs` | Tests of rules on repeatable random input, and limits on memory use |
| `assets/` | App icon and file icon (SVG masters and `.ico`), emoji list, and the English words for auto-complete, with the scripts that make them |
| `scripts/` | Release packages, Scoop and Winget manifests, test files, README pictures |
| `tests/ui/`, `tests/perf/` | UI tests and speed tests |
| `docs/` | This page, the feature list, the measurements and the specification |
| `re/` | Scripts of the reverse engineering |
