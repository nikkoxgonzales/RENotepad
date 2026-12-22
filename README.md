<div align="center">

<img src="docs/icon.png" width="96" alt="RE:Notepad icon">

# RE:Notepad

**English** · [简体中文](README.zh-CN.md)

**An improved, fast, native Win32 Notepad for Windows 10 and 11, built in Rust on Windows 10 Notepad's reverse-engineered foundation, wearing Windows 11's interface and expanded with modern developer and document tools.**
Dark mode by default. Single standalone executable (~2.5 MB). No Copilot, no Bing, no sign-in, no telemetry.

[**Download**](https://github.com/nikkoxgonzales/RENotepad/releases/latest) ·
[Features](#features) ·
[Architecture](#architecture) ·
[Install](#quick-install) ·
[Performance](#performance) ·
[Build from source](#build-from-source) ·
[Changelog](CHANGELOG.md)

![RE:Notepad in dark mode](docs/screenshots/dark.png)

</div>

## Quick install

Currently available for **Windows 10 / 11 (x64 & ARM64)**. **macOS** and **Linux** support are on the roadmap (coming soon).

Installs RE:Notepad or updates an existing installation in place (no admin required, auto-detects x64/ARM64, verifies SHA-256 checksums, and skips if already up to date).

**PowerShell (`pwsh` or Windows PowerShell):**

```powershell
irm https://raw.githubusercontent.com/nikkoxgonzales/RENotepad/main/install.ps1 | iex
```

**Command Prompt (`cmd`):**

```cmd
curl -fsSL https://raw.githubusercontent.com/nikkoxgonzales/RENotepad/main/install.cmd -o "%TEMP%\renotepad-install.cmd" && "%TEMP%\renotepad-install.cmd" && del "%TEMP%\renotepad-install.cmd"
```

## Overview

| Capability | Windows 10 Notepad | Windows 11 Notepad | RE:Notepad |
|---|:---:|:---:|:---:|
| Classic Notepad behavior (encodings, `.LOG`, line endings) | ✓ | Partial | ✓ |
| Tabs & tab list dropdown (`⌄`) | | ✓ | ✓ |
| Dark mode, Mica/Acrylic backdrop & window opacity | | ✓ | ✓ (Dark default) |
| Windows 11 native chrome | | ✓ | ✓ |
| Multi-pane split view (5 layouts) & live Markdown preview | | | ✓ (up to 4 panes) |
| Optional smooth scrolling & opt-in Vim modal editing | | | ✓ (opt-in) |
| Syntax highlighting & native Org-mode (`.org`) | | | ✓ (config, code & Org) |
| Markdown support | | Formatting toolbar | Editable live split & preview |
| Native viewers (PDF, CSV/Excel, DOCX, RTF, Image/SVG, ZIP) | | | ✓ |
| Folder pane & Quick Open | | | ✓ (optional) |
| Optional autosave & session restore | | ✓ | ✓ (opt-in) |
| One-click in-app updater (SHA-256 verified) | | Store | ✓ |
| UI localization (English, Simplified Chinese) | ✓ | ✓ | ✓ (`en`, `zh-CN`) |
| Copilot, Bing search, sign-in, telemetry | | ✓ | None |
| Footprint | Built-in | Store app | Single exe (~2.5 MB) |

RE:Notepad goes beyond a reverse-engineered clone: it pairs the predictable file handling and instant startup of classic Windows 10 Notepad with a native Windows 11 interface (including optional Mica/Acrylic backdrops and window opacity), flexible 5-layout split view, editable side-by-side Markdown live preview, optional smooth scrolling, opt-in Vim modal editing, native Org-mode (`.org`) support, syntax highlighting, a folder pane and Quick Open, optional autosave and session restore, single-instance Explorer tab opening, Simplified Chinese (`zh-CN`) localization, a durable one-click in-app updater, and built-in native viewers for everyday documents, tables, images, and archives.

## Features

- **Native Windows 11 UI, Backdrop & Opacity:** Custom-drawn Win32/GDI title bar with tabs, flat File / Edit / View menu bar, settings gear, status bar, 16 px editor margins, auto-hiding scrollbars, and Windows 11-style dialogs with system accent buttons. Dark mode is enabled by default with one-click switching to light mode. Every toolbar button, File, Edit and View included, shows a tooltip with its name and a short description, and *Settings › Toolbar buttons* hides the Pin, Line numbers and Split view buttons one by one (all shown by default; their menu commands stay). Optional Windows 11 **Mica** and **Acrylic** backdrops (*Settings › Backdrop*, default *None (Classic)*) and window opacity from 100% down to 70% (*Settings › Opacity*, default *100% (Off)*) let DWM materials show cleanly through chrome surfaces while keeping text crisp.
- **Tabs, Tab List & Single-Instance Explorer Opening:** Unsaved tabs display a modified indicator dot; opening an already-open file switches directly to its tab. A tab list dropdown (`⌄`) next to the `+` new-tab button lets you jump quickly between open tabs. Opening files from Windows Explorer or the command line opens them as tabs in an existing RE:Notepad window by default (toggleable under *Settings › Open files in existing window*).
- **Flexible 5-Layout Split View & Editable Markdown Live Preview:** Arrange up to 4 panes in `Columns`, `Rows`, `Grid (2×2)`, `BSP`, or `Main + Stack` layouts from the toolbar `Columns2` quick menu, *View › Split view*, or the Folder Pane's *Display in split view* context submenu (with draggable vertical/horizontal splitters). Each pane has a header with its file name and a close button that turns the pane red before you click; the file stays open in its tab. Drag a file or a tab into a pane: the pane under the pointer shows "Open here". Use *View › Markdown live preview split* (`Ctrl+Alt+M`) to edit Markdown on the left while the formatted RichEdit preview updates live on the right, keeps its place as you type and follows the caret.
- **Optional Smooth Scrolling & Opt-In Vim Modal Editing:** Both are off by default to preserve classic Notepad behavior. Enable *Settings › Smooth scrolling* for cubic ease-out mouse-wheel scrolling across editor and preview panes, one step per display frame (small touchpad movements scroll in proportion with it on or off), or enable *Settings › Modal editing (Vim)* for `NORMAL` / `INSERT` / `VISUAL` modes, core motions, operators, Undo/Redo integration, and a status bar mode indicator.
- **Native Org-Mode (`.org`) Support:** Built-in syntax highlighting, lossless outlining shortcuts (`Ctrl+Enter` / `Shift+Right` to cycle `TODO`/`DONE`, `Alt+Left`/`Alt+Right` to promote/demote headings, `Alt+Up`/`Alt+Down` to move lines), and rendered RichEdit preview.
- **Optional Autosave & Session Restore:** Off by default for classic stateless behavior; enable *Settings › Autosave and restore session* to periodically persist unsaved drafts and restore open tabs on the next launch.
- **Durable One-Click In-App Updater:** Checks for new releases without hitting GitHub's 60 req/hr REST API rate limit by resolving the `releases/latest` redirect first (with automatic `api.github.com` fallback). Clicking **Update now** prompts to save any modified tabs first, auto-detects portable, per-user installer, or all-users installer mode, downloads the matching x64/ARM64 package from the official repository, verifies `SHA256SUMS.txt`, applies the update cleanly (with `.bak` rollback on portable installs), and falls back to opening the GitHub Releases page in your browser if anything fails.
- **Localization (`en` & `zh-CN`):** Full English and Simplified Chinese (`zh-CN`) UI across menus, dialogs, status bar, and prompts. Follows your Windows display language automatically by default (*Settings › Language › Auto (System)*), or switch manually between *English* and *简体中文 (Chinese)*.
- **File operations:** New tab, New window, Open, Open folder, Quick Open (`Ctrl+Shift+P`), Recent files, Save, Save as (with encoding picker), Save all, Page setup, Print (built-in printer dialog for text, images/SVG, and PDFs with page ranges), Close tab, Reopen closed tab (`Ctrl+Shift+T`), and Close window.
- **Editing:** Multi-step Undo/Redo (`Ctrl+Z` / `Ctrl+Y`), Find, Find next/previous, Replace, Go to line, Time/Date (`F5`), Duplicate line (`Ctrl+D`), Format JSON (`Shift+Alt+F`), bracket pair highlighting (`()`, `[]`, `{}`), and indentation-aware `Tab` / `Shift+Tab` (on a selection of lines, one undo step). *Settings › Tab width* draws tabs 2, 4 or 8 columns wide (default 8, as classic Notepad) in the editor, the status bar column and printing.
- **.editorconfig:** When a file opens (and when it reloads), RE:Notepad reads the `.editorconfig` files from its folder up to the drive root, or up to the first one with `root = true`. It applies `indent_style` and `indent_size` / `tab_width` to the tab's indentation, `end_of_line` to a file that has no line break yet, `charset` to a new or empty file, and `trim_trailing_whitespace` and `insert_final_newline` at save. Your choice in the status bar indent menu wins over the file. The indent label shows `*` (for example `Spaces: 2 *`) when `.editorconfig` set it. Unknown keys are ignored, and a broken file never stops an open.
- **Show whitespace:** *View › Show whitespace* draws a faint arrow for each tab and a faint dot for each space, in every editor and split pane, at any zoom and in both themes. The text, copy and save do not change.
- **Trim trailing whitespace on save:** *Settings › Trim trailing whitespace on save* removes spaces and tabs at line ends when you save, as one undo step, and keeps the caret on its line. In Markdown files, a line that ends in two spaces (a hard line break) stays as it is. CSV, TSV and RTF files are never trimmed. A file's `.editorconfig` `trim_trailing_whitespace` wins over the setting.
- **Automatic JSON formatting:** Minified `.json` files open pretty-printed with two-space indentation without marking the tab modified (toggleable under *Settings › Format minified JSON files on open*). `.jsonl` files remain line-delimited.
- **Syntax highlighting:** GitHub-inspired dark and light palettes for configuration, markup, and programming languages (toggleable under *View › Syntax colors*):
  - **Config & markup:** JSON (`.json`, `.jsonc`, `.json5`, `.jsonl`, `.ndjson`, `.geojson`, `.har`, `.webmanifest`, `.babelrc`, `.eslintrc`, `.jshintrc`, `.swcrc`), `.env` (`.env`, `.env.local`, `prod.env`…), INI (`.ini`, `.cfg`, `.conf`, `.inf`, `.editorconfig`, `.gitconfig`, `.npmrc`), TOML (`.toml`, `Cargo.lock`), Java `.properties`, YAML (`.yml`, `.yaml`), and XML / HTML (`.xml`, `.html`, `.htm`, `.csproj`, `.svg`, `.xaml`, `.config`, `.manifest`).
  - **Programming languages:** Python (`.py`, `.pyw`, `.pyi`), Rust (`.rs`), JavaScript & TypeScript (`.js`, `.mjs`, `.cjs`, `.jsx`, `.ts`, `.mts`, `.cts`, `.tsx`), C / C++ / C# / Java / Go (`.c`, `.h`, `.cpp`, `.cc`, `.cxx`, `.hpp`, `.hh`, `.cs`, `.java`, `.go`), Shell & PowerShell (`.sh`, `.bash`, `.zsh`, `.ps1`, `.psm1`, `.psd1`), SQL (`.sql`), and CSS / SCSS (`.css`, `.scss`).

  Only visible lines are lexed and spans are cached per document revision (zero heap allocations on cache hits), keeping scrolling and repaints responsive on multi-megabyte files. Code blocks in Markdown preview use the same palette.
- **External changes & log tailing:** Open files detect external disk modifications on window activation and prompt to reload or keep local edits. *View › Follow tail* polls and streams appended log lines every 500 ms.
- **Status bar:** Displays cursor line/column, character count (with selection counts), the tab's indentation (`Spaces: 4` / `Tab: 8`), zoom level, line-ending format, and text encoding. Click the indentation to indent with spaces or tabs, pick the tab width, or convert the file's indentation to spaces or tabs.
- **Encodings & line endings:** Full support for ANSI, UTF-8, UTF-8 with BOM, and UTF-16 LE/BE using Windows 10 Notepad's detection rules. Windows (CRLF), Unix (LF), and classic Mac (CR) line endings are preserved verbatim, including mixed endings within a single file.
- **`.LOG` journaling:** Files beginning with `.LOG` automatically append a timestamp on open.
- **Command line:** `RENotepad [/A|/W] [file]`, `RENotepad /P file` (print to default printer), or `RENotepad C:\path\to\folder` (open directly in the folder pane).

### Markdown preview

A *Preview* button appears in the menu bar for `.md` files (`Ctrl+Shift+M`), rendering the current buffer (including unsaved edits) as read-only formatted output. Press *Edit* or `Esc` to return to the editor, or open *View › Markdown live preview split* (`Ctrl+Alt+M`) to edit and preview side by side in real time.

| Source | Preview |
|---|---|
| ![Markdown source](docs/screenshots/markdown-source.png) | ![Markdown preview](docs/screenshots/markdown-preview.png) |

- GitHub-style rendering in dark and light themes: headings, lists, task lists, blockquotes, tables, syntax-colored fenced code blocks (with accurate CJK and wide-character width handling), alerts (`> [!NOTE]`), footnotes, `:emoji:` shortcodes, and autolinks.
- YAML front matter renders as a structured table.
- Supports safe GitHub HTML elements including `<p align="center">`, `<img>`, collapsible `<details>`, `<kbd>`, `<sub>`, and `<sup>`.
- External links open in the default browser; relative `.md` links open in a new tab.
- Offline by design: local images render from disk, while remote image URLs display alt text without making network requests.

### Document & Media Preview

RE:Notepad opens common documents, tables, images, and archives directly in native read-only viewers, with zero Electron, WebView2, or external PDF runtime bloat, while preserving instant raw-source toggling where applicable.

| Format | Mode | Raw Toggle | Native Engine |
|---|---|---|---|
| **Markdown** (`.md`) | Editable + Read-Only / Live Split Preview | Preview ↔ Edit (`Ctrl+Shift+M`) / Live Split (`Ctrl+Alt+M`) | `pulldown-cmark` → RichEdit |
| **PDF** (`.pdf`) | View, Annotate & Print | Text, Draw, Highlight, Image/Signature, Erase, Save | Dynamic `windows.data.pdf.dll` + Direct2D COM + pure-Rust `lopdf` |
| **CSV / TSV** (`.csv`, `.tsv`) | Read-Only Table + Editable Raw | Table ↔ Raw text | Virtual `SysListView32` (`LVS_OWNERDATA`) |
| **RTF** (`.rtf`) | Read-Only Preview + Editable Raw | Preview ↔ Raw text | Native RichEdit (`EM_STREAMIN` / `SF_RTF`) |
| **Images** (`.png`, `.jpg`, `.bmp`, `.gif`, `.webp`, `.ico`, `.tif`) | Read-Only Viewer | View image ↔ View hex | Windows Imaging Component (WIC) |
| **SVG** (`.svg`, `.svgz`) | Read-Only Vector + Editable XML | View image ↔ View code | Direct2D (`ID2D1DeviceContext5::CreateSvgDocument`) |
| **Spreadsheets** (`.xlsx`, `.xls`, `.xlsb`, `.ods`) | Read-Only Multi-Sheet Table | - | Pure-Rust `calamine` → virtual `SysListView32` + sheet bar |
| **Word** (`.docx`) | Read-Only Formatted Preview | - | Pure-Rust `docx-lite` → RichEdit |
| **ZIP Archives** (`.zip`) | Read-Only Entry Listing | - | Pure-Rust `zip` → virtual `SysListView32` |

- **PDF viewer & editor:** Smooth vertical page scrolling, crisp Direct2D vector zoom (>400% via viewport-clipped rendering) with cursor-anchored `Ctrl+Wheel` zoom, subtle page drop shadow, Fit width (`Ctrl+0` / `W`) and Fit page (`F` / `P`), password prompt for encrypted PDFs, and native annotations (Text, Draw, Highlight, Erase, and transparent PNG/image signature upload with drag/corner-resize and `/SMask` alpha persistence). `windows.data.pdf.dll` is loaded dynamically at runtime with zero static PE import so RE:Notepad launches cleanly on Windows 10 22H2 and LTSC editions.
- **Virtual table viewer:** Auto-detects delimiters (`,`, `;`, tab), right-aligns numeric columns, supports click-to-sort headers, `Ctrl+F` live row filtering, `Ctrl+C` row copy, lazy multi-sheet loading, and a compact themed bottom sheet-switcher bar with overflow scrolling.
- **Binary & large file gate:** Unrecognized binary files and multi-megabyte text files open with a non-blocking confirmation card offering read-only text or instant hex preview.

#### Viewer showcase

| Multi-sheet spreadsheet (`.xlsx`) | ZIP archive listing (`.zip`) |
|---|---|
| ![Spreadsheet viewer](docs/screenshots/viewer-xlsx.png) | ![ZIP archive viewer](docs/screenshots/viewer-zip.png) |

| Native PDF viewer (`.pdf`) | Word document preview (`.docx`) |
|---|---|
| ![PDF viewer](docs/screenshots/viewer-pdf.png) | ![DOCX viewer](docs/screenshots/viewer-docx.png) |

| Direct2D SVG viewer (`.svg`) | Markdown preview (`.md`) |
|---|---|
| ![SVG viewer](docs/screenshots/viewer-svg.png) | ![Markdown preview](docs/screenshots/markdown-preview.png) |

### Folder pane & Quick Open

An optional left-hand directory tree (`Ctrl+B` to toggle, `Ctrl+Shift+E` to focus, *File › Open folder*, or *View › Folder pane*) paired with a fuzzy file switcher (`Ctrl+Shift+P`). Type `>` in the switcher (or pick *View › Command search*) to search every menu command by name: each row shows its menu path and shortcut, greyed commands stay greyed, and Enter runs it.

![Folder pane alongside a Markdown file](docs/screenshots/folder-pane.png)

- **Custom 28 px sidebar header:** Shows the active root folder name with quick-action buttons for *New file*, *New folder*, *Collapse all*, and the folder menu.
- **Single-click navigation:** Single-click (or press `Enter`) to open files in a tab and expand or collapse folders; the active file is highlighted in bold and tracks tab switches.
- **Prompt-first creation:** *New file* and *New folder* prompt with live filename validation before touching disk, opening newly created files immediately.
- Automatically follows the folder of opened files unless a root directory was explicitly pinned via *File › Open folder*, command line, or *Set as root*.
- Lazy-loaded subdirectories with live filesystem watching (`ReadDirectoryChangesW`). Hidden items remain hidden unless enabled via *Show hidden items*.
- Context menu actions: Open in new window, Reveal in File Explorer, Copy path, New file, New folder, Rename (`F2`), and Delete to Recycle Bin (`Del`). Open tabs update automatically on rename and stay open as modified if deleted on disk.
- Supports drag-and-drop onto the editor or a split pane with the Windows drag picture (a drag to File Explorer copies the file), resizable splitter, and persistent pane state across sessions.

### Keyboard shortcuts

| Shortcut | Action |
|---|---|
| `Ctrl+N`, `Ctrl+T` | New tab |
| `Ctrl+Shift+N` | New window |
| `Ctrl+W`, `Ctrl+F4`, middle-click tab | Close tab |
| `Ctrl+Shift+T` | Reopen closed tab (the last 10 of this window) |
| `Ctrl+Shift+W` | Close window |
| `Ctrl+Tab` / `Ctrl+Shift+Tab`, `Ctrl+PgDn` / `Ctrl+PgUp` | Next / previous tab |
| `Ctrl+O`, `Ctrl+S`, `Ctrl+Shift+S`, `Ctrl+P` | Open, Save, Save as, Print |
| `Ctrl+Shift+P` | Quick Open file in active folder; type `>` to search the menu commands |
| `Ctrl+F`, `Ctrl+H`, `Ctrl+G` | Find, Replace, Go to |
| `F3` / `Shift+F3` | Find next / previous |
| `F5` | Insert time and date |
| `Ctrl+D` | Duplicate line |
| `Shift+Alt+F` | Format JSON |
| `Ctrl++` / `Ctrl+-` / `Ctrl+0`, `Ctrl+Wheel` | Zoom in / out / reset |
| `Ctrl+Shift+M` | Toggle Markdown preview |
| `Ctrl+Alt+M` | Toggle Markdown live preview split |
| `Ctrl+Alt+S` | Toggle split view (side by side) |
| `Ctrl+B`, `Ctrl+Shift+E` | Toggle / focus folder pane |
| `F2`, `Del`, `F5` (folder pane) | Rename, Delete, Refresh |

| Light mode | Windows 11 dialogs |
|---|---|
| ![Light mode](docs/screenshots/light.png) | ![Save prompt](docs/screenshots/save-prompt.png) |

## Architecture

RE:Notepad is a clean-room Rust implementation built directly on Win32 and GDI (`windows-sys`) with no Electron, WebView, or XAML runtime overhead.

Core Notepad behavior is specified in [docs/WIN10-NOTEPAD-SPEC.md](docs/WIN10-NOTEPAD-SPEC.md), reverse-engineered from Windows 10 22H2 `notepad.exe` (10.0.19041.5856) and re-implemented cleanly from scratch alongside modern editing and viewing capabilities. No Microsoft source or binary code is included.

Key compatibility details:
- **Encoding detection:** Checks BOMs first, applies `IsTextUnicode` with the classic <100-byte guard (preventing the "Bush hid the facts" false positive), validates strict UTF-8, and falls back to ANSI.
- **Exact line-ending fidelity:** Preserves CRLF, LF, and CR line endings (even when mixed), matching post-2018 Windows 10 Notepad.
- **Classic Notepad mechanics:** Reproduces `.LOG` timestamps, Find/Replace/Go To edge cases, word wrap, zoom scaling, and printing behavior.
- **Native UI layer:** Custom-rendered title bar tabs, menu bar, status bar, and dialogs on top of standard Win32 `EDIT` controls (and `Msftedit.dll` RichEdit for Markdown preview), compiling to a single standalone executable (~2.5 MB) with zero external DLLs and dynamic `windows.data.pdf.dll` loading for Windows 10 22H2 / LTSC compatibility.

*(The "RE" in RE:Notepad stands for Reverse Engineered; the binary and window class use `RENotepad` because colons are disallowed in Windows filenames.)*

## Download

Download the latest binaries from [GitHub Releases](https://github.com/nikkoxgonzales/RENotepad/releases/latest) (Windows 10 / 11, **x64** and **ARM64**):

- **Installer (recommended):** `RENotepad-x.y.z-setup.exe` (x64) or `RENotepad-x.y.z-arm64-setup.exe` (ARM64). Installs per-user without admin privileges (all-users mode also supported), registers file associations for *Open with* and *Default apps*, and adds Start menu and uninstall entries.
- **Portable:** `RENotepad-x.y.z-portable.zip` (x64) or `RENotepad-x.y.z-arm64-portable.zip` (ARM64). Extract anywhere and run `RENotepad.exe`. Settings are stored in `HKCU\Software\RENotepad`.

Every release includes `SHA256SUMS.txt` for verification. Build provenance is attested and can be verified with `gh attestation verify <file> -R nikkoxgonzales/RENotepad`. Releases are not code-signed, so Windows SmartScreen may prompt on first launch (*More info › Run anyway*).

## Make it your default

Windows requires users to confirm default app changes manually. After installing:

- **All text file types:** Open *Settings › Apps › Default apps*, search for **RENotepad**, and assign extensions (`.txt`, `.log`, `.ini`, `.md`, `.json`, `.jsonl`, `.csv`, etc.). The final installer page includes a shortcut to open this screen.
- **Single file type:** Right-click a file › *Open with › Choose another app* › select **RENotepad** › **Always**.

The installer also offers an optional **Edit with RENotepad** context menu entry for all files (under *Show more options* on Windows 11).

## Jump list and recent files

- **Import Notepad pins:** Existing taskbar jump-list pins from Windows 11 (or Windows 10) Notepad can be imported during first install or anytime via *Settings › Import pinned files from Notepad*. Notepad's own pins are only read, never modified; missing targets are skipped and reported.
- **Taskbar jump list:** Opened files appear under *Recent* (subject to Windows' *Show recently opened items* setting) and can be pinned permanently via *File › Pin to jump list* or the pin button in the menu bar. Click it again (or *File › Unpin from jump list*) to unpin. A filled pin shows that the open file is pinned, and pins changed on the taskbar show when you return to the window.
- **Recent files menu:** *File › Recent files* tracks the last 10 opened or saved files and seeds once on first run from Notepad's existing recent list.

## Updates and privacy

RE:Notepad collects no telemetry and never transmits user data or file contents. Its only network capability is an optional update check and user-initiated in-app updater:
- **Zero-rate-limit check:** Resolves the latest release tag via an HTTPS `HEAD` (falling back to `GET`) redirect check on `https://github.com/nikkoxgonzales/RENotepad/releases/latest` carrying only the app name and version, avoiding GitHub's 60 req/hr REST API limit on shared IPs, with automatic fallback to `api.github.com`.
- **User-initiated updates:** Runs in the background on startup and displays a passive indicator only when a newer release is available. Nothing is downloaded or installed unless you explicitly click **Update now**, which prompts to save modified tabs, downloads only from `https://github.com/nikkoxgonzales/RENotepad/`, verifies `SHA256SUMS.txt`, and opens the Releases page in your browser if anything fails.
- **Opt-out:** Disable anytime via *Settings › Check for updates at startup*.

## Performance

### Startup performance

Measured on Intel Core i5-13500HX, 32 GB RAM, Windows 11 (10.0.26300), release build (median of 9 fresh-process hidden runs using the `tests/perf/journeys.ps1` methodology: `pwsh tests/perf/journeys.ps1 -Exe target\release\RENotepad.exe -Runs 7`):

| Scenario | v0.18.0 | v0.19.0 | Improvement |
|---|---:|---:|---:|
| Cold start (empty window to ready) | 89.6 ms | **86.0 ms** (min 73.7 ms) | **1.04x** |
| Cold start with small text file (4 KB) | 157.8 ms | **85.1 ms** (min 75.4 ms) | **1.85x** (-46%) |
| Cold start with 5 MB text file | 220.0 ms | **156.6 ms** (min 129.9 ms) | **1.40x** (-29%) |

Cold startup skips eager initialization of non-critical subsystems: heavy viewer and dialog DLLs (`d2d1.dll`, `d3d11.dll`, `winhttp.dll`, `comdlg32.dll`, `oleaut32.dll`, WinRT) are delay-loaded on first use, popup menus and the folder-pane `SysTreeView32` control are created lazily, duplicate startup registry and DPI chrome work is eliminated, and shell recent-file notifications, folder-pane icon loading, and update checks run after the first frame.

### Historical end-to-end timings

End-to-end timings measured with `tests/perf/journeys.ps1` on Windows 11 (release build, median of 5 runs, hidden window):

| Operation | 0.7.1 | 0.7.2 | Improvement |
|---|---:|---:|---:|
| Cold start (empty) to ready | 44.1 ms | 39.6 ms | 1.11× |
| Cold start with 5 MB text file | 107.4 ms | 71.9 ms | 1.49× |
| Markdown preview with 3 MB image | 76.9 ms | 29.4 ms | 2.6× |
| Markdown preview of 200 KB README | 174.0 ms | 176.6 ms | Same |
| Keystroke latency in 5 MB file | 1.72 ms | 1.78 ms | Same |
| Tab switch | 3.35 ms | 3.38 ms | Same |

Hot-path microbenchmarks (`cargo test --release perf_report -- --ignored --nocapture --test-threads=1`):

| Hot path | Time | Allocations |
|---|---:|---:|
| `syntax_py_500k_full` (lex 500 KB `.py` end-to-end) | 5.89 ms | 15 |
| `syntax_py_500k_viewport` (lex 50 visible lines in 500 KB `.py`) | 0.07 ms | 8 |
| `syntax_py_500k_cached` (cached viewport repaint hit) | 0.00 ms | 0 |
| `quick_open_filter_4000` (fuzzy-rank 4,000 folder paths) | 0.55 ms | 5 |
| `detect_5mb` / `decode_5mb` (UTF-8 detect + decode) | 0.30 ms / 5.33 ms | 0 / 1 |

Steady-state syntax repaints reuse scratch buffers and the viewport span cache with zero heap allocations, guarded by allocation ratchets in `src/perf.rs` and deterministic property/invariant tests in `src/invariants.rs`.

### Viewer benchmarks

Measured with `pwsh tests/perf/viewers.ps1 -Runs 5` on Intel Core i5-13500HX, 31.7 GB RAM, Windows 11 (10.0.26300), release build (median of 5 fresh-process runs per fixture; open-to-first-paint, 20-step scroll/zoom latency, and peak working set):

| Viewer & Fixture | File Size | Open (`v0.15.1`) | Open (Current) | Step (Current) | Peak Memory (`v0.15.1` → Current) |
|---|---:|---:|---:|---:|---:|
| **CSV** (`csv-large.csv`, 100k+ rows) | 13.4 MB | 231.6 ms | **114.4 ms** (2.02×) | 7.39 ms | 178.8 MB → **118.6 MB** |
| **CSV** (`csv-typical.csv`) | 669 KB | 54.9 ms | **41.1 ms** (1.34×) | 7.50 ms | 43.2 MB → **35.1 MB** |
| **XLSX** (`xlsx-large.xlsx`, multi-sheet) | 1.7 MB | 198.0 ms | **182.1 ms** (1.09×) | 6.65 ms | 63.7 MB → **55.3 MB** |
| **XLSX** (`xlsx-typical.xlsx`) | 176 KB | 57.1 ms | **46.1 ms** (1.24×) | 6.84 ms | 38.0 MB → **31.7 MB** |
| **ZIP** (`zip-large.zip`) | 5.7 MB | 120.4 ms | **93.5 ms** (1.29×) | 5.88 ms | 42.2 MB → **33.4 MB** |
| **PDF** (`pdf-large.pdf`) | 1.6 MB | 22.0 ms | **28.2 ms** | 0.66 ms | 36.7 MB → **31.5 MB** |
| **DOCX** (`docx-large.docx`) | 83 KB | 47.2 ms | **49.3 ms** | 1.88 ms | 43.1 MB → **38.1 MB** |
| **RTF** (`rtf-large.rtf`) | 3.1 MB | 146.2 ms | **146.4 ms** | 1.99 ms | 61.2 MB → **53.8 MB** |
| **Markdown preview** (`markdown-large.md`) | 308 KB | 174.3 ms | **173.8 ms** | 2.87 ms | 46.4 MB → **41.7 MB** |
| **JPEG** (`image-large.jpg`, 6000×4000) | 4.0 MB | 96.3 ms | **87.4 ms** (1.10×) | 1.72 ms | 219.7 MB → **124.1 MB** |
| **SVG** (`svg-small.svg`) | 2.5 KB | 190.6 ms | **34.4 ms** (5.54×) | 1.01 ms | 62.0 MB → **41.2 MB** |
| **SVG** (`svg-typical.svg`) | 278 KB | 197.1 ms | **53.5 ms** (3.68×) | 1.37 ms | 70.1 MB → **45.4 MB** |

## Known limits

- **Find and Replace** use classic Windows 10 modeless dialogs rather than an inline bar.
- **Font & Open/Save dialogs** rely on standard Windows common dialogs (the Open/Save dialog follows the system theme; the Font dialog is partially dark-themed).
- **Page Setup** uses fixed headers and footers (filename / `Page N`).
- **Character count** may differ by the count of mixed line breaks in files with heterogeneous line endings.
- **NUL bytes:** Because the Win32 `EDIT` control terminates strings at NUL, NUL bytes are converted to spaces on open and saved as spaces.
- **Accessibility:** Screen readers announce custom dialog titles, while custom-drawn dialog buttons are not exposed via UIA; full keyboard navigation (`Tab`, arrows, `Enter`, `Esc`, `Alt+letter`) works throughout.
- **Windows 10** omits the 1 px top window border.
- **Jump list pin import** relies on Explorer's undocumented AutomaticDestinationList format; if a Windows update alters the format, import fails safely without affecting the editor. Portable builds may not display jump list entries unless file types are registered.
- **Markdown preview:** Remote images show alt text, blockquotes omit side bars, code-block shading wraps text only, very wide tables can overflow horizontally, and Find operates on editor text rather than the preview.
- **Syntax colors:** Selected text, lines over 65,535 characters, tabbed lines over 4,096 characters, and characters above `U+0300` render in the plain text color. High contrast mode and printing remain plain.
- **Folder pane:** Lists up to 2,000 items per directory. Folder junctions/symlinks do not expand inline (use *Set as root*), and folders are excluded from jump lists.
- **Intentionally omitted:** Formatting toolbar, Copilot, and spell check.

## Build from source

Requires the Rust MSVC toolchain and Windows SDK (`rc.exe` for icon and version resources).

```sh
cargo build --release          # target\release\RENotepad.exe
cargo test --locked            # unit, encoding, syntax, Markdown, and invariant tests
pwsh scripts/package.ps1       # dist\: installer, portable zip, SHA256SUMS.txt
```

`scripts/package.ps1` builds the release exe and copies it as the setup exe: `RENotepad.exe` installs itself when its file name contains `-setup` (or with `/Install`), so the installer has no separate setup engine and no embedded payload. Pushing a `v*` tag triggers GitHub Actions to build and publish x64 and ARM64 installers, portable zips, and `SHA256SUMS.txt`.

### UI test suite

`tests/ui/` exercises the compiled executable via Win32 messages without stealing focus. See [tests/ui/README.md](tests/ui/README.md).

```sh
pwsh tests/ui/smoke.ps1      # find/replace/go to, dialogs, layout, tabs, settings
pwsh tests/ui/menus.ps1      # menu bar keyboard navigation
pwsh tests/ui/syntax.ps1     # syntax colors (pixel verification)
pwsh tests/ui/editorconfig_whitespace.ps1   # .editorconfig, Show whitespace, trim on save
pwsh tests/ui/preview.ps1    # Markdown preview
pwsh tests/ui/folderpane.ps1 # folder pane (tree, watcher, rename, delete)
pwsh tests/ui/recent.ps1     # File > Recent files
pwsh tests/ui/scrollbars.ps1 # scrollbar fitting under resize
pwsh tests/ui/repaint.ps1    # minimal repaint & flicker-free verification
pwsh tests/ui/update.ps1     # update check (requires network)
pwsh tests/ui/pins.ps1       # Notepad jump-list pin import
pwsh tests/ui/installer.ps1  # installer registration & uninstall
```

### Project layout

- `src/main.rs`, `src/app/`: entry point, message loop, tabs, menus, painting, file I/O, find/replace, and folder pane integration.
- `src/chrome.rs`, `src/status.rs`, `src/content_dialog.rs`: Windows 11-style title bar, menu bar, status bar, and dialogs.
- `src/split.rs`, `src/i18n.rs`: side-by-side split view layout (pane headers, drop targets) and English / Simplified Chinese localization.
- `src/dragdrop.rs`, `src/drag_picture.rs`, `src/pane_overlay.rs`: OLE drag and drop with the Windows drag picture, and the "Open here" / "Closes this pane" picture over a split pane.
- `src/markdown.rs`, `src/preview.rs`, `src/frontmatter.rs`, `src/mdhtml.rs`, `src/highlight.rs`: Markdown-to-RTF renderer and read-only RichEdit preview.
- `src/explorer.rs`: directory tree, background listing, and `ReadDirectoryChangesW` file watcher.
- `src/syntax.rs`: viewport lexers and `SpanCache` for config and programming languages.
- `src/quick_open.rs`: zero-allocation fuzzy file switcher (`Ctrl+Shift+P`).
- `src/invariants.rs`, `src/perf.rs`: deterministic property tests, bug-hunt regressions, and allocation ratchets.
- `src/encoding.rs`, `src/text.rs`, `src/lines.rs`, `src/json.rs`, `src/undo.rs`: core text, encoding, and formatting logic.
- `src/theme.rs`, `src/print.rs`, `src/filedlg.rs`, `src/settings.rs`, `src/jumplist.rs`, `src/update.rs`: Win32 integration modules and durable one-click updater.
- `assets/`: application icon and `make_icon.py` generator.
- `src/setup.rs`: the built-in installer and uninstaller (`RENotepad-<version>-setup.exe` is a copy of `RENotepad.exe`).
- `scripts/package.ps1`, `scripts/gen-manifests.ps1`: x64/ARM64 release packaging and Scoop/Winget manifest generation.
- `docs/WIN10-NOTEPAD-SPEC.md`: behavioral specification.
- `src/pdf_view.rs`, `src/table_view.rs`, `src/image_view.rs`, `src/docx_view.rs`, `src/gate.rs`: native PDF, CSV/TSV/spreadsheet/ZIP table, image/SVG, DOCX viewers, and binary/large-file gate.
- `re/`: reverse-engineering analysis scripts.
- `tests/ui/`, `tests/perf/`: automated UI and performance suites.

![About RE:Notepad](docs/screenshots/about.png)

## Privacy

**Privacy policy:** This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it. The only network capability RE:Notepad includes is an optional update check against GitHub Releases (using the `releases/latest` redirect with `api.github.com` fallback) and a user-initiated in-app update download from `https://github.com/nikkoxgonzales/RENotepad/`, which sends no personal data and can be disabled under *Settings › Check for updates at startup*.

## Roadmap

- **macOS** (Apple Silicon & Intel): coming soon.
- **Linux** (x64 & ARM64): coming soon.

## Credits

- Core Windows 10 Notepad behavior was reverse-engineered using [REA](https://github.com/morluto/rea).
- [pulldown-cmark](https://github.com/pulldown-cmark/pulldown-cmark) for Markdown parsing.
- Microsoft, for classic Windows Notepad. RE:Notepad is an independent project, not affiliated with or endorsed by Microsoft. Windows and Notepad are trademarks of Microsoft Corporation.

## License

[MIT](LICENSE) © 2026 Nikko Gonzales
