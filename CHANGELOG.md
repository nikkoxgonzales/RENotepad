# Changelog

<!-- Newest on top. Format: `YYYY-MM-DD — version: what changed`. -->

- 2026-12-26 — 0.31.0:
  - **New**:
    - **Arabic**: the app and its installer are now in Arabic too, and there is an Arabic README. The app follows the language of Windows, or you choose it in *Settings › Language*. By @jhsaas-code (#165).
    - **Right-to-left text** for Arabic, Hebrew and Persian: *View › Right-to-left text* starts each line at the right edge, in all tabs, with the line numbers at the right. It is off by default, and your text does not change. While it is on, syntax colors, whitespace marks, arrows, the marks of matches and brackets, and auto-complete do not show. By @jhsaas-code (#165).
  - **Fixes**:
    - **Beside the live Markdown preview**, all commands and keys for the text now work: undo, redo, cut, paste, find, replace, go to, the line commands, the bookmarks, `Ctrl+Backspace`, `Ctrl+Delete`, `Alt+Up`, `Alt+Down`, and the Vim and Helix keys. The line numbers show there too.
- 2026-12-26 — 0.30.0:
  - **Find and Replace work as you know them from other editors**:
    - **The whole file is searched**: the new direction *All* is the default. The search goes down, and then on from the top. *Up* and *Down* are still there, and Replace has all three too.
    - **Type over the old text**: `Ctrl+F` and `Ctrl+H` highlight the last search text, so you do not have to delete it first.
    - **Every match on the screen is marked** while Find or Replace is open. The marks follow the search text, the options, your edits and both panes of a file.
    - **"3 of 12"**: while you type, you see the place and the number of the matches.
    - **Whole word**: a new box, in all three search modes.
    - **"Cannot find" is no longer a box that you must close.** It is a line in the window, or in the status bar.
    - **In selection** also limits Find next and Replace, and it remembers the part that you selected.
    - **The window moves out of the way** of a match, and opens where you last dragged it.
    - **More keys**: `Shift+Enter` searches the other way. `F3` and `Shift+F3` take the text that is in the box. `Ctrl+F` and `Ctrl+H` switch between Find and Replace (#56 — idea by @dareps).
    - **The status bar** shows the line and column of the match, and those of the second pane while you work in it.
  - **Fixes**:
    - **Replace with a regular expression** such as `^b` no longer replaces in the middle of a line, and Find next with `x*` goes on from the end of the file.
    - **Uninstall** waits for a shortcut that another program has open. If a shortcut stays, it tells you which one.
- 2026-12-25 — 0.29.1:
  - **Fixes**:
    - **Doubled window buttons**: with the Mica or Acrylic backdrop, the minimize, maximize and close buttons no longer look doubled. Thanks @z836454898 (#149).
    - **Code copied from the Markdown preview** is now exactly the code in the file: no extra spaces or lines, no line break at the end, and long lines stay whole. A one-line command that you paste in a command window no longer runs by itself. Code with several lines keeps its own line breaks. Thanks @sonichy (#147, #146).
- 2026-12-23 — 0.29.0:
  - **New features since v0.28.0**:
    - **Find in files** (#108 — idea by @dareps): `Ctrl+Shift+F` searches the text of all files in the folder of the folder pane. The results show in the pane, grouped by file with the line number, and a click opens the file with the match selected. It can match case, take a regular expression and limit the files, for example `*.md;*.txt`. Unsaved text in open tabs is searched too. It searches only. It does not replace.
    - **Portable mode** (#111 — idea by @dareps): put a file `portable.ini` next to `RENotepad.exe`, and the settings, the recent files and the open tabs stay in that folder. Without the file, nothing changes.
    - **The app remembers the text zoom** (#141 — idea by @sch401): new tabs start with the last zoom that you set, also after a restart. Other open tabs keep theirs, and `Ctrl+0` goes back to 100%.
    - **Command search button** (#142 — idea by @apolokaklab) in the toolbar. *Settings › Toolbar buttons* shows or hides it, and now also the Folder pane and Markdown preview buttons and a new Word wrap button (off by default).
    - **Four more languages**: Japanese, German, Spanish and Brazilian Portuguese, in *Settings › Language*. Is a text wrong in your language? `docs/TRANSLATING.md` tells how to correct it. Texts that were always in English, for example print errors and the filter of tables, now follow the language too.
    - **Better auto-complete** in plain text, Markdown and Org files: it starts at the first letter, and it looks at the word before and at the text of your open tabs. `Tab` takes the word and a space, `→` only the word. The engine comes from oh-my-pi (MIT). Still no AI and nothing leaves your PC.
  - **Your work is safer**:
    - **Settings are kept at once**, not only when you close the window, and a second window no longer undoes them. The app now also remembers the printer and paper, the Find and Replace lists, and the zoom, bookmarks and split view of your tabs.
    - **Replace All** with a regular expression and *In selection* no longer closes the app when a match goes past the end of the selection.
    - **Regular expressions keep the line ends**: `.` and `$` no longer split the line end of a Windows text file.
    - **Save as ANSI** asks before a letter that ANSI does not have becomes a similar one, for example ā to a.
    - **Unsaved text** of a closed window is no longer lost when another program holds its file at the next start.
    - **install.ps1** no longer closes an open RE:Notepad when it updates a copy that you put in your own folder, and variables such as `%USERPROFILE%` in your `PATH` stay as they are.
  - **Improvements and fixes**:
    - **Less flicker** when you switch tabs, scroll, or change the theme. The lists of Quick open, Command search and Outline scroll smoothly.
    - **Install and update** show the logo and the real progress in the terminal. The install script stops when it cannot verify the download. `Ctrl+C` leaves a complete app.
    - **Bookmarks** stay on their line when you delete the line above or change the line ends.
    - **A broken `.editorconfig`** can no longer freeze or close the app.
    - **Uninstall guide**: `docs/UNINSTALL.md` tells how to remove the app and what stays on the PC.
- 2026-12-23 — 0.28.0:
  - **New features since v0.27.0**:
    - **Auto-complete**: while you type a word at the end of a line, the rest of it shows in gray after the caret. `Tab` takes it, as one undo step. `Esc` hides it until the next word. The words come from your open tabs and a list of common English words. No AI: it works offline, and the words stay in memory only. It never reads `.env`, key and certificate files. On by default. To turn it off, use the new toolbar button or *View › Auto-complete*. *Settings › Toolbar buttons* can hide the button.
  - **Fixes**:
    - **One file in two panes**: the Edit menu commands, Find and Replace, and the Vim and Helix keys act at the caret of the pane you type in, not at the caret of the first pane.
    - **Find and Replace**: the gray ". matches newline" label is readable in dark mode.
- 2026-12-23 — 0.27.0:
  - **New features since v0.26.0**:
    - **Word and line keys** (#136 — idea by @Halleys123): `Ctrl+Backspace` deletes to the start of the previous word and `Ctrl+Delete` to the start of the next word. They work in the editor and in the Find, Replace, Go to, Quick open, folder filter and rename boxes. Before, `Ctrl+Backspace` typed a control character. `Alt+Up` and `Alt+Down` move the line or the selected lines in every text file, not only in Org files. Each press is one undo step.
    - **New icons** (#138 — idea by @staaandup): RE:Notepad has a new app icon, and the files that it opens have an icon of their own. Before, they could show the app icon. An update corrects this on its own, also for file types that you saved in the app. An icon that you chose yourself stays.
  - **Fixes**:
    - **One file in two panes**: `Tab`, `Shift+Tab`, `Delete` and the Org-mode keys act at the caret of the pane you type in, not at the caret of the first pane. Undo of text typed in the second pane is right.
    - **Org files**: `Alt` with an arrow key no longer opens the File menu.
    - **Uninstall** of an all-users install also removes the file types that you saved in the app.
- 2026-12-22 — 0.26.0:
  - **New features since v0.25.0**:
    - **Tab menu**: right-click a tab to close it, the other tabs, the tabs to its right, the tabs to its left or all tabs, or to reopen the last closed tab. It acts on the tab under the pointer and does not switch to it. If a tab has unsaved text, RE:Notepad asks first, and Cancel stops there: the tabs that are left stay open.
    - **Show arrows**: the editor draws typed arrows such as `->`, `=>`, `<-` and `<->` as real arrows (→ ⇒ ← ↔). Only the look changes: your text, what you copy and what you save stay as you typed them. An arrow shows as typed while the caret touches it or it is selected, so you can edit it. In Markdown and HTML files `-->` stays as it is, because it ends a comment. On by default. To turn it off, clear *View › Show arrows*.
- 2026-12-22 — 0.25.0:
  - **New features since v0.24.4**:
    - **Tab width and indentation** (#123, #128 — idea by @sonichy; thanks also to @omnipotence0101, who helped in #123): *Settings › Tab width* shows tabs 2, 4 or 8 columns wide in every tab, in every split pane and in print. The default stays 8, as in classic Notepad. A new label in the status bar shows how the file is indented, for example `Spaces: 4` or `Tab: 8`. Click it to indent with spaces or tabs, to change the tab width, or to convert the indentation of the whole file (one undo step).
    - **.editorconfig** (#131 — builds on #123 by @sonichy): RE:Notepad reads the `.editorconfig` files of a project when you open a file. They set the indentation, the line ending of a file that has no line breaks yet, the encoding of a new or empty file, and, at save, trailing whitespace and the last line break. The status bar label shows `*` (`Spaces: 2 *`) when the indentation comes from `.editorconfig`, and your own choice in that label's menu wins.
    - **Show whitespace** (#131 — builds on #123 by @sonichy): *View › Show whitespace* draws a faint arrow for each tab and a faint dot for each space. Off by default. Your text does not change.
    - **Trim trailing whitespace on save** (#131 — builds on #123 by @sonichy): *Settings › Trim trailing whitespace on save* removes spaces and tabs at line ends when you save, as one undo step. Off by default. It keeps Markdown line breaks (two spaces at a line end) and never trims CSV, TSV or RTF files.
    - **Reopen closed tab** (#132): *File › Reopen closed tab* (`Ctrl+Shift+T`) brings back the last 10 tabs that you closed in the window, each at its old place with its caret, scroll position and split pane. An Untitled tab that you closed without saving comes back with its text (up to 1 MB).
    - **Command search** (#66, #132 — idea by @dareps): type `>` in Quick open (`Ctrl+Shift+P`), or pick *View › Command search*, to find a menu command by name. Each row shows its menu and its shortcut, and Enter runs it. Quick open now also opens when no folder is open.
    - **Drag and drop that shows where the file opens** (#130): a file that you drag from the folder pane or File Explorer keeps its Windows drag picture over the window, and the pane under the pointer shows an outline with "Open here". You can also drag a tab into a split pane, and drag a file from the folder pane to File Explorer to copy it there.
    - **Split pane headers** (#130): in split view, each pane has a header with its file name and a close button, and the active pane has a frame in your accent color. Point at the close button and the pane turns red with "Closes this pane". A middle-click on the header closes the pane too. The file stays open in its tab.
    - **Tooltips that explain each button** (#124, #129 — idea by @sonichy): each toolbar button, now also File, Edit and View, shows its name, its shortcut if it has one, and one sentence about what it does, in English and Simplified Chinese.
  - **Your unsaved work is safer**:
    - **Closing the window** with *Settings › Autosave and restore session* on now asks about unsaved edits in a PDF, an image or the code of an SVG, and keeps unsaved CSV and RTF text for the next start. If the session cannot be written, for example because the disk is full, closing asks about each unsaved tab.
    - **Keep mine**, after another program changed or deleted the file, now marks your text as unsaved, so closing no longer drops it.
    - **Split view**: autosave now also keeps text that you type in the second pane of the same file.
    - **A restored draft** asks before it replaces a file that another program changed while RE:Notepad was closed.
    - **Cancel in the "create the file?" question** no longer closes a window that was already open.
  - **Improvements and fixes**:
    - **Smoother scrolling** (#133): *Settings › Smooth scrolling* now moves one step for each frame of your display, so it looks even on fast screens.
    - **Touchpads and high-resolution wheels** (#133): small movements now scroll the editor and the preview in proportion, instead of waiting for a whole wheel notch. This works with smooth scrolling on or off.
    - **Steady Markdown live preview** (#133): the preview (`Ctrl+Alt+M`) keeps its place while you type and follows the caret to the part that you edit. The editor keeps its caret when the preview opens.
    - **Simplified Chinese** (#133): the split view items in the View menu now use the same name, 分屏视图.
    - **Hex view** (#134): Tab, Time/Date and the line commands no longer change the text shown in a read-only hex view or a binary file opened as text. In v0.24.4 only the text on the screen changed: Save did not write it to the file.
    - **Word files**: tables show at their place in the text, merged cells line up with their columns, and a table inside a cell shows its text. List numbers are right. Each footnote and endnote has its mark in the text, for example `[1]`, and the same number in the list at the end. Tracked changes show the new text only.
    - **Tables**: times, durations, dates of the 1904 date system and error cells show as in Excel. Prices like `12,50 €`, durations and the sizes in a ZIP list sort by value.
    - **Images**: photos from a phone or camera show upright. Save with no edits leaves the file as it is. SVG colors written as `hsl()` or `rgba()` are no longer black.
    - **RTF**: accented letters in older files show right in the preview.
    - **Session and split view**: the encoding that you chose for a file and the active tab come back at the next start. A PDF, image, table or Word file that you open from the live Markdown split shows in the whole window.
    - **The v0.24.4 and v0.24.5 fixes are in this version**: Save never empties a spreadsheet, Word, ZIP or password-protected PDF file, and opening a file never replaces a restored draft. If you use v0.15.0 to v0.24.4, update now. The notes of those versions have the details.
- 2026-12-22 — 0.24.5:
  - **Update now: v0.24.4 has two bugs that can lose your work.** One can destroy a password-protected PDF, the other can replace an unsaved draft. Both are fixed here.
  - **Save on a password-protected PDF no longer destroys the file.** In v0.24.4, adding an annotation to such a PDF and pressing Save replaced it with a PDF with no pages. Older versions with PDF editing are likely affected too, but were not tested. Save now stops with a message and leaves the file as it is.
  - **Opening a file from Explorer no longer replaces an unsaved draft that the last session brought back, and undo in such a draft no longer marks it as saved.** In v0.24.4, with *Settings › Autosave and restore session* on, starting RE:Notepad with a file loaded that file over the draft. The file now opens in a tab of its own.
  - **Other PDF save fixes**: text with letters outside Western European (for example Chinese or Cyrillic) now stops the Save with a message, because it was written as "?". Save As with no edits now copies the file, so a signature stays valid.
  - **PDF view**: zoom from the ribbon keeps your place in the document, and a click for a second text box keeps the new box.
- 2026-12-22 — 0.24.4:
  - **Update now: opening a spreadsheet, Word or ZIP file and pressing Save could empty the file.** This affects v0.15.0 to v0.24.3. It was reproduced on v0.24.3 (0 bytes after Save); v0.15.0 to v0.24.2 are likely affected too, but were not tested. Only viewing such a file did not change it.
  - **Fixes since v0.24.3**:
    - **Save** never writes over a file that a viewer shows (spreadsheet, Word, ZIP), the "open anyway?" card of a large or binary file, a hex view, or a binary file opened as text with `/A` or `/W`. The status bar says "View only: nothing was saved." Edits to text, CSV and RTF text, PDFs and images save as before.
    - **Reload** after another program changed the file keeps the viewer. It used to show the file as decoded text, and Save then wrote that text over the file. A file that cannot be read on Reload leaves the tab as it was.
    - Time/Date, Duplicate line and the other line commands no longer change the text hidden behind a table.
- 2026-12-20 — 0.24.3:
  - **Fixes since v0.24.2**:
    - **Markdown preview padding and CJK tables** (#126, #127 — thanks @dareps): no more leftover pixels above the first heading after scrolling down and back up (the padding is painted again after each repaint), the same 32 px padding now sits under the text so the last block keeps clear of the status bar, and table columns measure CJK and other wide characters at their real width, so Chinese tables expand like English ones.
    - **Toolbar tooltips** (#124, #127 — thanks @sonichy): every tab-strip and menu-bar button (New tab, Tab list, Close tab, Folder pane, Preview, Line numbers, Split view, Pin, Set as default, Settings) shows a tooltip in English and zh-CN.
    - **Settings › Toolbar buttons** (#125, #127 — suggested by @sonichy): show or hide the Pin, Line numbers and Split view buttons one by one, all on by default; their menu commands keep working.
- 2026-12-19 — 0.24.2:
  - **Fixes since v0.24.1**:
    - **PDF viewer crash fix** (#118): fixed a `0xc0000005` access violation in `d2d1.dll` / `nvwgf2umx.dll` when opening multi-image PDFs by switching `D2dPdfEngine` to `D2D1_FACTORY_TYPE_MULTI_THREADED`, enabling `ID3D11Multithread::SetMultithreadProtected(true)`, preferring `D3D_DRIVER_TYPE_WARP` for CPU-readback rendering, and adding automatic device-lost recovery.
- 2026-12-19 — 0.24.1:
  - **Fixes since v0.24.0**:
    - **Taskbar jump list pin toggle** (#116, #117 — thanks @sch401): clicking the pin button or File > Unpin from jump list on an already-pinned file now unpins it, with updated icon/hover/tooltip/menu state (EN + zh-CN) and automatic async focus-regain sync when pins change directly in the Windows taskbar.
- 2026-12-18 — 0.24.0:
  - **Status bar & contextual menus since v0.23.0**:
    - **All-views 6-segment status bar** (#115): populates relevant live information across every file type — Image (live cursor X, Y px / selection size, canvas dimensions, active layer & tool, clickable Zoom, file size, format/depth), PDF (clickable Page X of N -> Go To Page, active tool & edits, page size, clickable Zoom, file size, PDF), Table/CSV/XLSX/ZIP, Preview (Markdown/Org/RTF/DOCX), and Large-file gate.
    - **Contextual File, Edit & View menus for Image and PDF tabs** (#115): adds File > New image..., File > New image from clipboard (Ctrl+Shift+V), real Image Print (Ctrl+P), File > Reveal in File Explorer, contextual File > Properties..., PDF Edit > Go to page... (Ctrl+G), Image Edit > Paste as new layer & Clear canvas, View > Zoom In/Out/Reset for Image & PDF, View > Fit to window, and View > Layers panel (EN + zh-CN).
- 2026-12-18 — 0.23.0:
  - **New features & upgrades since v0.22.3**:
    - **Sidebar file filter** (#107): compact filter box at the top of the folder pane with 100 ms debounced background search, safe caps (4,000 files, depth 8, 200 visible rows), and instant restore of expanded folders on Esc or clear.
    - **Windows 11 Paint-style image editor** (#112, #114): turns image tabs into a native offline image editor with zero new crates (Selection move/delete/cut/copy/paste, Crop, Rotate/Flip, WIC Resize, Pencil, Flood Fill, Text, Eraser, Eyedropper, Zoom, Brushes, full Paint Shapes gallery, Color 1/2 + palette + ChooseColorW, collapsible right-side Layers panel with opacity/visibility/reorder/merge-down, memory-capped Undo/Redo, and atomic WIC PNG/JPEG/BMP save).
    - **Matching Windows 11 PDF ribbon** (#113): replaces the 34 px PDF text bar with a shared 92 px Windows 11 ribbon (Navigate, Annotate with new Shape annotations and exact PDF save, Style stroke/font size, 10-color palette + ChooseColorW, and Undo/Redo/Save/Print), plus fixes for swatch rings, Next Page from top, and dirty-tab * title mark.
- 2026-12-18 — 0.22.3:
  - **Installer & verification since v0.22.2**:
    - Replaced Inno Setup with a native, self-installing `RENotepad.exe` (`src/setup.rs`) that achieves **0 / 68 detections on VirusTotal**, shrinks the installer by ~1 MB, matches RE:Notepad's Windows 11 dark/light look (English and zh-CN), and keeps full upgrade, silent-flag, shortcut, file-association, and uninstall parity (#101, #106; thanks to @sadsunshine925 for reporting).
- 2026-12-18 — 0.22.2:
  - **Packaging & verification since v0.22.1**:
    - Switched the Windows installer from solid LZMA2 to standard zip compression and removed the unnecessary `runhidden` flag from `/ImportNotepadPins` to reduce antivirus heuristic false positives (#101, #104, #105; thanks to @sadsunshine925 for reporting).
    - Added GitHub build provenance attestations (`gh attestation verify`) for release installers and portable zips (#104).
    - Removed SignPath code-signing references from README and release notes while keeping the Privacy section (#103).
- 2026-12-18 — 0.22.1:
  - **Fixes since v0.22.0** (#102):
    - Fixed blank panes when using Folder Pane right-click `Display in split view`: pane tab lists are deduplicated, a lone Untitled tab stays as the partner, tab-strip switches swap panes, and a failed open restores the split.
    - Fixed 3- and 4-pane Columns/Rows layouts squashing to 50/25/12.5/12.5 instead of equal widths (`AUTO_RATIO`). The window title and the folder-pane active highlight now update on pane focus and close.
    - Fixed white-on-white washed-out editor text under Light + Mica backdrop: the DWM frame now extends only under the top and bottom chrome margins.
    - Native viewers (CSV/table, image, PDF, preview) now stay inside their own split pane instead of covering all panes.
    - Fixed the folder-pane freeze when renaming a folder while its background listing is in flight.
- 2026-12-18 — 0.22.0:
  - **New features & improvements since v0.21.0**:
    - Upgraded Find/Replace with Extended (`\n`, `\r`, `\t`, `\xHH`), Regex (with `. matches newline`), Count, In-Selection, and search/replace history (#57, #77; requested by @dareps in #56).
    - Added Jump List toolbar pin button, recent history seeding, window opacity slider, and split-pane right-click close menu (#58, #71, #73).
    - Added Notepad++ power-user utilities: status-bar EOL/encoding switchers, line operations (trim trailing whitespace, remove empty/blank/duplicate lines, sort), smart word highlighting, and scroll-position restore (#59, #70, #75, #81, #82; requested by @dareps in #55).
    - Added Outline quick-jump palette (`Ctrl+Shift+O`) for Markdown and Org-mode (#60, #78).
    - Added Helix selection-first modal editing preset (#62 / `1ae1d24`, #79; requested by @dareps in #52).
    - Added line bookmarks (`Ctrl+F2` / `F2` / `Shift+F2`) and Undo-safe log filtering (#63, #68, #69).
    - Thank you to @dareps for the feature requests in #52, #55, and #56.
  - **Reliability, data-loss & crash fixes**:
    - Capped DOCX XML decompression (64 MiB) and XLSX sheet preallocation, and gated oversized Spreadsheet/DOCX/CSV/RTF files (#83).
    - Guarded Save and Save All against silently overwriting externally modified files on disk (#84).
    - Made session writes crash-safe with atomic `ReplaceFileW`, failed-flush retry, `WM_ENDSESSION` flush, per-process multi-window session isolation, and hardened `write_file` fallbacks (#85, #86, #88, #93).
    - Fixed Win32 GDI/USER/Box handle leaks (#61), print `HGLOBAL` handle cleanup and `AbortDoc` on failed print jobs (#94), Quick Open IME composition guard and narrow-pane header/gate layout fixes (#87, #95), and the File Associations HKLM fallback and Jump List COM lock (#97).
  - **Performance & localization**:
    - Reduced the release binary size via OOXML DOCX deduplication and `opt-level = "z"` (#64).
    - Skipped per-keystroke newline scans when no bookmarks exist; cached word-highlight, status-bar, PDF/image, GlassSurface, non-glass Chrome, and gutter paint buffers, with zero-alloc gutter line numbers (#72, #80, #82, #89, #90, #91, #98).
    - Made Markdown, Org-mode, and syntax parsing linear-time, eliminating O(n^2) freeze paths (#96, #99, #100).
    - Completed full Simplified Chinese (`zh-CN`) localization and collision-free menu shortcuts across viewers, Explorer, Quick Open, dialogs, and modal modes, preserving classic Windows Notepad `Alt+R` Wrap around (#74, #76, #92).
- 2026-12-17 — 0.21.0:
  - **Flexible Multi-Pane Split View & Editable Markdown Live Preview**:
    - Added a 5-layout multi-pane split engine (`Columns`, `Rows`, `Grid (2x2)`, `BSP`, `Main + Stack`) supporting up to 4 panes, a toolbar `Columns2` split-view quick menu button, `View > Split view` submenu, multi-handle vertical/horizontal splitter dragging, Folder Pane `Display in split view >` context submenu, and pane-targeted drag-and-drop.
    - Fixed Markdown live preview split (`Ctrl+Alt+M`) so the left editor stays editable and focused while the right RichEdit preview updates live.
  - **Optional Smooth Scrolling (#43)**:
    - Added an opt-in *Settings > Smooth scrolling* toggle (disabled by default) using a cubic ease-out 8 ms interpolation timer for mouse-wheel scrolling across editor and preview panes, with clean cancellation on scrollbar drags, keyboard navigation, and tab switches.
  - **Opt-In Vim Modal Editing (#44)**:
    - Added an opt-in *Settings > Modal editing (Vim)* toggle (disabled by default) with `NORMAL`, `INSERT`, and `VISUAL` modes, core motions, insert entries, operators, visual yank/delete, full Undo/Redo integration, and a dynamic status bar mode indicator.
  - **Native Org-Mode (`.org`) Support (#45)**:
    - Added `.org` syntax highlighting, lossless outlining shortcuts (`Ctrl+Enter` / `Shift+Right` to cycle `TODO`/`DONE`, `Alt+Left`/`Alt+Right` to promote/demote headings, `Alt+Up`/`Alt+Down` to move lines), and rendered RichEdit preview with localized status text (in-buffer subtree folding deferred to keep Undo/Save 100% lossless).
  - **Windows 11 Mica, Split-View Drag, CJK Code Blocks & `zh-CN` Localization (#40, #41, #47)**:
    - Extended full-frame DWM margins for `Backdrop::Mica` so Mica renders cleanly in both Dark and Light modes instead of solid black, while keeping splitters and pane headers opaque.
    - Eliminated split-view divider drag ghosting with swept union-rect `RedrawWindow` invalidation.
    - Fixed CJK code block right-edge alignment in Markdown preview using RTF right-aligned tab stops.
    - Completed the Simplified Chinese (`zh-CN`) localization audit across toolbar buttons, View split items, Folder Pane menus, and Settings.
  - **Community Contributors**:
    - Thank you to @dareps for reporting #40 and #41 and suggesting #43, #44, and #45, and to @sch401 for reporting and contributing the `zh-CN` translations in #47.
- 2026-12-16 — 0.20.1:
  - **Installer**:
    - Upgraded Inno Setup to `7.2.0-preview-1` in `scripts/package.ps1` (with versioned `.tools\innosetup-<version>` caching) to fix clipped installer checkboxes on mixed-DPI multi-monitor setups (#38).
- 2026-12-16 — 0.20.0:
  - **Durable One-Click In-App Updater**:
    - Added a one-click **Update now** workflow in the update dialog (with a clickable **Open release page** link and **Later**, localized in English and `zh-CN`) that prompts to save modified tabs before starting.
    - Automatically detects per-user Inno Setup, all-users Inno Setup, or portable installations, downloads the matching x64 or ARM64 release asset exclusively from `https://github.com/nikkoxgonzales/RENotepad/`, and verifies `SHA256SUMS.txt` before applying the update.
    - Supports silent in-place per-user updates, elevated all-users installer updates, and atomic portable swaps with `.bak` backup and automatic rollback on failure, falling back across `pwsh`, `powershell`, `cmd`, and the default browser.
  - **Zero-Rate-Limit Update Check**:
    - Resolves the latest release tag via an HTTPS `HEAD` (falling back to `GET`) redirect check on `https://github.com/nikkoxgonzales/RENotepad/releases/latest` to avoid GitHub's 60 req/hr REST API rate limit on shared IPs, with automatic fallback to `api.github.com`.
  - **Documentation**:
    - Updated `README.md` with a language switcher and full coverage of v0.18.0 through v0.20.0 features.
    - Added a complete Simplified Chinese translation in `README.zh-CN.md`.
- 2026-12-16 — 0.19.1:
  - **Parser & Export Hardening**:
    - Prevented integer overflow in Markdown table natural and fitted column width calculations on huge cells or wide tables (#28).
    - Hardened SVG dimension parsing and style attribute inlining to reject non-finite dimensions or `viewBox` values, respect quoted `>` inside XML tags, and escape CSS quotes in inlined `style` attributes (#31).
    - Guarded Excel serial date conversion against extreme finite values to prevent `i64` calendar arithmetic overflow (#32).
    - Guarded PDF annotation saving against page index overflow, image pixel buffer overflow, and non-finite coordinates or page sizes (#33).
  - **Testing & UI Regression Coverage**:
    - Expanded unit tests for encoding detection, IPC payload framing, line editing, text search, undo history, session recovery, and split view geometry (#30, #34, #35).
    - Refreshed stale UI tests, fixed single-instance `WM_COPYDATA` forwarding for directories and existing files, and added `tests/ui/v18_features.ps1` covering v0.18/v0.19 features (#29).
- 2026-12-15 — 0.19.0:
  - **Windows 11 Mica & Acrylic Backdrop Rendering**:
    - Fixed Mica and Acrylic system backdrops so DWM materials genuinely show through the custom title bar, tab strip, menu bar, and status bar in both Dark and Light modes.
    - Added a 32-bit premultiplied BGRA DIB glass surface with `DrawThemeTextEx` composited text and Fluent glyph rendering so chrome text stays crisp over glass while keeping the editor client area opaque.
    - Reset `DwmExtendFrameIntoClientArea` margins cleanly when `Backdrop::None` is selected so classic opaque rendering and high-refresh repaint speed remain untouched.
  - **Cold Startup Optimizations**:
    - Delay-loaded non-startup viewer and dialog DLLs (`d2d1.dll`, `d3d11.dll`, `winhttp.dll`, `comdlg32.dll`, `oleaut32.dll`, WinRT) until first use.
    - Eliminated duplicate startup registry reads and 96-DPI chrome initialization, initialized popup menus and the folder-pane `SysTreeView32` lazily, and deferred shell recent-file notifications, folder-pane icon loading, and update checks until after the first frame.
    - Improved cold startup on Windows 11 release builds by 1.85x for small text files (157.8 ms to 85.1 ms) and 1.40x for 5 MB text files (220.0 ms to 156.6 ms).
  - **Documentation**:
    - Published Startup performance benchmarks (v0.18.0 vs v0.19.0) in `README.md`.
- 2026-12-15 — 0.18.0:
  - **Split-Screen Editing & Side-by-Side Markdown Live Preview**:
    - Added split-screen view for side-by-side editing and live Markdown preview alongside the editor.
  - **Simplified Chinese (zh-CN) Localization**:
    - Added Simplified Chinese (`zh-CN`) UI localization across menus, dialogs, and controls.
  - **Optional Autosave & Session Restore**:
    - Added optional autosave and session restore so open tabs and unsaved edits can be preserved across restarts.
  - **Single-Instance Explorer Tab Opening**:
    - Opening files from Windows Explorer now opens them as tabs in an existing RE:Notepad window.
  - **Optional Windows 11 Backdrop & Window Opacity**:
    - Added optional Windows 11 Mica/Acrylic backdrop effects and configurable window opacity.
  - **Tab List Dropdown**:
    - Added a tab list dropdown button next to the `+` new-tab button for switching quickly between open tabs.
  - **Compatibility & Bug Fixes**:
    - Loaded `windows.data.pdf.dll` dynamically at runtime for Windows 10 22H2 and LTSC compatibility.
    - Fixed premature wrapping of CJK and wide characters in Markdown code blocks.
    - Fixed SVG style inlining duplicate attributes and root size parsing.
    - Fixed Excel serial date midnight rounding rollover in the table viewer.
    - Fixed PDF `/CropBox` clipping against `/MediaBox` and parent `/Pages` inheritance.
- 2026-12-15 — 0.17.0:
  - **PDF Image & Transparent PNG Signature Upload**:
    - Added an **Image** button to the PDF toolbar opening the native file picker (*.png;*.jpg;*.jpeg;*.bmp;*.gif;*.webp) with WIC 32bpp RGBA decoding, clean downscaling, and full 8-bit alpha transparency.
    - Interactive selection frame with 4 corner resize handles: drag inside to move, drag any corner to resize preserving aspect ratio, and remove via Delete/Backspace, **Erase**, or **Undo** (Ctrl+Z).
    - Alpha-blended live preview on the 32bpp DIBSection, unsaved image compositing during printing, and lopdf persistence as /FlateDecode RGB Image XObjects with /FlateDecode DeviceGray /SMask soft-masks so transparent signatures render cleanly across Windows PDF, Edge, Chrome, Firefox, and Acrobat.
  - **PDF Editing Bug Fixes & Polish**:
    - Fixed coordinate mapping on rotated PDF pages (/Rotate 90/180/270) and non-zero /CropBox origins via a unified page-level CTM.
    - Handled indirect-array, single-stream, and missing /Contents plus inherited /Resources from parent /Pages nodes without clobbering existing page dictionaries.
    - Aligned text annotation baselines between live preview and saved PDFs, added WinAnsi (CP1252) literal escaping, fixed PDF Save As (.pdf filter/extension), wired Edit > Undo menu state for PDF edits, added adaptive narrow-window toolbar layout, and added tool/handle-aware Win32 cursors.
  - **About Dialog**:
    - Added a clickable GitHub repository link (https://github.com/nikkoxgonzales/RENotepad) styled with Fluent hyperlink colors for both Dark and Light modes, opening via ShellExecuteW.
- 2026-12-15 — 0.16.0:
  - **Basic PDF editing (Firefox-style annotations, backed by `lopdf`)**:
    - Added a native PDF toolbar with **Hand**, **Text** (inline text box), **Draw** (freehand ink), **Highlight** (multiply-blended translucent marker), **Erase**, 4 color swatches, **Undo** (`Ctrl+Z`), **Save** (`Ctrl+S` / `Ctrl+Shift+S`), and **Print** (`Ctrl+P`).
    - Saves annotations back into the PDF file as an isolated `q ... Q` content stream via `lopdf` without altering original page streams, with modified-tab indicators and close prompts.
  - **Universal Printing (built-in Windows Print dialog)**:
    - `File > Print` (`Ctrl+P`) now prints **PDFs** (with page range selection and live unsaved annotations), **pictures** (PNG/JPEG/BMP/GIF/WebP/TIFF/ICO/SVG composited on white paper and scaled proportionally), and **text**.
  - **Roadmap**: Added macOS and Linux (coming soon) to `README.md`.
- 2026-12-15 — 0.15.4:
  - **Smart PowerShell & CMD installer/updater (`install.ps1`, `install.cmd`)**:
    - One-line install and in-place update commands added to the top of `README.md` for PowerShell (`pwsh` / Windows PowerShell) and Command Prompt (`cmd`).
    - Auto-detects x64/ARM64 and existing installations, resolves the latest release without GitHub API rate limits, verifies `SHA256SUMS.txt`, skips download when already up to date, and adds the install directory to user `PATH`.
  - **Copy cleanup**: Removed em-dashes from the About dialog (`src/dialogs.rs`) and `README.md`, and refreshed `docs/screenshots/about.png`.
- 2026-12-15 — 0.15.3:
  - **About dialog & README polish**:
    - Updated the About dialog (src/dialogs.rs) to position RE:Notepad as an improved, native Win32 Notepad rebuilt in Rust and removed tool mentions.
    - Updated README.md to highlight the improved Notepad positioning and native viewers, updated binary footprint figures to ~1.9 MB, and kept a single REA credit at the bottom under Credits.
    - Refreshed docs/screenshots/about.png.
- 2026-12-15 — 0.15.2:
  - **Viewer performance & backend optimizations**:
    - Flat-arena `SheetData` storage for CSV/TSV/ZIP/spreadsheets (2.02× faster 13.4 MB CSV open, -33.7% peak memory, 1.8× faster page stepping) and lazy per-sheet `.xlsx`/`.ods` loading on tab click.
    - Direct-to-DIB WIC raster decoding (-43.5% peak memory on 6000×4000 JPEG), cached tiled transparency checkerboard brush (2.5–3.4× faster zoom steps), and thread-local Direct2D SVG context reuse (5.54× faster SVG open).
    - Proportional RTF buffer pre-allocation and malformed table row/column caps in the DOCX viewer.
  - **Viewer UX & visual polish**:
    - Table viewer: click-to-sort column headers with hover tint and sort chevrons, `Ctrl+F` live quick-filter bar with match counts and `Esc` to close, `Ctrl+C` row copy, and bottom sheet-switcher overflow scroll buttons.
    - PDF viewer: cursor-anchored `Ctrl+Wheel` zoom and subtle 2-layer page drop shadow in Dark and Light modes.
    - Image/SVG viewer: wired `Ctrl++`/`Ctrl+-`/`Ctrl+0` zoom controls and live Dark/Light retheming.
    - RichEdit previews (Markdown & DOCX): centered 920 px max reading column on wide monitors and preserved margins across theme toggles.
  - Added **Viewer showcase** gallery and **Viewer benchmarks** section to `README.md`.
- 2026-12-14 — 0.15.1:
  - **Table viewer UI polish (`.csv`, `.tsv`, `.xlsx`/`.xls`/`.xlsb`/`.ods`, `.zip`)**:
    - Subclassed and custom-painted `SysHeader32` (`WM_PAINT`, `WM_PRINTCLIENT`, `HDM_LAYOUT`) with a 30 px DPI-scaled header bar matching the sidebar header, readable semibold text (`#E4E4E4` dark / `#1F1F1F` light), subtle surface fill (`#252526` dark / `#F3F3F3` light), column separators, and a crisp bottom hairline — fixing unreadable dark-on-dark column headers in Dark Mode.
    - Removed `LVS_EX_GRIDLINES` completely and switched to `NM_CUSTOMDRAW` for subtle theme-aware row dividers (`#2C2C2C` dark / `#E8E8E8` light), gentle alternating row tinting on populated rows only, and clean empty-canvas fill below the last row (eliminating bright white gridlines and trailing vertical column rules).
    - Increased row height to 28 px logical (DPI-scaled) with 12 px horizontal cell padding for left-aligned text and right-aligned numeric columns, and polished the bottom sheet-switcher bar styling in both Dark and Light modes.
  - Visually verified all 9 native viewer formats (`.csv`, `.tsv`, `.xlsx`, `.zip`, `.pdf`, `.rtf`, `.docx`, `.png`, `.svg`) in both Dark and Light modes.
- 2026-12-14 — 0.15.0:
  - Native Document & Media Viewing (all phases) with zero WebView2, Electron, or external PDF DLLs:
    - **PDF viewer (`.pdf`)**: built on Windows 10/11 `Windows.Data.Pdf` + Win32 COM `PdfCreateRenderer` (`IPdfRendererNative::RenderPageToDeviceContext`) directly into Direct2D, with vertical scrolling, crisp >400% zoom, Fit width (`Ctrl+0` / `W`) & Fit page (`F` / `P`), password prompt for protected PDFs, and `Page X of Y` in the status bar.
    - **Virtual Table viewer (`.csv`, `.tsv`)**: native Win32 virtual `SysListView32` (`LVS_OWNERDATA`) with delimiter auto-detection (`,`, `;`, tab), right-aligned numeric columns, dark/light custom-drawn headers & alternating rows, DPI scaling, and live **Table ↔ Raw text** toggle.
    - **RTF viewer (`.rtf`)**: native RichEdit streaming (`EM_STREAMIN` / `SF_RTF`) with live **Preview ↔ Raw text** toggle.
    - **Spreadsheets (`.xlsx`, `.xls`, `.xlsb`, `.ods`)**: pure-Rust `calamine` feeding the virtual `SysListView32` table viewer with a compact themed bottom sheet-switcher bar.
    - **Word (`.docx`)**: pure-Rust `docx-lite` streaming headings, bold/italic/underline runs, lists, and tables directly into RE:Notepad's existing RichEdit preview.
    - **ZIP Archive Peek (`.zip`)**: pure-Rust `zip` listing archive entries (name/path, uncompressed size, compressed size, ratio, modified date) in the virtual `SysListView32` table viewer.
- 2026-12-14 — 0.14.3:
  - Left sidebar UX overhaul: added a compact 28px custom-painted sidebar header
    with root folder title and quick action buttons (New file, New folder,
    Collapse all, More menu), and flattened root children directly under the
    header with top-level expand chevrons (TVS_LINESATROOT).
  - Prompt-first New file / New folder using the Windows 11 content dialog with
    live filename validation: cancelling leaves no stray files on disk, and
    creating a file opens it immediately in a tab.
  - Modernized sidebar interactions: single-click to open files and toggle
    folders, Ctrl+B to toggle sidebar visibility, Ctrl+Shift+E to focus the
    sidebar without hiding it (with status feedback on narrow windows), hover
    tooltips for clipped paths/symlinks (TVS_INFOTIP), always-visible toolbar
    sidebar toggle button, Copy relative path, View › Reveal active file in
    pane, in-place folder rename preserving expanded subtrees, and splitter
    hover accent highlight, double-click width reset, and drag-to-collapse.
- 2026-12-14 — 0.14.2:
  - Fixed jittery left sidebar resizing by replacing sequential MoveWindow calls
    with an atomic BeginDeferWindowPos / DeferWindowPos / EndDeferWindowPos
    transaction and SWP_NOCOPYBITS on the editor/gutter/viewer panes during drag.
  - Tracked exact physical pixel width during splitter drags (avoiding 96-DPI
    round-trip quantization jumps and redundant vertical-move layouts), invalidated
    only the splitter strip, and skipped top-chrome repaints when 
cPaint is below
    the tab/menu bar.
- 2026-12-14 — 0.14.1:
  - Non-blocking in-tab binary & non-text file gate (VS Code style): opening
    archives, Office documents (`.xlsx`, `.docx`, `.pptx`, `.pdf`), executables
    (`.exe`, `.dll`), media, fonts, databases, or sniffed binary files now shows
    a centered confirmation card with **Open as text** (read-only, syntax
    highlighting off), **View hex** (instant 64 KB read-only hex+ASCII preview),
    and **Close tab**.
  - Smart 8 KB prefix sniffing accurately distinguishes UTF-16 LE/BE (with or
    without BOM), UTF-8 multibyte text, and ANSI escape logs from binary files,
    and blocks `Ctrl+S` on read-only binary/hex views to prevent file corruption.
- 2026-12-14 — 0.14.0:
  - Built-in image viewer for PNG, JPEG, GIF, BMP, ICO, TIFF, WebP/HEIF/AVIF
    (via Windows WIC) and SVG/SVGZ (via Direct2D with CSS `<style>` inlining),
    complete with checkerboard transparency, zoom/pan, and a menu-bar toggle to
    inspect SVG source (*View code*) or raster hex/ASCII (*View hex*).
  - Non-blocking in-tab large-file gate: files above 10 MB show a centered
    confirmation screen before loading, and open with syntax highlighting and
    JSON auto-formatting turned off to keep large files responsive.
  - Flexible file associations (*Settings › File associations...*) with live
    Default/Registered/Off status for 17 built-in extensions plus custom
    extensions (`.rs`, `.py`, `.ps1`, `.env`, etc.) registered per-user without
    admin rights, paired with a subtle *Set as default* menu-bar button that
    hides automatically once `.txt` is assigned to RENotepad.
  - Taskbar Jump List *Recent* history fix using `SHARD_APPIDINFOLINK` so
    recently opened files appear in the taskbar Jump List regardless of file
    extension or `.txt` default handler.
  - Line numbers gutter and folder pane are now enabled by default.
- 2026-12-14 — 0.13.2:
  - Line numbers gutter (*View › Line numbers*) with a persistent quick toggle
    button in the menu bar. Auto-sizes to the file's digit count, scales with
    editor zoom and DPI, handles word wrap cleanly, highlights the active line,
    and jumps to a line when clicked.
- 2026-12-14 — 0.13.1:
  - Subtle update notifications: when a newer release is available on startup,
    a small accent dot appears on the settings gear instead of a status-bar
    banner. Opening Settings clears the gear dot for the rest of the session
    (until restart), while *Check for updates* keeps a matching dot.
- 2026-12-14 — 0.13.0:
  - Syntax colors for code and markup files: YAML, XML, Python, Rust,
    JavaScript/TypeScript, C/C++, C#, Java, Go, Shell/PowerShell, SQL, CSS,
    and HTML join JSON, `.env`, INI, TOML, and `.properties` under
    *View › Syntax colors*, backed by a cached line lexer and reusable paint
    buffers so large files stay fast.
  - Quick Open (`Ctrl+Shift+P` or *File › Quick open*): fuzzy-search and
    open any file in the active folder pane root (or the current file's
    folder) with a theme-aware dark/light picker.
  - External file change detection on window focus (prompts to reload or keep
    your edits when a file changes on disk) and *View › Follow tail* to
    auto-reload and track appended log files.
  - Native Windows ARM64 releases (`RENotepad-0.13.0-arm64-setup.exe` and
    portable zip) alongside x64, plus a Scoop/Winget manifest generator and
    published Code signing policy.
- 2026-12-10 — 0.12.1:
  - Colored files (JSON, `.env`, INI, TOML) no longer flicker. Before, each
    repaint first cleared part of the editor to the background color for a
    moment, which showed as a flash, most on fast (120 Hz and up) monitors.
  - Colored files feel faster, most with word wrap on and in a tall window.
    The arrow keys and a click no longer repaint the text around the caret,
    a typed character repaints only its own lines (before: down to the
    bottom of the window), selecting with the mouse repaints only the part
    that changed, and a key that scrolls repaints only the new line. An
    arrow key in a colored file now costs about what it costs in a plain
    file.
- 2026-12-10 — 0.12.0:
  - Colors for `.env` and INI files. In `.env` files (`.env`, `.env.local`,
    `.env.production`, `prod.env`…), names, `export`, quoted values,
    `${VAR}` references and `#` comments each get a color. INI files (`.ini`,
    `.cfg`, `.conf`, `.inf`, `.editorconfig`, `.gitconfig`, `.npmrc`) show
    `[sections]`, keys, quoted values, numbers, `true` / `yes` / `on` and
    comments. TOML files and Cargo.lock get tables, keys, strings, numbers
    and dates, and Java `.properties` files get keys and comments.
    *View › Syntax colors* turns them off with the JSON colors.
  - Code blocks marked `ini`, `toml`, `env` or `properties` in the Markdown
    preview get the same colors as the editor.
  - A colored line with a tab in the middle (for example `key<Tab>= value`)
    no longer shows plain when no line on the screen starts with a tab.
- 2026-12-10 — 0.11.0:
  - Colors for JSON files. Keys, text, numbers, `true` / `false` / `null`
    and comments each get a color, in dark and light mode. This works for
    `.json`, `.jsonc`, `.json5`, `.jsonl`, `.ndjson`, `.geojson`, `.har`,
    `.webmanifest` and `.babelrc`-style files. Big files stay fast, because
    only the lines on the screen get colors. Turn it off with
    *View › Syntax colors*. Other files, Windows high contrast and printing
    stay plain.
  - The margin around the text no longer disappears after a switch between
    dark and light mode.
  - A file with a NUL (zero) byte no longer shows only the text before it.
    Each NUL opens as a space, so a save no longer cuts the file short.
  - When a save cannot write the file (for example, a full disk), the old file
    stays as it was and you see the error.
  - Two quick presses of Left or Right in the menu bar now move two menus.
  - Find and Replace no longer changes the text of a tab that shows its
    Markdown preview.
  - In the Markdown preview, `&nbsp;` keeps its space, and a blank line in a
    folded (`>`) front matter value no longer adds an extra line.
- 2026-12-10 — 0.10.0:
  - The folder pane follows the file you open. When the tree shows a folder
    that the app picked from an open file, opening a file in another folder
    moves the tree to that folder and shows the file in bold. A folder you
    picked yourself (*File › Open folder*, a folder on the command line,
    *Set as root*) stays where it is. A saved root with no kind counts as
    automatic.
- 2026-11-28 — 0.9.0:
  - A minified `.json` file opens formatted, with a two-space indent. The tab
    is not marked as changed. A save writes the formatted text. Turn it off in
    the gear menu: *Format minified JSON files on open*.
  - Edit › Format JSON (Shift+Alt+F) formats any JSON text as one undo step.
    In text that is not JSON, the caret goes to the error.
  - The installer lists RE:Notepad for `.jsonl` and `.ndjson` files too.
- 2026-11-28 — 0.8.0:
  - Undo and redo now have many levels (Ctrl+Z, Ctrl+Y or Ctrl+Shift+Z).
    Undo back to the last save clears the unsaved dot.
  - Faster with word wrap on. Undo on a 500 KB file takes about 10 ms instead
    of up to 235 ms. Delete takes about 4 ms instead of 85 ms. Word wrap on a
    500 KB line takes 0.3 s instead of 4.5 s.
  - Tab and Shift+Tab indent and outdent the selected lines. In a file indented
    with spaces, Tab types spaces.
  - Ctrl+D duplicates the line at the caret or the selected lines.
  - The bracket at the caret and its partner get a box: `()`, `[]`, `{}`.
- 2026-11-28 — 0.7.3:
  - The folder pane button at the left of the menu bar now hides when no
    folder is open and the tab has no saved file. A click there could only ask
    for a folder, which File › Open folder already does.
- 2026-11-28 — 0.7.2:
  - Faster: a 5 MB file opens about 1.5x faster, the app starts about 10%
    faster, and a Markdown preview with a large picture shows about 2.6x faster.
    The README's Performance section has the numbers.
  - A file opened just before you close the app, or printed with `/P`, now
    still reaches Windows' recent list and the taskbar jump list.
  - Opening a file that is already open moves it to the top of Windows' recent
    list and the jump list too, not only of File › Recent files.
- 2026-11-28 — 0.7.1:
  - Markdown preview: a word with an accent or a non-Latin letter before a dot
    (`Café.`) closed the app. It now shows.
  - `<details open>` starts open, as on GitHub. A click closes it.
  - A `<pre>` with no `</pre>` now shows the rest of the file, not nothing.
  - Deep nesting in front matter, a huge `<ol start>`, a huge picture size or
    a long run of `&` can no longer close or freeze the app.
  - A list that starts at 0 inside another list shows `0.`, not `.`.
  - A `<details>` in a table cell no longer opens a closed block around the table.
  - After Save As to another folder, the preview shows the pictures of the new
    folder. Opening a file resets the open or closed state of its `<details>`.

- 2026-11-28 — 0.7.0:
  - The Markdown preview looks like GitHub's rendering: GitHub's colors, sizes
    and spacing, underlined h1 and h2, quote bars, code blocks with syntax
    colors, bordered tables, and nested lists numbered 1, i, a.
  - Front matter shows as a table of keys and values, as on GitHub.
  - Alerts (`> [!NOTE]`, `[!TIP]`, `[!IMPORTANT]`, `[!WARNING]`, `[!CAUTION]`),
    footnotes, `:emoji:` codes and bare `www.` / `https://` / email links.
  - The HTML that GitHub keeps: alignment, `<img>`, `<details>` that open on a
    click, `<kbd>`, `<sub>`, `<sup>`, `<mark>` and more. Other tags go and
    keep their text. `<script>` and `<style>` show as text.
  - Images from files on your PC show in the preview. Web images show their
    alt text: the preview loads nothing from the internet.

- 2026-11-27 — 0.6.1:
  - Markdown preview: front matter at the top of a file (YAML between `---`
    lines, or TOML between `+++` lines) shows as a block of its own text. Before,
    it showed as a rule and a heading.
  - Inline code in a heading has the size of the heading, and its gray box
    no longer reaches above or below the line.
  - A heading as the first line of a list item (`- # Title`) keeps its bullet
    on the same line.
  - An image whose alt text starts with code or emphasis shows its label
    correctly.

- 2026-11-27 — 0.6.0:
  - **Folder pane:** a tree of one folder at the left of the window, off until
    you turn it on (*File › Open folder*, *View › Folder pane*, the button at
    the left of the menu bar, Ctrl+Shift+E, or a folder on the command line).
    Open files as tabs, see changes on disk at once, and make, rename, delete
    (to the Recycle Bin) or reveal files from the right-click menu.
  - New screenshots.

- 2026-11-27 — 0.5.1:
  - The Markdown preview and the status bar paint correctly when you make the
    window larger.
  - A preview link to a network path (`//server/share/file.md`) does nothing:
    a click could send your Windows sign-in to that server.
  - *File › Recent files*: a file on an unplugged drive keeps its entry, and
    opening a file that is already open moves it to the top.
  - Setup offers to bring over Notepad's pinned files only once, also when you
    leave the box unchecked.
- 2026-11-27 — 0.5.0:
  - Markdown preview: a *Preview* button for `.md` files, also *View › Markdown
    preview* (Ctrl+Shift+M).
  - *File › Recent files*: the last 10 files, seeded once from Notepad's
    recent files.
  - Fixed a crash when typing with the cursor scrolled out of view (word wrap on).
- 2026-10-13 — 0.4.0:
  - Brings over the files pinned to Notepad's taskbar jump list: offered by the
    installer, and *Settings › Import pinned files from Notepad*. Pins to files
    that no longer exist are skipped.
  - *File › Pin to jump list* pins the open file, even with Windows' recent
    items turned off.
  - RENotepad has its own taskbar identity, so its jump list stays the same
    across updates. If you pinned 0.3.0 to the taskbar, unpin it and pin it again.
