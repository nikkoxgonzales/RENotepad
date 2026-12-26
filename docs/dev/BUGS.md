# Bugs, rules and tests

A page for developers. It joins each fixed bug to the rule that it broke, and each rule
to a test. A property test runs a rule on many generated inputs and prints the seed and the
smallest input that fails. **A property test is not a proof.** The proofs are in `proofs/`,
and its README says how far each one goes.

The tests are in `src/invariants.rs`, `src/invariants/` and `src/ngram/props.rs`.

## Rules

| Rule | What is always true | Test |
|---|---|---|
| T1 | An edit command leaves the selection in the text, not in a surrogate pair or a CR LF | `prop_an_edit_command_leaves_the_selection_on_whole_characters`, `prop_word_delete_takes_whole_characters_and_at_most_one_break`, `prop_org_commands_go_round_and_keep_the_caret_in_the_line`, `prop_lines_indent_outdent_duplicate_and_brackets` |
| T2 | CR LF, LF and CR each end one line, in every part of the app | `prop_line_and_column_agree_with_the_rows`, `prop_line_break_conversion_changes_only_the_breaks`, `prop_a_heading_of_the_outline_is_on_its_line`, `prop_a_regex_knows_the_line_ends_of_each_file`, `prop_indent_detection_is_the_same_for_lf_and_crlf` |
| T3 | Undo then redo gives the same text, and the saved mark is true only for the saved text | `prop_undo_redo_algebraic_roundtrip`, `prop_undo_coalescing_roundtrip`, `prop_a_diff_is_small_and_gives_the_new_text` |
| T4 | A line command equals the same command on a list of rows | `prop_line_filters_equal_the_same_filter_on_a_list_of_rows`, `prop_moving_lines_down_then_up_gives_the_text_back`, `prop_convert_indentation_keeps_columns_and_content`, `prop_a_log_filter_keeps_exactly_the_chosen_rows` |
| T5 | A bookmark follows its row, also in undo and redo | `prop_a_bookmark_follows_its_row`, `prop_bookmarks_survive_any_edit` |
| T6 | A mark in the editor (arrow, tab, space, bracket, same word) belongs to the right characters | `prop_arrows_are_full_runs_only`, `prop_whitespace_marks_lie_side_by_side`, `prop_brackets_match_both_ways`, `prop_smart_word_hits_are_the_whole_words`, `prop_an_edit_moves_the_marks_with_their_text`, `each_mark_lies_where_the_control_shows_its_text` |
| T7 | Format JSON changes only white space | `prop_json_format_equals_a_second_printer`, `prop_json_format_idempotent_and_safe` |
| F1 | Find ranges are in order, in the text, and never overlap; Count, Replace all and Find next see the same matches | `prop_plain_find_count_and_replace_equal_the_standard_library`, `prop_regex_count_and_replace_equal_the_library`, `prop_replace_changes_what_find_selects_and_nothing_else`, `prop_whole_word_takes_the_words_that_stand_alone`, `prop_the_place_is_the_match_that_find_next_takes`, `prop_the_marks_are_the_matches_of_count_and_find_next`, `prop_an_empty_match_has_no_mark` |
| F2 | Find with wrap around finds a match from each place, when there is one | `prop_wrap_around_finds_a_match_from_each_place`, `prop_find_next_with_an_empty_match_moves_on` |
| F3 | In the selection: only whole matches in it, with the true line edges | `prop_a_search_in_the_selection_counts_what_lies_in_it`, `prop_a_match_that_leaves_the_selection_is_not_replaced`, `prop_a_selection_search_equals_a_try_at_each_place`, `prop_find_next_in_the_selection_stays_in_it` |
| F4 | A regex never cuts a line break, and an escape decodes to one text | `prop_an_empty_match_never_cuts_a_line_break`, `prop_an_escaped_search_text_decodes_to_itself` |
| F5 | Find in files goes to each match of a plain search | `prop_find_in_files_goes_to_each_match_of_a_plain_search` |
| E1 | Read then save gives the same bytes | `prop_encoding_roundtrip_and_bom_detection`, `prop_utf16_files_keep_each_byte`, `prop_a_file_keeps_its_bytes_when_it_is_read_and_saved`, `prop_any_bytes_open` |
| E2 | No letter is lost without a question | `prop_an_ansi_save_without_a_question_loses_no_letter` |
| S1 | Unsaved work asks or comes back | `prop_each_draft_of_a_dead_window_comes_back_one_time`, UI scripts |
| S2 | The session, the settings lists and sent files come back equal; damaged data is safe | `prop_a_session_comes_back_equal`, `prop_a_damaged_session_is_safe_or_nothing`, `prop_a_kept_field_is_one_line_and_comes_back`, `prop_files_sent_to_the_open_window_arrive_whole_or_not_at_all`, `prop_the_command_line_gives_back_its_files`, `prop_splitter_places_come_back_from_the_session`, `prop_the_utf8_length_equals_the_encoded_length` |
| S3 | Save writes only what the user sees as the text of this file | UI scripts |
| S4 | Two windows that save settings never undo each other | `settings.rs`: a_save_writes_only_what_this_window_changed, two_windows_keep_the_searches_of_both |
| P1 | Split panes show 2 to 4 living tabs, each one time, and the active pane shows the active tab | `prop_panes_show_living_tabs_after_any_step`, `prop_a_reopened_tab_gets_one_pane_and_the_others_stay`, `prop_tab_places_follow_a_moved_tab` |
| P2 | Rectangles never overlap and never leave the window | `prop_panes_and_splitters_tile_the_area`, `prop_pane_header_parts_stay_in_the_pane`, `prop_a_printed_picture_fits_and_keeps_its_shape`, `prop_a_printed_picture_has_no_clear_pixel` |
| P3 | No part of a wheel step is lost, and a scroll ends at its goal | `prop_the_wheel_remainder_is_never_lost`, `prop_a_scroll_stays_in_the_document_and_ends_at_its_goal` |
| H1 | A hint shows no word of a secret line of another tab, and nothing of a secret file | `prop_a_hint_never_shows_a_word_of_a_secret_line_of_another_tab`, `prop_a_secret_file_has_no_words`, `prop_a_secret_line_is_never_learned` |
| H2 | A hint is the rest of a known word, with a chance from 0 to 1 | `prop_a_hint_completes_a_word_of_the_text`, `prop_a_chance_lies_between_zero_and_one`, `prop_prefix_sums_equal_the_sums_of_a_list`, `prop_the_best_words_of_a_range_equal_a_sorted_list`, `prop_the_count_table_equals_a_hash_map`, `prop_masked_text_keeps_each_place_and_any_caret_can_ask` |
| V1 | A Word file shows its parts in the order of the file | unit tests |
| V2 | A table reads back each cell, and sorts by value | `prop_a_table_reads_back_each_cell`, `prop_any_text_opens_as_a_table` |
| V3 | A picture command that goes round gives the same picture | `prop_turns_and_mirrors_go_round`, `prop_the_clipboard_picture_comes_back`, `prop_picture_undo_and_redo_walk_the_same_pictures` |
| V4 | Color spans are in order, never overlap, and never change the text | `prop_syntax_spans_strict_invariants_all_languages`, `prop_span_cache_matches_direct_lexing`, `prop_highlighted_code_keeps_each_character` |
| V5 | The preview gives balanced RTF and loses no text | `prop_markdown_rtf_braces_always_balanced`, `prop_entities_decode_what_was_escaped` |
| L1 | Any input ends: no panic, no endless loop, no huge memory | `prop_a_hostile_glob_ends_fast`, `prop_an_editorconfig_of_any_text_opens`, `prop_a_regex_that_leaves_the_selection_ends_fast`, the "any" tests |
| N1 | Globs, names and versions follow their simple definition | `prop_editorconfig_globs_equal_a_table_matcher`, `prop_an_accepted_file_name_is_one_that_windows_takes`, `prop_versions_compare_as_numbers`, `prop_quick_open_ranking_and_bounds` |
| U1 | The update opens only the official repository, and a path cannot leave its quotes in the script | `prop_an_update_link_is_always_the_official_one`, `prop_a_path_in_the_update_script_stays_one_text` |
| W1 | A command acts on the pane and the control with the focus | UI scripts |
| W2 | Setup and the shell lists change only their own entries | UI scripts |
| W3 | The screen shows the state | UI scripts: a drawing cannot be a property test |
| W4 | Each control has its text in each language | `i18n` unit tests |
| W5 | Windows calls, threads and handles end clean | unit tests and UI scripts |

