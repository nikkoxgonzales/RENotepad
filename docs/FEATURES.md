# Features

[English](FEATURES.md) · [简体中文](FEATURES.zh-CN.md) · [Back to the README](../README.md)

The full list for version 0.30.0. *Settings* is the gear at the right of the menu bar.

- [Window and tabs](#window-and-tabs)
- [Split view](#split-view)
- [Editing](#editing)
- [.editorconfig](#editorconfig)
- [Syntax colors](#syntax-colors)
- [Files and encodings](#files-and-encodings)
- [Markdown preview](#markdown-preview)
- [Org-mode](#org-mode)
- [Folder pane](#folder-pane)
- [Find in files](#find-in-files)
- [Quick open and Command search](#quick-open-and-command-search)
- [Viewers](#viewers)
- [Image editor](#image-editor)
- [Keyboard shortcuts](#keyboard-shortcuts)
- [Command line](#command-line)
- [Portable mode](#portable-mode)
- [Updates](#updates)
- [Known limits](#known-limits)

## Window and tabs

- **Look:** the window draws its own title bar with tabs, a flat File, Edit and View menu bar, and a status bar, as in Windows 11. The text has a 16 px margin, scroll bars hide when they are not needed, and dialogs use your accent color.
- **Dark and light:** dark is the default. *Settings › Dark mode* switches.
- **Backdrop:** *Settings › Backdrop* is *None (Classic)*, *Mica* or *Acrylic*. The last two need Windows 11. The text stays on a solid color.
- **Kept at once:** each setting is written half a second after you change it, not only when you close the window. So a crash loses nothing, and a second window writes only what was changed in it.
- **Opacity:** *Settings › Opacity* makes the window see-through, from 100% (off) down to 40%.
- **Toolbar buttons:** each button, and File, Edit and View, has a tooltip with its name and one sentence. *Settings › Toolbar buttons* hides the Command search, Pin, Auto-complete, Line numbers, Split view, Folder pane and Markdown preview buttons one by one, and shows a Word wrap button, which is off by default. Their menu commands stay.
- **Tabs:** a dot marks a tab with unsaved changes. If a file is open already, opening it again goes to its tab. The `⌄` button lists all open tabs.
- **One window:** a file that you open from File Explorer or the command line opens as a tab in the RE:Notepad window that is open. *Settings › Open files in existing window* turns this off.
- **Reopen closed tab:** `Ctrl+Shift+T` brings back the last 10 tabs that you closed in this window, each at its old place, with its caret, scroll position, zoom, bookmarks, *Follow tail* and split pane. An Untitled tab comes back with its text, up to 1 MB.
- **Tab menu:** right-click a tab to close it, the other tabs, the tabs to its right or left, or all tabs, or to reopen a closed tab.
- **Session restore:** *Settings › Autosave and restore session* keeps your unsaved text while you work, and opens the same tabs at the next start. It is off by default.
  - Each tab also keeps its zoom, bookmarks, *Follow tail* and Markdown preview, a table its sheet, its sort and its column widths, and the split view comes back with its panes and their sizes.
  - Closing the window then keeps the unsaved text of text, Markdown, CSV and RTF files with no question. It asks about unsaved changes to an image, a PDF or the code of an SVG, because the session cannot keep those. If the session cannot be written, for example on a full disk, it asks about the texts too. So does a shutdown of Windows.
  - If another program changed the file since your last session, Save asks before your draft replaces it: load the file again, keep yours, or cancel.
  - With this setting off, closing the window asks about each tab with unsaved changes.
- **Smooth scrolling:** *Settings › Smooth scrolling* moves the editor and the preview one step for each frame of your display. It is off by default. Small touchpad movements scroll in proportion with it on or off.
- **Language:** English, Simplified Chinese, Japanese, German, Spanish, Brazilian Portuguese and Arabic, for menus, dialogs, the status bar and messages. *Settings › Language* follows Windows or sets one.
- **Status bar:** line and column, characters (and how many are selected), indentation, zoom, line endings and encoding. Click the indentation, the line endings or the encoding to change it. An image, a PDF or a table shows its own details there, for example the page or the size.

## Split view

- Up to 4 panes in 5 layouts: *Columns*, *Rows*, *Grid (2×2)*, *BSP* and *Main + Stack*. Use the split button in the menu bar, *View › Split view*, or *Display in split view* in the menu of the folder pane.
- Drag the lines between the panes to resize them.
- Each pane has a header with its file name and a close button. The active pane has a frame in your accent color. When you point at the close button, the pane turns red, so you see what will close. A middle-click on the header also closes the pane. The file stays open in its tab.
- Drag a file or a tab into a pane. The pane under the pointer shows "Open here".

## Editing

- **Undo and redo** in many steps, kept when you turn word wrap or right-to-left text on or off.
- **Right-to-left text:** *View › Right-to-left text* starts each line at the right edge, for Arabic, Hebrew and Persian, in all tabs. The line numbers are at the right too. It is off by default, and your text does not change. While it is on, syntax colors, whitespace marks, arrows, the marks of matches and brackets, and auto-complete do not show.
- **Find and Replace** in three modes: normal, extended (`\n`, `\r`, `\t`, `\0`, `\x..`) and regular expression. While you type, the dialog shows the place and the number of the matches, for example "3 of 12", and the editor marks each match that shows on the screen. Both can match case, find whole words only, count the matches and search only the selection. The direction *All* goes down and then on from the top; *Up* and *Down* stop at the end of the file or wrap around. When the text is not in the file, the dialog says so in its own line, with no message box. The dialogs move out of the way of a match, open where you last dragged them, and remember what you searched for, the last 10 texts and the choices, also after a restart. To search all files of a folder, see [Find in files](#find-in-files).
- **Same words:** select a whole word, and the other places on the screen that have it are marked. While *Find* or *Replace* is open, the matches of the search are marked instead.
- **Brackets:** the pair of `()`, `[]` or `{}` at the caret is marked.
- **Line operations** (*Edit › Line operations*): remove empty, blank or duplicate lines, sort up or down, and trim trailing whitespace. `Ctrl+D` duplicates the line.
- **Bookmarks:** `Ctrl+F2` sets one, and `F2` and `Shift+F2` go to the next and the previous one. *Edit › Bookmarks* can delete the bookmarked lines, or all other lines. That is a fast way to filter a log, and undo brings the lines back.
- **Outline:** `Ctrl+Shift+O` lists the headings of a Markdown or Org file. Type to filter, and press Enter to jump.
- **Indentation:** `Tab` and `Shift+Tab` move all selected lines, as one undo step. *Settings › Tab width* shows a tab 2, 4 or 8 columns wide in the editor, the status bar and print. The default is 8, as in classic Notepad.
- **Indentation menu:** the status bar shows `Spaces: 4` or `Tab: 8`. Click it to indent with spaces or tabs, to set the tab width, or to convert the indentation of the whole file.
- **Zoom:** `Ctrl` and the wheel, or `Ctrl+Plus` and `Ctrl+Minus`. New tabs start with the last text zoom that you set, also after a restart. Other open tabs keep theirs, and `Ctrl+0` goes back to 100%. PDF pages and images have their own zoom.
- **Show whitespace:** *View › Show whitespace* draws a faint arrow for each tab and a faint dot for each space, in every pane and at any zoom. It does not change the text, what you copy, or what you save.
- **Show arrows:** *View › Show arrows* draws typed arrows such as `->`, `=>` and `<->` as real arrows. It is on by default, and your text does not change.
- **Auto-complete:** while you type a word at the end of a line, the rest of it shows in gray after the caret. `Tab` takes it, as one undo step. `Esc` hides it until the next word, and any other key works as always. With no gray text, `Tab` indents. In plain text, Markdown and Org files it starts at the first letter, from common English words and from what the open tabs say. There `Tab` also types a space, and a comma, a period or another closing sign takes the place of that space. `→` takes the word without a space. In a code file the words come from that file and from open files of the same language, and in a settings or data file only from the file itself. All of it stays in memory. Lines that name a password or another secret, lines of fewer than five words, and code are not learned. It is on by default. The toolbar button or *View › Auto-complete* turns it off.
  - The words come from your open tabs, and in plain text, Markdown and Org files also from a small list of common English words. A code file uses only words from itself and from tabs of the same language.
  - No AI and no network. The gray text is never in your text, and the words are kept in memory only, never on disk.
  - `.env`, key and certificate files are never read. A word with a digit or of more than 30 letters is never shown. A word from another tab shows only when it is a common word, a function that is called, or a word used three times or more in sentences, and never from a line that names a password, a key or a token. Words of settings files such as YAML and JSON stay in their own tab.
  - It does not show in Chinese or Japanese text, in the command modes of Vim and Helix, or in read-only, hex and very large files.
- **Trim on save:** *Settings › Trim trailing whitespace on save* removes spaces and tabs at line ends when you save, as one undo step. The caret stays on its line. In a Markdown file, two spaces at a line end stay, because they mean a line break. CSV, TSV and RTF files are never trimmed. `trim_trailing_whitespace` in `.editorconfig` wins over this setting.
- **JSON:** `Shift+Alt+F` formats JSON with two spaces. A `.json` file on one long line opens formatted, and the tab does not count as changed. *Settings › Format minified JSON files on open* turns that off. A `.jsonl` file stays one record per line.
- **Vim or Helix keys:** *Settings › Modal editing* has *Off* (the default), *Vim* and *Helix*. Vim has the normal, insert and visual modes, and Helix has normal, insert and select. Both have the basic motions and operators, and share undo and redo with the editor. The status bar shows the mode.
- **Time and date:** `F5` inserts it.

## .editorconfig

When a file opens or reloads, RE:Notepad reads the `.editorconfig` files from its folder up to the root of the drive, or up to the first one with `root = true`.

| Key | What it does |
|---|---|
| `indent_style`, `indent_size`, `tab_width` | Set the indentation of the tab |
| `end_of_line` | Used for a file that has no line break yet |
| `charset` | Used for a new or empty file |
| `trim_trailing_whitespace`, `insert_final_newline` | Used when you save |

The status bar shows `*` when the indentation comes from here, for example `Spaces: 2 *`. Your own choice in the indentation menu wins. Unknown keys are ignored, and a broken file never stops a file from opening.

## Syntax colors

The colors follow GitHub's dark and light themes. *View › Syntax highlighting* turns them off.

| Language | Files |
|---|---|
| JSON | `.json`, `.jsonc`, `.json5`, `.jsonl`, `.ndjson`, `.geojson`, `.har`, `.webmanifest`, `.babelrc`, `.eslintrc`, `.jshintrc`, `.swcrc` |
| .env | `.env`, `.env.local`, `prod.env` and similar names |
| INI | `.ini`, `.cfg`, `.conf`, `.inf`, `.editorconfig`, `.gitconfig`, `.npmrc` |
| TOML | `.toml`, `Cargo.lock` |
| Java properties | `.properties` |
| YAML | `.yml`, `.yaml` |
| XML and HTML | `.xml`, `.html`, `.htm`, `.svg`, `.xaml`, `.config`, `.manifest`, `.csproj`, `.vbproj`, `.fsproj`, `.props`, `.targets`, `.plist`, `.nuspec`, `.resx` |
| Python | `.py`, `.pyw`, `.pyi` |
| Rust | `.rs` |
| JavaScript and TypeScript | `.js`, `.mjs`, `.cjs`, `.jsx`, `.ts`, `.mts`, `.cts`, `.tsx` |
| C, C++, C#, Java, Go | `.c`, `.h`, `.cpp`, `.cc`, `.cxx`, `.hpp`, `.hh`, `.cs`, `.java`, `.go` |
| Shell and PowerShell | `.sh`, `.bash`, `.zsh`, `.ps1`, `.psm1`, `.psd1` |
| SQL | `.sql` |
| CSS and SCSS | `.css`, `.scss` |
| Org-mode | `.org` |

Code blocks in the Markdown preview use the same colors. Only the lines on the screen are read, so large files stay quick ([numbers](PERFORMANCE.md#hot-paths-v0130)).

## Files and encodings

- **File menu:** new tab, new window, new image, open, open folder, Quick open, recent files, save, save as (with the encoding), save all, page setup, print, close and reopen.
- **Encodings:** ANSI, UTF-8, UTF-8 with BOM, and UTF-16 LE and BE. They are detected with the rules of Windows 10 Notepad ([details](BUILDING.md#architecture)).
- **Line endings:** Windows (CRLF), Unix (LF) and classic Mac (CR) stay as they are in the file, also when a file mixes them.
- **`.LOG`:** a file that starts with `.LOG` gets the time and date at its end each time you open it.
- **Changes from outside:** when you come back to the window and another program changed the file, RE:Notepad asks if you want to load it again or keep your text. Save asks too, before it writes over such a change, also for an image or a PDF.
- **Follow tail:** *View › Follow tail* looks for new lines every 500 ms and shows them. Use it for log files.
- **Print:** text, images, SVG and PDF, with the printer dialog of Windows. The printer, the paper, its source and the orientation are kept. For a PDF you can choose the pages.
- **Large and binary files:** a file over 10 MB, or a binary file with no viewer, first shows a card in its tab. You can open it as text (a binary file is then read-only), see the bytes in hex, or close it. In a large file, syntax colors and JSON formatting are off.
- **File types:** *Settings › File associations* registers 17 text file types for your account, with no admin rights, and any type that you add.

## Markdown preview

`.md`, `.markdown`, `.mdown` and `.mkd` files have a *Preview* button in the menu bar.

- **Preview** (`Ctrl+Shift+M`) shows the text as a page, with your unsaved changes. *Edit* or `Esc` goes back.
- **Live preview** (`Ctrl+Alt+M`) shows the editor at the left and the page at the right. The page keeps its place while you type, and follows the caret.
- It looks as on GitHub, in dark and light: headings, lists, task lists, quotes, tables, code blocks with colors, alerts (`> [!NOTE]`), footnotes, `:emoji:` codes and automatic links. Chinese, Japanese and Korean text keeps its real width in tables and code.
- YAML front matter shows as a table.
- The HTML that GitHub allows works too, for example `<p align="center">`, `<img>`, `<details>`, `<kbd>`, `<sub>` and `<sup>`. Scripts and styles never run.
- A web link opens in your browser. A link to another Markdown file opens in a new tab.
- The preview never uses the network. Images on your disk show. Images from the web show their alt text.

## Org-mode

`.org` files have syntax colors, a preview, the outline, and these keys:

| Shortcut | Action |
|---|---|
| `Ctrl+Enter`, `Shift+Right` | Change between `TODO`, `DONE` and no mark |
| `Alt+Left`, `Alt+Right` | Move the heading one level up or down |
| `Alt+Up`, `Alt+Down` | Move the line up or down |

## Folder pane

`Ctrl+B` shows or hides the pane at the left. `Ctrl+Shift+E` moves the focus to it. *File › Open folder* picks the folder.

- **Header:** the folder name, with buttons for *New file*, *New folder*, *Collapse all* and a menu.
- **Filter:** with *Names* on, type in the box to find files in all subfolders, by name or path. *Text* searches in the files: see [Find in files](#find-in-files). `Down` moves to the results and `Esc` clears the box.
- **Open:** one click opens a file or a folder. The file of the active tab is bold.
- **New file and New folder** ask for the name first and check it, so a cancel leaves nothing on the disk. A new file opens at once.
- **Which folder:** the pane follows the folder of the file that you open. It stays on one folder after *Open folder*, *Set as root* or a folder on the command line.
- **Changes on the disk** show at once. Subfolders load when you open them. Hidden files show only with *Show hidden items*.
- **Menu:** open in a new window, show in split view, reveal in File Explorer, copy the path or the relative path, new file, new folder, rename (`F2`) and delete to the Recycle Bin (`Del`). A rename also changes the open tab. If you delete an open file, its tab stays and counts as changed.
- **Drag and drop:** drag a file to the editor or a split pane to open it, or to File Explorer to copy it.
- The width and the state of the pane, its folder and the subfolders that you opened are kept for the next start.

## Find in files

`Ctrl+Shift+F`, *Edit › Find in files* or *Text* above the box of the folder pane searches the text of all files in the folder of the pane. With no folder open, it takes the folder of the current file. The text that you selected goes into the box.

- **Results** show in the pane in place of the tree: each file with its number of matches, and under it each match with its line number and its line. They come while the search runs. The first row says how many matches and files there are, or that nothing was found.
- **Open:** click a match, or go to it with the arrow keys and press `Enter`. The file opens in a tab with the match selected. `Enter` in the box opens the first match. `Esc` goes back to the box, and there it clears the search and shows the tree.
- **Aa** (`Alt+C`) matches case, and **.\*** (`Alt+R`) takes the text as a regular expression, with the same rules as Find. The box under them limits the files, for example `*.md;*.txt` or `src/*.rs`. `Tab` goes from box to box. These choices are kept.
- **Unsaved text:** an open file with changes is searched as it is in its tab.
- **Skipped:** hidden and system folders, `.git`, `node_modules`, `target`, linked folders, binary files, files over 50 MB, files that are only in the cloud, and pictures, PDF, Word, Excel and ZIP files. Hidden files are searched only with *Show hidden items*.
- It searches only. It does not replace. `F5` in the pane searches again.

## Quick open and Command search

- **Quick open** (`Ctrl+Shift+P`) finds a file in the folder of the pane from a few letters of its path. It looks at up to 4,000 files, 8 folders deep, and skips folders such as `.git`, `node_modules` and `target`.
- **Command search:** type `>` first, click the magnifier on the toolbar, or use *View › Command search*. It lists every menu command with its menu and shortcut, and the line ending, encoding and indentation commands of the status bar. A command that you cannot use now is grey. Enter runs the selected one.

## Viewers

| Format | Mode | Button | Built with |
|---|---|---|---|
| **Markdown** (`.md`), **Org** (`.org`) | Edit, preview, live preview (Markdown) | Preview, Edit | `pulldown-cmark`, RichEdit |
| **PDF** (`.pdf`) | View, annotate, print, save | | `windows.data.pdf.dll`, Direct2D, `lopdf` |
| **CSV, TSV** (`.csv`, `.tsv`) | Table (read-only), text (editable) | View raw, View table | `SysListView32` |
| **RTF** (`.rtf`) | Page (read-only), code (editable) | View raw, Preview | RichEdit |
| **Images** (`.png`, `.jpg`, `.jpeg`, `.jfif`, `.bmp`, `.dib`, `.gif`, `.webp`, `.ico`, `.cur`, `.tif`, `.tiff`, `.dds`, `.jxr`, `.wdp`, `.hdp`, `.avif`, `.heic`, `.heif`) | View and edit | View hex, View image | Windows Imaging Component |
| **SVG** (`.svg`, `.svgz`) | Picture, code (editable) | View code, View image | Direct2D |
| **Spreadsheets** (`.xlsx`, `.xlsm`, `.xls`, `.xlsb`, `.ods`) | Table (read-only) | | `calamine`, `SysListView32` |
| **Word** (`.docx`) | Page (read-only) | | `zip`, `quick-xml`, RichEdit |
| **ZIP** (`.zip`) | List of files (read-only) | | `zip`, `SysListView32` |

There is no Electron, WebView2 or other PDF program inside. AVIF, HEIC and some other image types need a codec that Windows gets from the Microsoft Store.

**PDF**
- Zoom from 25% to 800%, and the page stays sharp. `Ctrl` and the wheel zoom at the pointer.
- `W` fits the width, `F` or `P` fits the page, and `Ctrl+0` is 100%. `Ctrl+G` goes to a page.
- The ribbon has text, drawing, highlight, five shapes (line, arrow, rectangle, oval, check mark), images, an eraser, line width, text size and colors. The tool, the shape, the sizes and the color are kept.
- An image can be a signature with a transparent background. Drag it to move it, and drag a corner to resize it. It stays transparent in the saved file.
- Undo and redo work for each step until you save.
- A PDF with a password asks for it.
- Saving an annotation rewrites the file, so a digital signature in it is no longer valid. *Save as* with no changes makes an exact copy, and the signature stays valid.
- `windows.data.pdf.dll` loads only when you open a PDF, so RE:Notepad also starts on Windows 10 22H2 and LTSC.

**Tables** (CSV, TSV, spreadsheets, ZIP)
- The separator (comma, semicolon or tab) is found for you. Numbers are at the right.
- Click a column header to sort. `Ctrl+F` shows only the rows that match. `Ctrl+C` copies the row.
- Sorting goes by value, not by letters: numbers with a currency, a percent sign or a decimal comma, durations, and the sizes in a ZIP file.
- A time shows as `10:30:00`, a duration as `36:00:00`, and an error as in Excel, for example `#DIV/0!`. A sheet that cannot be read shows the reason.
- The tabs at the bottom switch the sheets of a spreadsheet. A sheet loads when you open it.

**Word**
- The page shows headings, bold, italic and underlined text, lists, tables and the page header. Tables stand in their place in the text.
- Lists have their numbers, and each level counts on its own.
- A cell that is merged across columns keeps its width. A table inside a table shows as text in its cell, one line for each row.
- Footnotes and endnotes are listed at the end. A mark such as `[1]` in the text, also inside a table, shows which note belongs there. Both kinds share one count, in the order of the text, so a number can differ from the one in Word.
- Tracked changes show as if you accepted them: new text shows, and deleted or moved-away text does not.

**Images and SVG**
- A photo from a phone or a camera shows upright (EXIF). Save writes it upright too.
- SVG colors can be names, `#rrggbb`, `rgb()`, `rgba()`, `hsl()` and `hsla()`.

**Save** never writes over a spreadsheet, a Word file, a ZIP file or a hex view.

## Image editor

An image opens in its viewer with a ribbon like the one in Windows 11 Paint.

- **Selection:** select, move, cut, copy, paste, delete, and crop.
- **Image:** resize, rotate and flip.
- **Tools:** pencil, fill, text, eraser, color picker and magnifier.
- **Brushes:** brush, marker, highlighter and pencil.
- **Shapes:** 22 shapes, with an outline, a fill or both.
- **Layers:** up to 32. Add, duplicate, hide, move, merge down, delete, and set the opacity. The panel stays open or closed as you left it, also after a restart.
- **New image:** *File › New image*, or `Ctrl+Shift+V` for the picture on the clipboard.
- **Kept:** the tool, the brush, the shape, its outline and fill, the sizes and the colors, also after a restart.
- **Save** writes PNG, JPEG and BMP in place, with all layers in one. Other types save as a new PNG. JPEG and BMP have no transparency.
- Undo keeps 20 steps. An image can have up to 16,384 pixels on a side and 64 million pixels in total.

## Keyboard shortcuts

| Shortcut | Action |
|---|---|
| `Ctrl+N`, `Ctrl+T` | New tab |
| `Ctrl+Shift+N` | New window |
| `Ctrl+W`, `Ctrl+F4`, middle-click on the tab | Close tab |
| `Ctrl+Shift+T` | Reopen closed tab |
| `Ctrl+Shift+W` | Close window |
| `Ctrl+Tab`, `Ctrl+PgDn` | Next tab |
| `Ctrl+Shift+Tab`, `Ctrl+PgUp` | Previous tab |
| `Ctrl+O`, `Ctrl+S`, `Ctrl+Shift+S`, `Ctrl+P` | Open, Save, Save as, Print |
| `Ctrl+Shift+V` | New image from the clipboard |
| `Ctrl+Shift+P` | Quick open. Type `>` to search the commands |
| `Ctrl+Shift+O` | Outline |
| `Ctrl+Z` | Undo |
| `Ctrl+Y`, `Ctrl+Shift+Z` | Redo |
| `Ctrl+F`, `Ctrl+H`, `Ctrl+G` | Find, Replace, Go to |
| `F3`, `Shift+F3` | Find next, find previous. In the Find or Replace dialog, with the text that is in the box |
| `Enter`, `Shift+Enter` in the search box | Search in the chosen direction, the other way |
| `Ctrl+F`, `Ctrl+H` in Find or Replace | Switch between the two dialogs and highlight the text |
| `Ctrl+Shift+F` | Find in files |
| `Alt+C`, `Alt+R`, `Tab` in the box of Find in files | Match case, regular expression, go to the box of the file names |
| `F5` | Time and date |
| `Ctrl+Backspace`, `Ctrl+Delete` | Delete to the start of the previous word, to the start of the next word |
| `Alt+Up`, `Alt+Down` | Move the line or the selected lines up or down |
| `Ctrl+D` | Duplicate line |
| `Shift+Alt+F` | Format JSON |
| `Shift+Alt+S` | Trim trailing whitespace |
| `Ctrl+F2` | Set or remove a bookmark |
| `F2`, `Shift+F2` | Next bookmark, previous bookmark |
| `Ctrl+Plus`, `Ctrl+Minus`, `Ctrl+0`, `Ctrl` and the wheel | Zoom in, out, 100% |
| `Ctrl+Shift+M` | Markdown preview |
| `Ctrl+Alt+M` | Markdown live preview |
| `Ctrl+Alt+S` | Split view, side by side |
| `Ctrl+B`, `Ctrl+Shift+E` | Show or hide the folder pane, move the focus to it |
| `F2`, `Del`, `F5` in the folder pane | Rename, delete, refresh (in Find in files: search again) |
| `W`, `F` or `P`, `Ctrl+G` in a PDF | Fit the width, fit the page, go to a page |

*View › Command search* finds the rest by name.

## Command line

| Command | What it does |
|---|---|
| `RENotepad file` | Open the file. You can give more than one |
| `RENotepad /A file` | Open it as ANSI |
| `RENotepad /W file` | Open it as UTF-16 LE |
| `RENotepad /P file` | Print it to the default printer |
| `RENotepad C:\path\to\folder` | Open the folder in the folder pane |

## Portable mode

Put a file `portable.ini` next to `RENotepad.exe`. It can be empty. From the next start, everything that the app keeps goes there:

- `portable.ini` holds the settings and the recent files, as `name=value` lines in UTF-8. Lines that the app does not know stay.
- The folder `session` next to it holds the session and the unsaved text.

The app then writes nothing to its registry key or to `%LOCALAPPDATA%`, and it does not add your files to the recent files of Windows. What you click on purpose still works on the PC, for example *Set as default* and *Pin to jump list*. A portable copy and an installed RE:Notepad never send files to each other. *Settings › About* shows "Portable", and an update keeps the file and the folder.

If the folder cannot be written, the app says so once and keeps the settings only until you close it. Without the file, nothing changes.

## Updates

- **Check:** at the start, and with *Settings › Check for updates*. RE:Notepad reads where `https://github.com/nikkoxgonzales/RENotepad/releases/latest` leads, with a `HEAD` request (or `GET` if that fails). This does not count against GitHub's limit of 60 API requests an hour for one address. Only if it fails does the check use `api.github.com`.
- **Notice:** a small dot on the settings gear. Nothing downloads until you click **Update now**.
- **Update now** first asks you to save changed tabs. It sees if your copy is portable, installed for you or installed for all users, and downloads the matching x64 or ARM64 file, only from this repository. It checks the file against `SHA256SUMS.txt` and then replaces the app. A portable copy keeps a `.bak` file and goes back to it if something fails.
- If a step fails, the Releases page opens in your browser.

## Known limits

- **Left out on purpose:** a formatting toolbar, AI features and spell check.
- **Find and Replace** are separate windows, as in Windows 10, not a bar in the editor. In a Markdown preview they search the text of the editor, not the page. "3 of 12" and the marks of the matches do not show in a text over 16 million characters, or 2 million for a regular expression; *Count* and *Find next* work there. If your regular expression has a choice where one word starts another, such as `a|aé`, *Whole word* can miss the longer one.
- **Dialogs of Windows:** the Font, Open and Save dialogs come from Windows. Open and Save follow the theme of Windows. The Font dialog is only partly dark.
- **Page setup:** the header is always the file name, and the footer is always `Page N`.
- **Character count:** in a file with mixed line endings, it can be off by the number of the mixed line breaks.
- **NUL bytes:** the edit control of Windows ends a text at a NUL byte. So each NUL opens as a space, and is saved as a space.
- **Screen readers** read the titles of the custom dialogs, but not their buttons. The keyboard works everywhere: `Tab`, arrows, `Enter`, `Esc` and `Alt` with a letter.
- **Windows 10** does not show the 1 px line at the top of the window.
- **Jump list:** the import of pins reads a format that Microsoft does not document. If Windows changes it, the import fails and the editor still works. A portable copy can have an empty jump list until its file types are registered. Folders do not go into the jump list.
- **Split view:** only the active pane shows syntax colors and line numbers.
- **Syntax colors:** selected text, lines over 65,535 characters, lines with tabs over 4,096 characters, and characters above `U+0300` have the plain text color. High contrast mode and print have no colors.
- **Markdown preview:** in a table with many columns, long words break to fit the width.
- **PDF:** a PDF that needs a password cannot be saved with changes. Text that you add can use English and Western European letters only. In both cases Save stops with a message, and the file stays as it is.
- **Word:** list numbers always show as 1, 2, 3, also where Word shows letters or Roman numbers. Lists inside a table have no marks. A cell that is merged down shows as separate cells. Pictures and page footers do not show.
- **SVG:** text in the drawing does not show, because Direct2D does not draw it. A half-clear `rgba()`, `hsl()` or `hsla()` color shows solid, and `@media` rules are ignored.
- **Folder pane:** it lists up to 2,000 items for each folder, and the filter searches up to 4,000 files and shows up to 200. A linked folder (junction or symlink) does not open in the tree. Use *Set as root* on it.
- **Find in files:** it stops at 10,000 matches and says so. A file over 10 MB first shows its card, so the match is not selected. A regular expression finds a match over more than one line only inside a part of about 1 MB. A search does not follow later changes on the disk: `F5` searches again.
