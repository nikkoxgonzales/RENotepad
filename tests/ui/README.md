# UI tests

Scripts that drive the real exe without stealing focus. The exe starts
**hidden** and is driven only through window messages: `WM_COMMAND` for menu
commands, `WM_SETTEXT` / `EM_REPLACESEL` for typing, posted mouse messages for
the tab strip, a posted `WM_SYSCHAR` for Alt+letter. Nothing is sent as real
keystrokes, so whatever you're working in is never touched.

When a check needs real layout or pixels, `Show-Ghost` (in `lib.ps1`) shows the
window at 1/255 opacity, click-through, without a taskbar button and without
activating it, and `Snap` captures it with `PrintWindow`. A window moved off
every monitor doesn't work: DWM skips it and the capture comes out blank.

| Script | What it checks |
|---|---|
| `smoke.ps1` | Find (Down, wrap-around, Alt+R label mnemonic, closing Find under its "Cannot find" box), Replace All, Go To (and its refused-line box); Win11 dialogs disable and dim the owner; 16 px text inset, also after zoom; scrollbars only when there's something to scroll; tabs (Ctrl+N, Ctrl+Tab, `+` button, middle-click close, the save prompt, close-window prompt); settings written on close. Exits 1 on any FAIL. |
| `preview.ps1` | Markdown preview: the menu item and the menu-bar button show it, the text renders, editing commands do nothing, Esc goes back, each tab keeps its mode across tab switches, theme and zoom changes keep it, and a relative `.md` link opens a tab. Saves two screenshots beside its test files. |
| `menus.ps1` | Alt+F opens File (22 items; Edit 24, View 16, gear 19), Left/Right walk the menu bar and wrap to the gear, Esc closes. A real popup menu has to open, so one flashes near the top-left of the screen for about a second. It still never takes focus. |
| `preview_scroll.ps1` | Issue #126 on a Markdown file with the issue's English and Chinese tables: each CJK cell is on one line (`EM_GETLINE`), the preview has 32 px padding above and under its text (`EM_GETRECT`), a mark painted into that padding is gone after one scroll step and the top padding is clean after scrolling down and back up (plain and smooth wheel), and at the end the code block ends just above a clean bottom padding. It captures with `BitBlt` from the control's DC, because `PrintWindow` paints the window again and never shows stale pixels. `-ShotDir dir` saves dark and light screenshots at the top and the end. Exits 1 on any FAIL. |
| `toolbar.ps1` | Issues #124 and #125 through `WM_CHROME_TIP` (`WM_APP+62`, `test_chrome_tip` in `src/app/mod.rs`), which hovers a chrome button and answers its tooltip in a global atom: the tooltip window and its tool exist, each tab-strip and menu-bar button has an English and a Chinese tooltip, *Settings › Toolbar buttons* hides and shows Pin, Line numbers and Split view one at a time, *View › Line numbers* still works with its button hidden, and the choice is saved and kept after a restart. The real tooltip popup needs a real cursor, so it never shows. Exits 1 on any FAIL. |
| `shot.ps1` | Screenshot only (`-Out file.png [-Height N] [-Light] [-Tabs N] [-Lines N] [-Dialog save\|goto\|about] [-File notes.txt [-Preview] [-Pane]]`), cropped to the visible window. The README screenshots in `docs/screenshots/` are made with it. The Markdown pair uses `-Tabs 1 -Height 860 -File docs/screenshots/weekend.md [-Preview]`. `-Dialog` composes the dialog over the window darkened the way the app dims it, with DWM's rounded corners and border drawn in, since `PrintWindow` sees neither. |
| `update.ps1` | Needs the internet. The startup update check stays quiet (no dialog, a clickable status-bar notice); clicking the notice and *Settings › Check for updates* both answer with a dialog; a repo with no release says so. Uses `RENOTEPAD_UPDATE_REPO` to point the check at other repos. |
| `pins.ps1` | Jump list pins, on made-up jump lists only (`RENOTEPAD_PINS_FROM` / `RENOTEPAD_PINS_TO`). The import brings files over in order and skips one that was since deleted; a second import adds nothing; the source list is left alone. `/PinToJumpList` pins a file, says so when it's already pinned, and won't pin a missing file. `/ToggleJumpListPin` unpins a pinned file and pins it again; `/ListJumpListPins` writes the pins to stdout. *File › Pin to jump list* pins the open file, and the gear menu import answers with a dialog. It cleans up both test lists. |
| `installer.ps1` | The built setup (`dist\`), end to end and isolated (registry under `HKCU\Software\RENotepad.Test.Setup.<n>`, app and shortcuts in a temp folder): an upgrade over an Inno Setup install, pins imported once from a made-up list, shortcut and ProgID app ID, a reinstall over a running copy, and `RENotepad.exe /Uninstall /VERYSILENT` deleting itself and every key. Runs also where RENotepad is installed. |
| `recent.ps1` | *File › Recent files*: the first-start import from a made-up jump list (own entry stays on top, a deleted file is skipped, a second start imports nothing), opening from the list, a missing entry removed when picked, and Clear. |
| `repaint.ps1` | How much of a colored editor each action repaints (word wrap on, a tall window): arrow keys, typing, a drag step, keys that scroll. A marker color drawn over the editor shows which pixels the app painted again. A sampler sees no frame with a text line bare while keys go in, and after each case the pixels equal a full repaint. Exits 1 on any FAIL. |
| `json.ps1` | A minified `.json` opens formatted and not changed, Format JSON is one undo step, text that is not JSON and `.jsonl` stay as they are, the gear setting turns it off. Exits 1 on any FAIL. |
| `editing.ps1` | Multi-level undo and redo, Ctrl+D, Tab on lines and Tab as spaces, undo kept across a word wrap toggle. Exits 1 on any FAIL. |
| `scrollbars.ps1` | Word wrap and a 1 px height sweep while typing: the app survives and the vertical bar shows exactly when needed. |
| `image_viewer.ps1` | An image opens in `RENotepadImageView`; an SVG toggles between the picture and its XML code. |
| `pdf_ribbon.ps1` | The PDF ribbon through mouse messages and `WM_PDF_CMD` (`test_cmd` in `src/pdf_view.rs`) on a generated two-page PDF: Next/Previous page, ribbon clicks for Draw, stroke, palette, Arrow and Rectangle, ink and shape drags, an 18 pt text, undo and redo from the ribbon and the Edit menu, the eraser (outline only) and its undo, the ribbon scrolling in a narrow window (wheel and arrows), Save (checks the content stream of the saved file) and the unsaved mark in the title. `-ShotDir dir` saves dark, light and narrow-window screenshots. Exits 1 on any FAIL. |
| `image_edit.ps1` | The image editor through mouse messages and `WM_IMAGE_CMD` (`test_cmd` in `src/image_view/editor.rs`): starts in the hand tool, pencil, select and Delete to transparent, undo and redo, rectangle and fill, crop, resize, Save in place (checks the file's pixels), and the close prompt for an unsaved image. `-ShotDir dir` saves dark, light and narrow-window (scrolled ribbon) screenshots. Exits 1 on any FAIL. |
| `image_layers.ps1` | The image editor's layers through mouse clicks on the ribbon's Layers button and the Layers panel (the points come from `WM_IMAGE_CMD` 32, so the real hit testing runs): the panel is closed at the start, + adds a layer, the pencil draws on it, the eye hides and shows it (a hidden layer takes no paint), undo and redo of the eye, opacity 50 %, Merge down and its undo, Delete layer and its undo, Move down and up, the x closes the panel, and Save flattens the visible layers (checks the file's pixels). `-ShotDir dir` saves dark, light and narrow-window screenshots of the open panel. Exits 1 on any FAIL. |
| `jumplist.ps1` | Jump list helper for `pins.ps1` and `installer.ps1`: pin, read, clear, and the list file name. |
| `lib.ps1` | Shared helpers: window lookup, message helpers, `Show-Ghost`, `Snap`. It also points the app at the test key `HKCU\Software\RENotepad.Test` (`RENOTEPAD_KEY`) and at a jump list that does not exist for the recent-files import (`RENOTEPAD_PINS_FROM`). |
| `status_and_menus.ps1` | The 6 status bar parts on image, new image, PDF, CSV, text and large-file-gate tabs through `WM_STATUS_PART` (`WM_APP+60`, which part takes a click) and the bar text; on a PDF tab a click on the page part and Ctrl+G open Go to page, a click on zoom toggles 100 % and Fit width, Ctrl+0 is 100 %, *View > Fit to window* and *File > Properties*; *File > New image* makes an unsaved PNG tab. Exits 1 on any FAIL. `-ShotDir dir` saves dark and light screenshots. It does not touch New image from clipboard, Paste as new layer, Reveal in File Explorer or Print, because they change the clipboard or open a visible window. |
| `folder_filter.ps1` | Folder pane filter: the box shows with the pane and an empty box makes no filter view; typing narrows to matching files of all subfolders (names first, case-insensitive, path matches, no `.git` or `node_modules`); no match and the 200-row cap show their note; Down, Enter and *Open* act on the results; Esc clears and the tree comes back with its expanded folders. Exits 1 on any FAIL. |
| `session_draft.ps1` | An unsaved draft that the last session brought back stays: a start with another file opens it in a tab of its own, and undo in the draft keeps its unsaved mark. Exits 1 on any FAIL. |
| `viewer_save.ps1` | Save never damages the file of a viewer tab. Throwaway XLSX, XLS, ODS, DOCX, ZIP, CSV, RTF, PDF, SVG, GIF, WebP, TIFF, ICO, HEIC, broken image and binary files are hashed before and after Save, Save all, Save As, Save in a split view, the Save button of the close question, autosave and close, a session restore, the large file card, a file cut short, `/A` and `/W`, and the hex view. Real edits of text, CSV, RTF and SVG text still save. `-Only XLSX` runs one kind. Exits 1 on any FAIL. |
| `viewer_reload.ps1` | Another program changes the file of a viewer tab: Reload keeps the viewer (or the raw text or hex view) and shows the new content, a file that is broken on Reload keeps the old view, and Save after each writes nothing over the file. Exits 1 on any FAIL. |
| `viewer_lib.ps1` | Helpers for the three scripts above: test files, which view shows, dialogs, clean-up. They use a test key of their own (`HKCU\Software\RENotepad.Test.Viewer<pid>`), so another UI script can run at the same time. |
| `v18_features.ps1` | v0.18/v0.19 regression suite (hidden/ghost only): tab list dropdown menu, single-instance `WM_COPYDATA` tab forwarding, autosave/session restore round-trip, `zh-CN` language switch, Markdown live split and side-by-side tab split toggles, and Windows 11 Mica/Acrylic backdrop + window opacity toggles. |

```sh
cargo build && pwsh tests/ui/smoke.ps1 && pwsh tests/ui/menus.ps1
pwsh tests/ui/smoke.ps1 -Exe target\release\RENotepad.exe   # release too
```

Limits:
- **Hover highlights can't be captured.** The app asks Windows to report when the
  mouse leaves; with no real cursor over the ghost, that report arrives at once
  and the highlight clears before the capture.
- The app under test writes only the test key `HKCU\Software\RENotepad.Test`.
  `lib.ps1` deletes it when a script starts, and smoke, scrollbars and recent
  delete it at the end. A run killed outright can leave it behind.
- Windows 11 dialogs over a ghost are ghosts too: same opacity, click-through,
  never activated. So dialogs opened after `Show-Ghost` never appear on
  screen. The Find dialog (a classic one) still flashes for a moment.