The checksum of an update is read by the update script and by `install.ps1`, not by Rust
code, so it has no property test here.

## Fixed bugs

"none" in the test column: the bug lives only in Windows drawing, timing or the installer.
"none" in the last column: no UI script covers it.

| Version | Issue or commit | What went wrong | Rule | Test | UI script |
|---|---|---|---|---|---|
| 0.30.0 | bug 8 | Find next with `x*` stayed at the end of the text | F2 | prop_find_next_with_an_empty_match_moves_on | none |
| 0.30.0 | bug 9 | Replace with `^b` also replaced in the middle of a line | F1 | prop_replace_changes_what_find_selects_and_nothing_else | none |
| 0.28.0 | 26294f2 | Edit menu, Find and Vim keys used the caret of the first pane | W1 | none | editing.ps1, split_view.ps1, vim_mode.ps1 |
| 0.27.0 | 925a8cc | Tab and Org keys in the second pane used the first caret; undo gave a wrong text | W1, T3 | prop_undo_redo_algebraic_roundtrip (the history) | word_keys.ps1 |
| 0.27.0 | #136 | Ctrl+Backspace typed U+007F | T1 | prop_word_delete_takes_whole_characters_and_at_most_one_break | word_keys.ps1 |
| 0.27.0 | #138 | Files showed the app icon | W2 | assoc.rs unit tests | installer.ps1 |
| 0.27.0 |  | Uninstall left saved file types | W2 | setup.rs unit tests | installer.ps1 |
| 0.25.0 | a8c517b | Close dropped unsaved PDF, picture, SVG, CSV and RTF edits | S1 | none | viewer_edits.ps1 |
| 0.25.0 | 0c871c0 | Keep mine left the text marked as saved | S1 | undo.rs unit tests | save_guard.ps1 |
| 0.25.0 | 0c871c0 | Text typed in the second pane was not in the session | S1 | none | session_draft.ps1 |
| 0.25.0 | 0c871c0 | A stroke lost its edit after a second mouse button | S1 | prop_picture_undo_and_redo_walk_the_same_pictures (the history) | viewer_edits.ps1 |
| 0.25.0 | 0c871c0 | The session lost the encoding and the active tab | S2 | prop_a_session_comes_back_equal | viewer_edits.ps1 |
| 0.25.0 | 149d234 | A failed session write closed the window with no question | S1 | app/mod.rs: failed_flush_keeps_dirty_state_and_successful_flush_commits_it | session_draft.ps1 |
| 0.25.0 | #134 | Commands changed the text of a read-only hex view | S3 | none | viewer_save.ps1 |
| 0.25.0 | 5d67d87 | Word tables, merged cells, list numbers, notes in a wrong place | V1 | docx_view.rs unit tests | viewer_reload.ps1 |
| 0.25.0 | 0c871c0 | Times, 1904 dates, error cells and prices shown or sorted wrong | V2 | table_view.rs unit tests | none |
| 0.25.0 | fae88fc | Phone photos lay on the side | V3 | prop_turns_and_mirrors_go_round; image_view.rs: a_photo_with_an_exif_turn_shows_upright | image_viewer.ps1 |
| 0.25.0 | bbef1cf | SVG colors in hsl() and rgba() were black | V3 | image_view.rs: svg_colors_become_hex | none |
| 0.25.0 |  | Accented letters in RTF files | E1 | prop_ansi_text_that_fits_the_code_page_is_kept | none |
| 0.25.0 | #133 | Small wheel steps were lost; the preview moved while typing | P3 | prop_the_wheel_remainder_is_never_lost; prop_a_scroll_stays_in_the_document_and_ends_at_its_goal | scroll_pacing.ps1 |
| 0.24.5 | 7375548 | Save emptied a PDF with a password | S3 | pdf_edit.rs unit tests | viewer_save.ps1 |
| 0.24.5 | 370ce35 | A file from Explorer replaced a restored draft; undo marked it as saved | S1 | prop_undo_coalescing_roundtrip (the saved mark) | session_draft.ps1 |
| 0.24.5 | 7375548 | Chinese text in a PDF note was saved as ? | E2 | pdf_edit.rs unit tests | viewer_save.ps1 |
| 0.24.4 | 2dd574a | Save emptied a spreadsheet, Word or ZIP file | S3 | none | viewer_save.ps1 |
| 0.24.4 | 2dd574a | Reload turned a viewer into decoded text, and Save wrote it | S3 | none | viewer_reload.ps1 |
| 0.24.3 | #126 | Pixels left above the preview; narrow CJK table columns | W3 | preview.rs and markdown.rs unit tests | preview.ps1 |
| 0.24.3 | #124 | Buttons without a tooltip | W4 | chrome.rs: every_chrome_button_has_a_localized_tooltip | toolbar.ps1 |
| 0.24.2 | #118 | Crash in d2d1.dll with a PDF of many pictures | W5 | none | none |
| 0.24.1 | #116 | The pin button could not unpin | W2 | jumplist.rs: apply_toggle_inserts_and_removes_by_key | pins.ps1 |
| 0.23.0 | #113 | PDF ribbon: swatch rings, Next page from the top, no * in the title | W3 | none | pdf_ribbon.ps1 |
| 0.22.2, 0.22.3 | #101 | Virus warnings for the installer | W2 | none | installer.ps1 |
| 0.22.1 | #102 | One tab in two panes left a blank pane | P1 | prop_panes_show_living_tabs_after_any_step | split_view.ps1 |
| 0.22.1 | #102 | 3 and 4 panes were 50, 25, 12.5, 12.5 percent wide | P2 | split.rs: untouched_panes_share_their_span_equally | split_view.ps1 |
| 0.22.1 | #102 | White text on white with Light and Mica | W3 | theme.rs: backdrops_extend_the_frame_only_under_the_chrome | none |
| 0.22.1 | #102 | A viewer covered all panes | P2 | prop_panes_and_splitters_tile_the_area (the layout) | split_view.ps1 |
| 0.22.1 | #102 | A rename during a listing froze the folder | W5 | explorer.rs: a_rename_during_a_listing_lists_again_under_the_new_path | folderpane.ps1 |
| 0.22.0 | #83 | Huge Word and Excel files took all memory | L1 | docx_view.rs and table_view.rs unit tests | none |
| 0.22.0 | #84 | Save replaced the change of another program | S3 | app/mod.rs: save_guard_asks_only_when_the_disk_moved | save_guard.ps1 |
| 0.22.0 | #85 | A crash during a session write lost the session | S2 | session.rs: write_atomic_* ; prop_a_damaged_session_is_safe_or_nothing | session_draft.ps1 |
| 0.22.0 | #88, #93 | One window deleted the drafts of another | S2 | prop_each_draft_of_a_dead_window_comes_back_one_time | multiwindow_session.ps1 |
| 0.22.0 | #61, #94 | Leaks of drawing and print handles | W5 | paint.rs, chrome.rs, print.rs unit tests | none |
| 0.22.0 | #77 | Find previous with x* stayed at one place | F2 | text.rs: regex_upward_empty_match_advances_past_caret | find_modes.ps1 |
| 0.22.0 | #77 | ^ and $ matched at the edges of the selection | F3 | prop_a_search_in_the_selection_counts_what_lies_in_it | find_modes.ps1 |
| 0.22.0 | #77 | \0 in Extended mode cut the replacement | F4 | prop_an_escaped_search_text_decodes_to_itself | find_modes.ps1 |
| 0.22.0 | #79 | Helix d, c and y cut a CR LF; a pending key stayed | T1 | vim.rs: helix_empty_selection_at_crlf_never_splits_the_pair | helix_mode.ps1 |
| 0.22.0 | #78 | Outline: headings of a file with CR breaks | T2 | prop_a_heading_of_the_outline_is_on_its_line | outline.ps1 |
| 0.22.0 | #68 | F2 in the folder pane set a bookmark | W1 | app/mod.rs: f2_maps_to_bookmark_commands_in_the_editor | folderpane.ps1 |
| 0.22.0 | #69 | A log filter dropped the last line break | T4 | prop_a_log_filter_keeps_exactly_the_chosen_rows | bookmarks.ps1 |
| 0.22.0 | #82 | Line commands moved the caret | T1 | prop_an_edit_command_leaves_the_selection_on_whole_characters | npp_utils.ps1 |
| 0.22.0 | #87, #95 | IME keys in Quick open; the file card in a narrow pane | P2 | quick_open.rs and gate.rs unit tests | binary_gate.ps1 |
| 0.22.0 | #97 | Cleared file types came back | W2 | assoc.rs: existing_empty_hkcu_key_is_authoritative_over_hklm | none |
| 0.22.0 | #96, #99, #100 | Long lines froze the preview and the colors | L1 | syntax.rs: drive_lookback_stays_within_the_unit_budget_on_minified_lines | none |
| 0.22.0 | #74, #76, #92 | Wrong or missing Chinese texts and access keys | W4 | i18n unit tests; prop_a_menu_name_shows_no_access_key_mark | menus.ps1 |
| 0.21.0 | #41 | Black Mica; trails behind a splitter | W3 | theme.rs unit test | none |
| 0.21.0 | #40 | Right edge of code blocks with CJK lines | W3 | markdown.rs unit tests | preview.ps1 |
| 0.21.0 | #47 | Labels in English | W4 | i18n: no_text_is_left_in_english | none |
| 0.20.1 | #38 | Setup cut its check boxes | W3 | setup.rs: no_text_of_setup_is_cut_in_any_language | installer.ps1 |
| 0.19.1 | #28 | Overflow in wide Markdown tables | L1 | prop_markdown_rtf_braces_always_balanced; markdown.rs unit tests | none |
| 0.19.1 | #31 | SVG sizes that are no number; quotes in a style | V3 | image_view.rs unit tests | none |
| 0.19.1 | #32 | Overflow in Excel dates | V2 | table_view.rs unit tests | none |
| 0.19.1 | #33 | Overflow in PDF notes | L1 | pdf_edit.rs unit tests | none |
| 0.19.0 | #25 | Mica and Acrylic did not show | W3 | theme.rs unit tests | none |
| 0.18.0 | #17 | windows.data.pdf.dll not found | W5 | none | none |
| 0.18.0 | #8 | Code with CJK letters wrapped too early | W3 | markdown.rs unit tests | preview.ps1 |
| 0.18.0 | #13 | SVG: a second style attribute; size from a child | V3 | image_view.rs unit tests | none |
| 0.18.0 | #14 | Excel midnight went to the wrong day | V2 | table_view.rs: excel_serial_date_midnight_rounding_carries_day_and_handles_non_finite | none |
| 0.18.0 | #15 | PDF CropBox outside the MediaBox | V3 | pdf_edit.rs unit tests | pdf_ribbon.ps1 |
| 0.17.0 |  | PDF notes on turned pages; resources overwritten | V3 | pdf_edit.rs unit tests | pdf_ribbon.ps1 |
| 0.15.1 |  | Dark text on dark table headers | W3 | none | none |
| 0.14.2 |  | The folder pane shook during a resize | W3 | none | folderpane.ps1 |
| 0.14.1 |  | Save damaged a binary file opened as text | S3 | gate.rs: sniff_binary_handles_text_utf16_ansi_and_binaries | binary_gate.ps1 |
| 0.14.0 |  | Files missed in the taskbar list | W2 | jumplist.rs unit tests | recent.ps1 |
| 0.14.0 | 634f7a1 | Quick open: unreadable selection; no reload question | W3 | none | command_search.ps1 |
| 0.12.1 |  | Colored files flickered and were slow | W3 | none | repaint.ps1 |
| 0.12.1 | 146fe4a, a417e1e | The caret was drawn at an old place | W3 | none | repaint.ps1 |
| 0.12.0 | 4d8db56 | A tab inside a line: no color | W3 | none | syntax.ps1 |
| 0.12.0 | 4d8db56 | A TOML array row looked like a table | V4 | prop_bug_hunt_toml_array_no_comma_not_table | syntax.ps1 |
| 0.11.0 | 1d59eaf | A short \u escape took the closing quote | V4 | prop_json_short_unicode_escape_never_eats_closing_quote | syntax.ps1 |
| 0.11.0 | 1d59eaf | Reflowed lines and an IME text stayed plain | W3 | none | syntax.ps1 |
| 0.11.0 | 645c279 | A NUL byte hid the rest of the file, and Save cut it | E1 | prop_bug_hunt_encoding_nul_never_truncates; prop_a_file_keeps_its_bytes_when_it_is_read_and_saved | none |
| 0.11.0 | 645c279, 9137ac9 | A full disk emptied the old file | S3 | app/mod.rs: a_failed_staged_write_leaves_the_old_file | none |
| 0.11.0 | 645c279 | Two quick Left keys moved one menu | W1 | app/mod.rs: a_second_quick_left_steps_from_the_popup_that_opens_next | menus.ps1 |
| 0.11.0 | 645c279 | Replace changed the text behind a preview | S3 | none | preview.ps1 |
| 0.11.0 | 645c279 | &nbsp; was lost; an extra line in a folded value | V5 | prop_bug_hunt_markdown_and_frontmatter_regressions; prop_entities_decode_what_was_escaped | none |
| 0.11.0 |  | No margin after a theme change | W3 | none | smoke.ps1 |
| 0.10.0 | a1e51fd | The folder pane followed the wrong root | W1 | explorer.rs: a_chosen_root_stays_when_an_outside_file_opens | folderpane.ps1 |
| 0.7.2 | 9880f90 | A file opened before the close was not in the recent list | S2 | prop_the_recent_list_is_short_and_has_no_file_twice (the list) | recent.ps1 |
| 0.7.1 | 24c9ea2 | Crash with a non-Latin letter before a dot | L1 | prop_bug_hunt_markdown_and_frontmatter_regressions | none |
| 0.7.1 | 24c9ea2 | details, pre, ol start, deep nesting, long runs of & | L1, V5 | prop_bug_hunt_markdown_and_frontmatter_regressions | preview.ps1 |
| 0.6.1 | 88b4d69 | Front matter as a heading; code box; bullet alone; picture label | V5 | frontmatter.rs and markdown.rs unit tests | preview.ps1 |
| 0.6.0 | 7ce406d | Folder pane: old listing over a new one, late rename, drop on the status bar | W5 | explorer.rs unit tests | folderpane.ps1 |
| 0.5.1 | b991466 | A link to a network path sent the sign-in | U1 | markdown.rs unit tests | preview.ps1 |
| 0.5.1 | b991466 | Recent files dropped a file on an unplugged drive | S2 | settings.rs unit tests | recent.ps1 |
| 0.5.0 | #3, b714064 | Stack overflow when typing with word wrap | W5 | none | scrollbars.ps1 |
| 0.5.0 | b714064 | A failed write left half a file | S3 | app/mod.rs: save_replaces_an_existing_file_and_leaves_no_temp | none |
| none | #2 | Right-to-left text: the caret too far right | W3 | none | none |

## Found by the rules, fixed for 0.29.0

| What went wrong | Rule | Test |
|---|---|---|
| Replace all in the selection closed the app when a regex match ended after the selection | F3 | `prop_a_match_that_leaves_the_selection_is_not_replaced` |
| Regex `.` took the CR of a CR LF, and `$` was between CR and LF: Replace all changed line breaks | F4, T2 | `prop_a_regex_knows_the_line_ends_of_each_file`, `prop_an_empty_match_never_cuts_a_line_break` |
| Save as ANSI changed letters to near ones with no question | E2 | `prop_an_ansi_save_without_a_question_loses_no_letter` |
| A draft that another program held at the start was lost | S1 | `prop_each_draft_of_a_dead_window_comes_back_one_time` |
| A deleted line took the bookmark of the next line | T5 | `prop_a_bookmark_follows_its_row` |
| A change of the line breaks moved the bookmarks | T5 | `prop_a_bookmark_follows_its_row` |
| Nested braces in an .editorconfig could take the memory | L1 | `prop_a_hostile_glob_ends_fast` |

## Open bugs

The tests of 10 to 15 are in `src/invariants/open_bugs.rs`. They are ignored, and they fail until the
bug is fixed: `cargo test open_ -- --ignored`.

| Number | What goes wrong | Place | Test |
|---|---|---|---|
| 10 | A tab in front of the active one closes, and two panes change places | `split.rs` on_tab_closed | `prop_open_a_closed_tab_leaves_the_other_panes_in_place` |
| 11 | The indent of a file with CR line breaks is not found | `lines.rs` detect_indent | `prop_open_indent_detection_reads_cr_files` |
| 12 | In a file with CR and LF breaks, trim and move can join two breaks | `lines.rs` | `prop_open_a_line_command_never_joins_two_breaks` |
| 13 | The name "a. ." is taken as "a." | `explorer.rs` valid_name | `prop_open_an_accepted_name_has_no_last_dot` |
| 14 | A size shows as "1024.0 KB" | `gate.rs` format_size | `prop_open_a_size_never_shows_1024_of_a_unit` |
| 15 | A UTF-16 file with an odd number of bytes loses the last one on Save | `encoding.rs` decode | `prop_open_an_odd_utf16_file_keeps_its_last_byte` |
| 16 | Undo of a deleted line does not give the line its own bookmark back | `capture` in `app/mod.rs` must keep `bm_before` | none yet: the undo steps of the app need a window |
