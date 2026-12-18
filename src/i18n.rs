//! Lightweight compile-time UI localization (English and Simplified Chinese).
//! Zero external dependencies, zero heap allocations on lookup.

use std::sync::atomic::{AtomicU8, Ordering};
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;

/// User preference persisted in registry (`iLanguage`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum LangPref {
    #[default]
    Auto = 0,
    En = 1,
    ZhCn = 2,
}

impl LangPref {
    pub fn from_dword(v: i32) -> Self {
        match v {
            1 => LangPref::En,
            2 => LangPref::ZhCn,
            _ => LangPref::Auto,
        }
    }

    pub fn to_dword(self) -> i32 {
        self as i32
    }
}

/// Active resolved UI language.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En = 0,
    ZhCn = 1,
}

static ACTIVE_LANG: AtomicU8 = AtomicU8::new(Lang::En as u8);

/// Resolve a `LangPref` against a Windows `LANGID` (from `GetUserDefaultUILanguage`).
pub fn resolve_lang_from_langid(pref: LangPref, langid: u16) -> Lang {
    match pref {
        LangPref::En => Lang::En,
        LangPref::ZhCn => Lang::ZhCn,
        LangPref::Auto => {
            let primary = langid & 0x03FF;
            let sub = (langid >> 10) & 0x3F;
            // LANG_CHINESE (0x04) + SUBLANG_CHINESE_SIMPLIFIED (0x02) or SINGAPORE (0x04)
            if primary == 0x0004 && (sub == 0x02 || sub == 0x04) {
                Lang::ZhCn
            } else {
                Lang::En
            }
        }
    }
}

/// Query the system UI language ID via Win32 `GetUserDefaultUILanguage`.
pub fn detect_system_langid() -> u16 {
    unsafe { GetUserDefaultUILanguage() }
}

/// Set the active UI language from `pref` and return the resolved `Lang`.
pub fn set_language(pref: LangPref) -> Lang {
    let lang = resolve_lang_from_langid(pref, detect_system_langid());
    ACTIVE_LANG.store(lang as u8, Ordering::Relaxed);
    lang
}

/// Return the active UI language.
pub fn current_lang() -> Lang {
    if ACTIVE_LANG.load(Ordering::Relaxed) == Lang::ZhCn as u8 {
        Lang::ZhCn
    } else {
        Lang::En
    }
}

/// Return the compile-time string table for `lang`.
pub fn strings_for(lang: Lang) -> &'static Strings {
    match lang {
        Lang::En => &EN,
        Lang::ZhCn => &ZH_CN,
    }
}

/// Return the compile-time string table for the currently active UI language.
pub fn tr() -> &'static Strings {
    strings_for(current_lang())
}

pub struct Strings {
    // Menu bar
    pub menu_file: &'static str,
    pub menu_edit: &'static str,
    pub menu_view: &'static str,

    // File menu
    pub file_new_tab: &'static str,
    pub file_new_window: &'static str,
    pub file_open: &'static str,
    pub file_open_folder: &'static str,
    pub file_quick_open: &'static str,
    pub file_recent: &'static str,
    pub file_save: &'static str,
    pub file_save_as: &'static str,
    pub file_save_all: &'static str,
    pub file_pin: &'static str,
    pub file_page_setup: &'static str,
    pub file_print: &'static str,
    pub file_close_tab: &'static str,
    pub file_close_window: &'static str,
    pub file_exit: &'static str,

    // Edit menu
    pub edit_undo: &'static str,
    pub edit_redo: &'static str,
    pub edit_cut: &'static str,
    pub edit_copy: &'static str,
    pub edit_paste: &'static str,
    pub edit_delete: &'static str,
    pub edit_find: &'static str,
    pub edit_find_next: &'static str,
    pub edit_find_prev: &'static str,
    pub edit_replace: &'static str,
    pub edit_goto: &'static str,
    pub edit_select_all: &'static str,
    pub edit_time_date: &'static str,
    pub edit_duplicate: &'static str,
    pub edit_format_json: &'static str,
    pub edit_bookmarks: &'static str,
    pub edit_bookmark_toggle: &'static str,
    pub edit_bookmark_next: &'static str,
    pub edit_bookmark_prev: &'static str,
    pub edit_bookmark_clear: &'static str,
    pub edit_bookmark_delete_lines: &'static str,
    pub edit_bookmark_remove_unbookmarked: &'static str,
    pub edit_line_ops: &'static str,
    pub edit_line_remove_empty: &'static str,
    pub edit_line_remove_blank: &'static str,
    pub edit_line_remove_dupes: &'static str,
    pub edit_line_sort_asc: &'static str,
    pub edit_line_sort_desc: &'static str,
    pub edit_line_trim_trailing: &'static str,
    pub edit_font: &'static str,

    // View menu
    pub view_zoom: &'static str,
    pub view_zoom_in: &'static str,
    pub view_zoom_out: &'static str,
    pub view_zoom_reset: &'static str,
    pub view_status_bar: &'static str,
    pub view_word_wrap: &'static str,
    pub view_syntax: &'static str,
    pub view_follow_tail: &'static str,
    pub view_line_numbers: &'static str,
    pub view_outline: &'static str,
    pub view_folder_pane: &'static str,
    pub view_reveal_file: &'static str,
    pub view_markdown_preview: &'static str,
    pub view_split_markdown: &'static str,
    pub view_split_tabs: &'static str,

    // Chrome toolbar buttons
    pub btn_preview: &'static str,
    pub btn_edit: &'static str,
    pub btn_view_code: &'static str,
    pub btn_view_hex: &'static str,
    pub btn_view_image: &'static str,
    pub btn_view_table: &'static str,
    pub btn_view_raw: &'static str,
    pub btn_set_default: &'static str,

    // Folder pane context menu
    pub tree_open: &'static str,
    pub tree_open_new_window: &'static str,
    pub tree_collapse: &'static str,
    pub tree_expand: &'static str,
    pub tree_set_root: &'static str,
    pub tree_open_folder: &'static str,
    pub tree_refresh: &'static str,
    pub tree_collapse_all: &'static str,
    pub tree_show_hidden: &'static str,
    pub tree_close_folder: &'static str,
    pub tree_reveal_explorer: &'static str,
    pub tree_copy_path: &'static str,
    pub tree_copy_rel_path: &'static str,
    pub tree_new_file: &'static str,
    pub tree_new_folder: &'static str,
    pub tree_rename: &'static str,
    pub tree_delete: &'static str,

    // Settings menu
    pub settings_dark_mode: &'static str,
    pub settings_backdrop: &'static str,
    pub settings_backdrop_none: &'static str,
    pub settings_backdrop_mica: &'static str,
    pub settings_backdrop_acrylic: &'static str,
    pub settings_opacity: &'static str,
    pub dlg_opacity_title: &'static str,
    pub dlg_opacity_desc: &'static str,
    pub dlg_opacity_reset: &'static str,
    pub tip_pin_jumplist: &'static str,
    pub tip_pinned_jumplist: &'static str,
    pub msg_pin_failed: &'static str,
    pub msg_pin_save_first: &'static str,
    pub msg_pin_already: &'static str,
    pub msg_pin_done: &'static str,
    pub file_no_recent: &'static str,
    pub file_clear_recent: &'static str,
    pub file_pin_recent_submenu: &'static str,
    pub ctx_close_this_pane: &'static str,
    pub settings_language: &'static str,
    pub settings_lang_auto: &'static str,
    pub settings_lang_en: &'static str,
    pub settings_lang_zh_cn: &'static str,
    pub settings_check_updates: &'static str,
    pub settings_auto_updates: &'static str,
    pub settings_format_json: &'static str,
    pub settings_open_in_existing: &'static str,
    pub settings_autosave: &'static str,
    pub settings_smooth_scroll: &'static str,
    pub settings_modal_mode: &'static str,
    pub settings_modal_off: &'static str,
    pub settings_modal_vim: &'static str,
    pub settings_modal_helix: &'static str,
    pub btn_split_view: &'static str,
    pub split_single: &'static str,
    pub split_columns: &'static str,
    pub split_rows: &'static str,
    pub split_grid: &'static str,
    pub split_bsp: &'static str,
    pub split_main_stack: &'static str,
    pub split_add_pane: &'static str,
    pub split_close_pane: &'static str,
    pub tree_display_in_split: &'static str,
    pub tree_split_pane: &'static str,
    pub tree_split_new_pane: &'static str,
    pub settings_import_pins: &'static str,
    pub settings_file_assoc: &'static str,
    pub settings_about_prefix: &'static str,

    // Dialogs
    pub dlg_goto_title: &'static str,
    pub dlg_goto_label: &'static str,
    pub dlg_goto_ok: &'static str,
    pub dlg_goto_err: &'static str,
    pub dlg_cancel: &'static str,
    pub dlg_create: &'static str,
    pub dlg_new_file: &'static str,
    pub dlg_new_folder: &'static str,
    pub dlg_name_in_prefix: &'static str,
    pub dlg_name_in_suffix: &'static str,

    // Status bar & tab labels
    pub untitled: &'static str,
    pub status_ln: &'static str,
    pub status_col: &'static str,
    pub status_char_singular: &'static str,
    pub status_char_plural: &'static str,
    pub status_of: &'static str,
    pub status_large_file: &'static str,
    pub status_hex_ro: &'static str,
    pub status_binary_ro: &'static str,
    pub status_org_preview: &'static str,
    pub status_rtf_preview: &'static str,
    pub status_docx_preview: &'static str,
    pub status_md_preview: &'static str,
    pub status_eol_crlf: &'static str,
    pub status_eol_lf: &'static str,
    pub status_eol_cr: &'static str,
    pub status_word_match_one: &'static str,
    pub status_word_match_many_suffix: &'static str,

    // Modal editing status labels (Vim / Helix presets)
    pub mode_vim_normal: &'static str,
    pub mode_vim_insert: &'static str,
    pub mode_vim_visual: &'static str,
    pub mode_vim_select: &'static str,
    pub mode_helix_normal: &'static str,
    pub mode_helix_insert: &'static str,
    pub mode_helix_select: &'static str,

    // Common dialog buttons
    pub dlg_ok: &'static str,
    pub dlg_yes: &'static str,
    pub dlg_no: &'static str,
    pub dlg_open: &'static str,
    pub dlg_save: &'static str,
    pub dlg_dont_save: &'static str,
    pub dlg_delete: &'static str,
    pub dlg_reload: &'static str,
    pub dlg_keep_mine: &'static str,
    pub dlg_update_now: &'static str,
    pub dlg_open_release_page: &'static str,
    pub dlg_later: &'static str,

    // Find / Replace dialog & messages
    pub find_title: &'static str,
    pub replace_title: &'static str,
    pub find_what: &'static str,
    pub replace_with: &'static str,
    pub find_match_case: &'static str,
    pub find_wrap_around: &'static str,
    pub find_direction: &'static str,
    pub find_up: &'static str,
    pub find_down: &'static str,
    pub find_next_btn: &'static str,
    pub find_replace_btn: &'static str,
    pub find_replace_all_btn: &'static str,
    pub find_count_btn: &'static str,
    pub find_in_selection: &'static str,
    pub find_search_mode: &'static str,
    pub find_mode_normal: &'static str,
    pub find_mode_extended: &'static str,
    pub find_mode_regex: &'static str,
    pub find_dot_newline: &'static str,
    pub find_matches_one: &'static str,
    pub find_matches_many_suffix: &'static str,
    pub find_replaced_one: &'static str,
    pub find_replaced_prefix: &'static str,
    pub find_replaced_suffix: &'static str,
    pub find_invalid_regex_prefix: &'static str,
    pub find_cannot_find_prefix: &'static str,
    pub find_wrapped_top: &'static str,
    pub find_wrapped_bottom: &'static str,

    // Password, About, File Associations dialogs
    pub pwd_title: &'static str,
    pub pwd_empty_err: &'static str,
    pub pwd_prompt_suffix: &'static str,
    pub pwd_protected_suffix: &'static str,
    pub about_version_prefix: &'static str,
    pub about_by: &'static str,
    pub about_story: &'static str,
    pub assoc_title: &'static str,
    pub assoc_header: &'static str,
    pub assoc_add_ext: &'static str,
    pub assoc_remove: &'static str,
    pub assoc_win_defaults: &'static str,

    // Prompts (save, create, reload, unicode, delete, updates, pins)
    pub prompt_save_prefix: &'static str,
    pub prompt_create_missing_1: &'static str,
    pub prompt_create_missing_2: &'static str,
    pub prompt_reload_body: &'static str,
    pub prompt_overwrite_body: &'static str,
    pub prompt_overwrite_deleted_body: &'static str,
    pub prompt_unicode_ansi: &'static str,
    pub prompt_delete_unsaved_suffix: &'static str,
    pub dlg_import_pins_title: &'static str,
    pub dlg_update_avail_title: &'static str,
    pub dlg_check_updates_title: &'static str,
    pub msg_update_avail_1: &'static str,
    pub msg_update_avail_2: &'static str,
    pub msg_update_up_to_date: &'static str,
    pub msg_update_failed: &'static str,

    // Transient status bar messages
    pub msg_checking_updates: &'static str,
    pub msg_importing_pins: &'static str,
    pub msg_json_already_formatted: &'static str,
    pub msg_json_too_deep: &'static str,
    pub msg_json_invalid_prefix: &'static str,
    pub msg_json_formatted_on_open: &'static str,
    pub msg_following_tail: &'static str,
    pub msg_open_file_or_folder_first: &'static str,
    pub msg_widen_for_folder_pane: &'static str,
    pub msg_save_first_to_reveal: &'static str,
    pub msg_file_outside_folder: &'static str,
    pub msg_no_bookmarks: &'static str,
    pub outline_title: &'static str,
    pub outline_filter_placeholder: &'static str,
    pub msg_no_headings: &'static str,

    // Wave 3: viewers, Explorer, Quick Open, file errors
    pub quick_open_title: &'static str,
    pub explorer_loading: &'static str,
    pub explorer_cant_open_prefix: &'static str,
    pub explorer_items_shown: &'static str,
    pub explorer_link_suffix: &'static str,
    pub explorer_filter_placeholder: &'static str,
    pub explorer_filter_tip: &'static str,
    pub explorer_filter_showing: &'static str,
    pub explorer_filter_none: &'static str,
    pub explorer_filter_searching: &'static str,
    pub image_render_failed_prefix: &'static str,
    pub image_render_failed_suffix: &'static str,
    pub docx_open_failed_prefix: &'static str,
    pub docx_parse_failed_prefix: &'static str,
    pub docx_parse_xml_failed_prefix: &'static str,
    pub docx_entry_prefix: &'static str,
    pub docx_missing_prefix: &'static str,
    pub docx_missing_suffix: &'static str,
    pub docx_read_failed_prefix: &'static str,
    pub docx_read_failed_suffix: &'static str,
    pub docx_too_large_mid_size: &'static str,
    pub docx_too_large_mid_after_size: &'static str,
    pub docx_too_large_mid_plain: &'static str,
    pub docx_too_large_suffix: &'static str,
    pub docx_invalid_utf8_mid: &'static str,
    pub table_spreadsheet_open_failed_prefix: &'static str,
    pub table_read_sheet_prefix: &'static str,
    pub table_read_sheet_suffix: &'static str,
    pub table_zip_open_failed_prefix: &'static str,
    pub table_zip_invalid_prefix: &'static str,
    pub zip_col_name: &'static str,
    pub zip_col_size: &'static str,
    pub zip_col_packed: &'static str,
    pub zip_col_ratio: &'static str,
    pub zip_col_modified: &'static str,
    pub zip_entry_one: &'static str,
    pub zip_entry_many: &'static str,
    pub zip_summary_template: &'static str,
    pub file_too_large_prefix: &'static str,
    pub file_too_large_mid: &'static str,
    pub file_too_large_suffix: &'static str,
    pub setup_window_title: &'static str,
    pub setup_heading: &'static str,
    pub setup_subtitle: &'static str,
    pub setup_scope: &'static str,
    pub setup_scope_me: &'static str,
    pub setup_scope_all: &'static str,
    pub setup_dir: &'static str,
    pub setup_browse: &'static str,
    pub setup_desktop: &'static str,
    pub setup_edit_with: &'static str,
    pub setup_pins: &'static str,
    pub setup_default_apps: &'static str,
    pub setup_launch: &'static str,
    pub setup_install: &'static str,
    pub setup_failed: &'static str,
    pub setup_needs_admin: &'static str,
    pub setup_bad_dir: &'static str,
    pub setup_done: &'static str,
    pub uninstall_title: &'static str,
    pub uninstall_confirm: &'static str,
    pub uninstall_button: &'static str,
    pub uninstall_done: &'static str,
    pub uninstall_not_installed: &'static str,
}

pub const EN: Strings = Strings {
    menu_file: "&File",
    menu_edit: "&Edit",
    menu_view: "&View",

    file_new_tab: "&New tab\tCtrl+N",
    file_new_window: "New &window	Ctrl+Shift+N",
    file_open: "&Open...\tCtrl+O",
    file_open_folder: "Op&en folder...",
    file_quick_open: "&Quick open...\tCtrl+Shift+P",
    file_recent: "Recent &files",
    file_save: "&Save\tCtrl+S",
    file_save_as: "Save &as...\tCtrl+Shift+S",
    file_save_all: "Save a&ll",
    file_pin: "Pin to &jump list",
    file_page_setup: "Page set&up...",
    file_print: "&Print...\tCtrl+P",
    file_close_tab: "&Close tab\tCtrl+W",
    file_close_window: "Close win&dow\tCtrl+Shift+W",
    file_exit: "E&xit",

    edit_undo: "&Undo\tCtrl+Z",
    edit_redo: "&Redo	Ctrl+Y",
    edit_cut: "Cu&t\tCtrl+X",
    edit_copy: "&Copy\tCtrl+C",
    edit_paste: "&Paste\tCtrl+V",
    edit_delete: "De&lete\tDel",
    edit_find: "&Find...\tCtrl+F",
    edit_find_next: "Find &next\tF3",
    edit_find_prev: "Find pre&vious	Shift+F3",
    edit_replace: "R&eplace...	Ctrl+H",
    edit_goto: "&Go to...\tCtrl+G",
    edit_select_all: "Select &all\tCtrl+A",
    edit_time_date: "Time/&date\tF5",
    edit_duplicate: "Dupl&icate line	Ctrl+D",
    edit_format_json: "Format &JSON\tShift+Alt+F",
    edit_bookmarks: "&Bookmarks",
    edit_bookmark_toggle: "&Toggle bookmark\tCtrl+F2",
    edit_bookmark_next: "&Next bookmark\tF2",
    edit_bookmark_prev: "&Previous bookmark\tShift+F2",
    edit_bookmark_clear: "&Clear all bookmarks",
    edit_bookmark_delete_lines: "&Delete bookmarked lines",
    edit_bookmark_remove_unbookmarked: "&Remove unbookmarked lines",
    edit_line_ops: "Line operation&s",
    edit_line_remove_empty: "Remove &empty lines",
    edit_line_remove_blank: "Remove &blank lines",
    edit_line_remove_dupes: "Remove &duplicate lines",
    edit_line_sort_asc: "Sort lines &ascending",
    edit_line_sort_desc: "Sort &lines descending",
    edit_line_trim_trailing: "&Trim trailing whitespace\tAlt+Shift+S",
    edit_font: "F&ont...",

    view_zoom: "&Zoom",
    view_zoom_in: "Zoom &in\tCtrl+Plus",
    view_zoom_out: "Zoom &out\tCtrl+Minus",
    view_zoom_reset: "&Restore default zoom\tCtrl+0",
    view_status_bar: "&Status bar",
    view_word_wrap: "&Word wrap",
    view_syntax: "S&yntax highlighting",
    view_follow_tail: "Follow &tail",
    view_line_numbers: "&Line numbers",
    view_outline: "&Outline...\tCtrl+Shift+O",
    view_folder_pane: "&Folder pane\tCtrl+B",
    view_reveal_file: "Reveal &active file in pane",
    view_markdown_preview: "&Markdown preview\tCtrl+Shift+M",
    view_split_markdown: "Markdown liv&e preview split	Ctrl+Alt+M",
    view_split_tabs: "Split &view (side by side)\tCtrl+Alt+S",

    btn_preview: "Preview",
    btn_edit: "Edit",
    btn_view_code: "View code",
    btn_view_hex: "View hex",
    btn_view_image: "View image",
    btn_view_table: "View table",
    btn_view_raw: "View raw",
    btn_set_default: "Set as default",

    tree_open: "&Open\tEnter",
    tree_open_new_window: "Open in new &window",
    tree_collapse: "&Collapse",
    tree_expand: "&Expand",
    tree_set_root: "Set as &root",
    tree_open_folder: "Open &folder...",
    tree_refresh: "R&efresh	F5",
    tree_collapse_all: "Co&llapse all",
    tree_show_hidden: "Show &hidden items",
    tree_close_folder: "&Close folder",
    tree_reveal_explorer: "Reveal in File E&xplorer",
    tree_copy_path: "Copy &path",
    tree_copy_rel_path: "Copy rela&tive path",
    tree_new_file: "&New file",
    tree_new_folder: "New fol&der",
    tree_rename: "Rena&me\tF2",
    tree_delete: "De&lete	Del",

    settings_dark_mode: "&Dark mode",
    settings_backdrop: "&Backdrop",
    settings_backdrop_none: "&None (Classic)",
    settings_backdrop_mica: "&Mica (Windows 11)",
    settings_backdrop_acrylic: "&Acrylic (Windows 11)",
    settings_opacity: "&Opacity...",
    dlg_opacity_title: "Opacity",
    dlg_opacity_desc: "Adjust window transparency (40%–100%).",
    dlg_opacity_reset: "&Reset (100%)",
    tip_pin_jumplist: "Pin to taskbar jump list",
    tip_pinned_jumplist: "Pinned to taskbar jump list",
    msg_pin_failed: "Couldn't pin it to the jump list",
    msg_pin_save_first: "Save the file first, then pin it",
    msg_pin_already: "Already pinned to the jump list",
    msg_pin_done: "Pinned to the taskbar jump list",
    file_no_recent: "No recent files",
    file_clear_recent: "&Clear recent files",
    file_pin_recent_submenu: "&Pin recent file to jump list",
    ctx_close_this_pane: "Close this pane",
    settings_language: "&Language",
    settings_lang_auto: "&Auto (System)",
    settings_lang_en: "&English",
    settings_lang_zh_cn: "简体中文 (&Chinese)",
    settings_check_updates: "Check for &updates",
    settings_auto_updates: "Check for updates at &startup",
    settings_format_json: "&Format minified JSON files on open",
    settings_open_in_existing: "Open files in &existing window",
    settings_autosave: "Autosave and &restore session",
    settings_smooth_scroll: "Smooth s&crolling",
    settings_modal_mode: "&Modal editing",
    settings_modal_off: "&Off",
    settings_modal_vim: "&Vim",
    settings_modal_helix: "&Helix",
    btn_split_view: "Split view",
    split_single: "Single pane (Off)",
    split_columns: "Columns",
    split_rows: "Rows",
    split_grid: "Grid (2×2)",
    split_bsp: "BSP",
    split_main_stack: "Main + Stack",
    split_add_pane: "Add pane",
    split_close_pane: "Close active split pane",
    tree_display_in_split: "Display in split view",
    tree_split_pane: "Pane",
    tree_split_new_pane: "Open in new split pane",
    settings_import_pins: "&Import pinned files from Notepad",
    settings_file_assoc: "File associa&tions...",
    settings_about_prefix: "&About",

    dlg_goto_title: "Go to line",
    dlg_goto_label: "Line number",
    dlg_goto_ok: "Go to",
    dlg_goto_err: "The line number is beyond the total number of lines",
    dlg_cancel: "Cancel",
    dlg_create: "Create",
    dlg_new_file: "New file",
    dlg_new_folder: "New folder",
    dlg_name_in_prefix: "Name (in ",
    dlg_name_in_suffix: ")",

    untitled: "Untitled",
    status_ln: "Ln",
    status_col: "Col",
    status_char_singular: "character",
    status_char_plural: "characters",
    status_of: "of",
    status_large_file: "Large file",
    status_hex_ro: "hex, read-only",
    status_binary_ro: "binary, read-only",
    status_org_preview: "Org preview",
    status_rtf_preview: "RTF preview",
    status_docx_preview: "DOCX preview",
    status_md_preview: "Markdown preview",
    status_eol_crlf: "Windows (CRLF)",
    status_eol_lf: "Unix (LF)",
    status_eol_cr: "Classic Mac (CR)",
    status_word_match_one: "1 match",
    status_word_match_many_suffix: "matches",
    mode_vim_normal: "NORMAL",
    mode_vim_insert: "INSERT",
    mode_vim_visual: "VISUAL",
    mode_vim_select: "SELECT",
    mode_helix_normal: "HELIX NOR",
    mode_helix_insert: "HELIX INS",
    mode_helix_select: "HELIX SEL",

    dlg_ok: "OK",
    dlg_yes: "&Yes",
    dlg_no: "&No",
    dlg_open: "Open",
    dlg_save: "&Save",
    dlg_dont_save: "Do&n't save",
    dlg_delete: "&Delete",
    dlg_reload: "Reload",
    dlg_keep_mine: "Keep mine",
    dlg_update_now: "&Update now",
    dlg_open_release_page: "Open release page",
    dlg_later: "Later",

    find_title: "Find",
    replace_title: "Replace",
    find_what: "Find what:",
    replace_with: "Re&place with:",
    find_match_case: "Match &case",
    find_wrap_around: "W&rap around",
    find_direction: "Direction",
    find_up: "&Up",
    find_down: "&Down",
    find_next_btn: "&Find Next",
    find_replace_btn: "&Replace",
    find_replace_all_btn: "Replace &All",
    find_count_btn: "Coun&t",
    find_in_selection: "In &selection",
    find_search_mode: "Search Mode",
    find_mode_normal: "&Normal",
    find_mode_extended: "&Extended (\\n, \\r, \\t, \\0, \\x...)",
    find_mode_regex: "Regular e&xpression",
    find_dot_newline: ". matches ne&wline",
    find_matches_one: "1 match",
    find_matches_many_suffix: "matches",
    find_replaced_one: "Replaced 1 occurrence",
    find_replaced_prefix: "Replaced",
    find_replaced_suffix: "occurrences",
    find_invalid_regex_prefix: "Invalid regex:",
    find_cannot_find_prefix: "Cannot find",
    find_wrapped_top: "Found next from the top",
    find_wrapped_bottom: "Found next from the bottom",

    pwd_title: "Password required",
    pwd_empty_err: "Enter the document password.",
    pwd_prompt_suffix: "is password-protected. Enter the password to open it.",
    pwd_protected_suffix: "is password-protected.",
    about_version_prefix: "Version",
    about_by: "by Nikko Gonzales",
    about_story: "An improved, native Win32 Notepad rebuilt in Rust, combining Windows 10 Notepad's reverse-engineered core behavior with a modern Windows 11 interface.\n\nClassic encodings, mixed line endings, .LOG timestamps, and find/replace are implemented from scratch with no Microsoft code inside, expanded with tabs, dark mode by default, syntax highlighting, a folder pane, Quick Open, Markdown preview, and built-in viewers for PDF, CSV/TSV, spreadsheets, Word, RTF, images, SVG, and ZIP archives.\n\nFast, offline, and focused: no Copilot, no Bing, no sign-in, and no telemetry.\n\nMIT licensed.",
    assoc_title: "File associations",
    assoc_header: "Select extensions to register for RENotepad, then set defaults in Windows Settings:",
    assoc_add_ext: "&Add ext",
    assoc_remove: "&Remove",
    assoc_win_defaults: "&Windows Default Apps...",

    prompt_save_prefix: "Do you want to save changes to",
    prompt_create_missing_1: "Cannot find the",
    prompt_create_missing_2: "file.\n\nDo you want to create a new file?",
    prompt_reload_body: "This file has been modified by another program.\nDo you want to reload it?",
    prompt_overwrite_body: "This file has been modified by another program since you opened it.\nSaving will overwrite those changes.",
    prompt_overwrite_deleted_body: "This file was deleted or moved by another program since you opened it.\nSaving will recreate it.",
    prompt_unicode_ansi: "This file contains characters in Unicode format which will be lost if you save this file as an ANSI encoded text file. To keep the Unicode information, click Cancel below and then select one of the Unicode options from the Encoding drop down list. Continue?",
    prompt_delete_unsaved_suffix: "is open with unsaved changes.\n\nMove it to the Recycle Bin anyway? Its tab stays open, so you can still save the text.",
    dlg_import_pins_title: "Import pinned files from Notepad",
    dlg_update_avail_title: "Update available",
    dlg_check_updates_title: "Check for updates",
    msg_update_avail_1: "is available. You have",
    msg_update_avail_2: "Update now to download, verify, and install automatically.",
    msg_update_up_to_date: "You're up to date.",
    msg_update_failed: "Couldn't check for updates.",

    msg_checking_updates: "Checking for updates…",
    msg_importing_pins: "Importing Notepad's pinned files…",
    msg_json_already_formatted: "The JSON is already formatted.",
    msg_json_too_deep: "The JSON is nested too deep to format.",
    msg_json_invalid_prefix: "Not valid JSON at",
    msg_json_formatted_on_open: "Formatted the minified JSON. Save keeps the new layout.",
    msg_following_tail: "Following tail.",
    msg_open_file_or_folder_first: "Open a file or folder first.",
    msg_widen_for_folder_pane: "Widen the window to show the folder pane.",
    msg_save_first_to_reveal: "Save the file first to reveal it in the folder pane.",
    msg_file_outside_folder: "Active file is outside the current folder.",
    msg_no_bookmarks: "No bookmarks in this document.",
    outline_title: "Outline",
    outline_filter_placeholder: "Filter headings...",
    msg_no_headings: "No Markdown or Org headings found in this document.",
    quick_open_title: "Quick open",
    explorer_loading: "Loading...",
    explorer_cant_open_prefix: "Can't open this folder: ",
    explorer_items_shown: "{shown} of {total} items shown",
    explorer_link_suffix: " (link)",
    explorer_filter_placeholder: "Filter files...",
    explorer_filter_tip: "Filter files by name or path (Esc clears, Down moves to the results)",
    explorer_filter_showing: "Showing {shown} of {total} matches",
    explorer_filter_none: "No matching files",
    explorer_filter_searching: "Searching...",
    image_render_failed_prefix: "Could not render image: ",
    image_render_failed_suffix: "\nUse the menu bar button to view raw code or hex.",
    docx_open_failed_prefix: "Failed to open DOCX: ",
    docx_parse_failed_prefix: "Failed to parse DOCX: ",
    docx_parse_xml_failed_prefix: "Failed to parse DOCX XML: ",
    docx_entry_prefix: "Entry ",
    docx_missing_prefix: "Missing ",
    docx_missing_suffix: ": ",
    docx_read_failed_prefix: "Failed to read ",
    docx_read_failed_suffix: ": ",
    docx_too_large_mid_size: " is too large (",
    docx_too_large_mid_after_size: ") to open safely (limit ",
    docx_too_large_mid_plain: " is too large to open safely (limit ",
    docx_too_large_suffix: " bytes of XML).",
    docx_invalid_utf8_mid: " is not valid UTF-8 XML: ",
    table_spreadsheet_open_failed_prefix: "Failed to open spreadsheet: ",
    table_read_sheet_prefix: "Failed to read sheet ",
    table_read_sheet_suffix: ": ",
    table_zip_open_failed_prefix: "Failed to open ZIP: ",
    table_zip_invalid_prefix: "Invalid ZIP archive: ",
    zip_col_name: "Name",
    zip_col_size: "Size",
    zip_col_packed: "Packed",
    zip_col_ratio: "Ratio",
    zip_col_modified: "Modified",
    zip_entry_one: "entry",
    zip_entry_many: "entries",
    zip_summary_template: "{count} {word} · {size} ({packed} packed)",
    file_too_large_prefix: "The file ",
    file_too_large_mid: " is too large for ",
    file_too_large_suffix: ".",
    setup_window_title: "RE:Notepad Setup",
    setup_heading: "Install RE:Notepad {version}",
    setup_subtitle: "Windows 10's Notepad, rebuilt in Rust, with the Windows 11 look.",
    setup_scope: "Install for:",
    setup_scope_me: "&Just for me (no admin needed)",
    setup_scope_all: "&All users (needs admin)",
    setup_dir: "Destination folder:",
    setup_browse: "&Browse...",
    setup_desktop: "Create a &desktop shortcut",
    setup_edit_with: "Add \"&Edit with RENotepad\" to the file context menu",
    setup_pins: "Bring over Notepad's &pinned files",
    setup_default_apps: "Open &Windows Default apps settings after install",
    setup_launch: "&Launch RE:Notepad after install",
    setup_install: "&Install",
    setup_failed: "Setup could not finish: ",
    setup_needs_admin: "Installing for all users needs administrator permission. Choose \"Just for me\" to install without it.",
    setup_bad_dir: "Enter a full folder path, for example C:\\Apps\\RENotepad.",
    setup_done: "RE:Notepad {version} is installed.",
    uninstall_title: "Uninstall RE:Notepad",
    uninstall_confirm: "Remove RE:Notepad, its shortcuts and its file type entries from this PC? Your settings and your documents stay.",
    uninstall_button: "Uninstall",
    uninstall_done: "RE:Notepad was removed from this PC.",
    uninstall_not_installed: "RE:Notepad is not installed for this user or for all users.",
};

pub const ZH_CN: Strings = Strings {
    menu_file: "文件(&F)",
    menu_edit: "编辑(&E)",
    menu_view: "查看(&V)",

    file_new_tab: "新建标签页(&N)\tCtrl+N",
    file_new_window: "新建窗口(&W)\tCtrl+Shift+N",
    file_open: "打开(&O)...\tCtrl+O",
    file_open_folder: "打开文件夹(&E)...",
    file_quick_open: "快速打开(&Q)...\tCtrl+Shift+P",
    file_recent: "最近打开的文件(&F)",
    file_save: "保存(&S)\tCtrl+S",
    file_save_as: "另存为(&A)...\tCtrl+Shift+S",
    file_save_all: "全部保存(&L)",
    file_pin: "固定到跳转列表(&J)",
    file_page_setup: "页面设置(&U)...",
    file_print: "打印(&P)...\tCtrl+P",
    file_close_tab: "关闭标签页(&C)\tCtrl+W",
    file_close_window: "关闭窗口(&D)\tCtrl+Shift+W",
    file_exit: "退出(&X)",

    edit_undo: "撤销(&U)\tCtrl+Z",
    edit_redo: "重做(&Y)\tCtrl+Y",
    edit_cut: "剪切(&T)\tCtrl+X",
    edit_copy: "复制(&C)\tCtrl+C",
    edit_paste: "粘贴(&P)\tCtrl+V",
    edit_delete: "删除(&E)\tDel",
    edit_find: "查找(&F)...\tCtrl+F",
    edit_find_next: "查找下一个(&N)\tF3",
    edit_find_prev: "查找上一个(&V)\tShift+F3",
    edit_replace: "替换(&R)...\tCtrl+H",
    edit_goto: "转到(&G)...\tCtrl+G",
    edit_select_all: "全选(&A)\tCtrl+A",
    edit_time_date: "时间/日期(&D)\tF5",
    edit_duplicate: "复制当前行(&H)\tCtrl+D",
    edit_format_json: "格式化 JSON(&J)\tShift+Alt+F",
    edit_bookmarks: "书签(&B)",
    edit_bookmark_toggle: "切换书签(&T)\tCtrl+F2",
    edit_bookmark_next: "下一个书签(&N)\tF2",
    edit_bookmark_prev: "上一个书签(&P)\tShift+F2",
    edit_bookmark_clear: "清除所有书签(&C)",
    edit_bookmark_delete_lines: "删除已加书签的行(&D)",
    edit_bookmark_remove_unbookmarked: "移除未加书签的行(&R)",
    edit_line_ops: "行操作(&O)",
    edit_line_remove_empty: "移除空行(&E)",
    edit_line_remove_blank: "移除空白行(&B)",
    edit_line_remove_dupes: "移除重复行(&D)",
    edit_line_sort_asc: "按升序排列行(&A)",
    edit_line_sort_desc: "按降序排列行(&Z)",
    edit_line_trim_trailing: "清除行尾空格(&T)\tAlt+Shift+S",
    edit_font: "字体(&Z)...",

    view_zoom: "缩放(&Z)",
    view_zoom_in: "放大(&I)\tCtrl+Plus",
    view_zoom_out: "缩小(&O)\tCtrl+Minus",
    view_zoom_reset: "恢复默认缩放(&R)\tCtrl+0",
    view_status_bar: "状态栏(&S)",
    view_word_wrap: "自动换行(&W)",
    view_syntax: "语法高亮(&Y)",
    view_follow_tail: "实时跟踪尾部(&T)",
    view_line_numbers: "行号(&L)",
    view_outline: "大纲(&O)...\tCtrl+Shift+O",
    view_folder_pane: "文件夹面板(&F)\tCtrl+B",
    view_reveal_file: "在面板中定位当前文件(&R)",
    view_markdown_preview: "Markdown 预览(&M)\tCtrl+Shift+M",
    view_split_markdown: "Markdown 分屏实时预览(&K)\tCtrl+Alt+M",
    view_split_tabs: "拆分视图（左右并排）(&B)\tCtrl+Alt+S",

    btn_preview: "预览",
    btn_edit: "编辑",
    btn_view_code: "查看代码",
    btn_view_hex: "查看十六进制",
    btn_view_image: "查看图片",
    btn_view_table: "查看表格",
    btn_view_raw: "查看原文",
    btn_set_default: "设为默认应用",

    tree_open: "打开(&O)\tEnter",
    tree_open_new_window: "在新窗口中打开(&W)",
    tree_collapse: "折叠(&C)",
    tree_expand: "展开(&E)",
    tree_set_root: "设为根目录(&R)",
    tree_open_folder: "打开文件夹(&F)...",
    tree_refresh: "刷新(&E)\tF5",
    tree_collapse_all: "全部折叠(&L)",
    tree_show_hidden: "显示隐藏项目(&H)",
    tree_close_folder: "关闭文件夹(&C)",
    tree_reveal_explorer: "在文件资源管理器中显示(&X)",
    tree_copy_path: "复制路径(&P)",
    tree_copy_rel_path: "复制相对路径(&T)",
    tree_new_file: "新建文件(&N)",
    tree_new_folder: "新建文件夹(&D)",
    tree_rename: "重命名(&M)\tF2",
    tree_delete: "删除(&S)\tDel",

    settings_dark_mode: "深色模式(&D)",
    settings_backdrop: "窗口背景效果(&B)",
    settings_backdrop_none: "无（经典）(&N)",
    settings_backdrop_mica: "云母 Mica (Windows 11)(&C)",
    settings_backdrop_acrylic: "亚克力 Acrylic (Windows 11)(&A)",
    settings_opacity: "不透明度(&O)...",
    dlg_opacity_title: "不透明度",
    dlg_opacity_desc: "调整窗口透明度（40%–100%）。",
    dlg_opacity_reset: "重置 (100%)(&R)",
    tip_pin_jumplist: "固定到任务栏跳转列表",
    tip_pinned_jumplist: "已固定到任务栏跳转列表",
    msg_pin_failed: "无法固定到跳转列表",
    msg_pin_save_first: "请先保存文件，然后再固定",
    msg_pin_already: "已固定到跳转列表",
    msg_pin_done: "已固定到任务栏跳转列表",
    file_no_recent: "无最近使用的文件",
    file_clear_recent: "清除最近使用的文件(&C)",
    file_pin_recent_submenu: "将最近文件固定到跳转列表(&P)",
    ctx_close_this_pane: "关闭当前分屏",
    settings_language: "语言(&L)",
    settings_lang_auto: "自动跟随系统(&A)",
    settings_lang_en: "English (&E)",
    settings_lang_zh_cn: "简体中文(&C)",
    settings_check_updates: "检查更新(&U)",
    settings_auto_updates: "启动时自动检查更新(&S)",
    settings_format_json: "打开压缩的 JSON 文件时自动格式化(&F)",
    settings_open_in_existing: "在现有窗口中打开文件(&E)",
    settings_autosave: "自动保存并恢复会话(&A)",
    settings_smooth_scroll: "平滑滚动(&M)",
    settings_modal_mode: "模式编辑(&V)",
    settings_modal_off: "关闭(&O)",
    settings_modal_vim: "Vim(&V)",
    settings_modal_helix: "Helix(&H)",
    btn_split_view: "分屏视图",
    split_single: "单窗格（关闭）",
    split_columns: "多列分屏",
    split_rows: "多行分屏",
    split_grid: "网格 (2×2)",
    split_bsp: "二叉分屏 (BSP)",
    split_main_stack: "主次堆叠",
    split_add_pane: "添加窗格",
    split_close_pane: "关闭当前分屏窗格",
    tree_display_in_split: "在分屏视图中显示",
    tree_split_pane: "窗格",
    tree_split_new_pane: "在新的分屏窗格中打开",
    settings_import_pins: "从记事本导入固定文件(&I)",
    settings_file_assoc: "文件关联(&T)...",
    settings_about_prefix: "关于(&G)",

    dlg_goto_title: "转到行",
    dlg_goto_label: "行号",
    dlg_goto_ok: "转到",
    dlg_goto_err: "行号超过了总行数",
    dlg_cancel: "取消",
    dlg_create: "创建",
    dlg_new_file: "新建文件",
    dlg_new_folder: "新建文件夹",
    dlg_name_in_prefix: "名称（位于",
    dlg_name_in_suffix: "）",

    untitled: "无标题",
    status_ln: "行",
    status_col: "列",
    status_char_singular: "个字符",
    status_char_plural: "个字符",
    status_of: "/",
    status_large_file: "大文件",
    status_hex_ro: "十六进制，只读",
    status_binary_ro: "二进制，只读",
    status_org_preview: "Org 预览",
    status_rtf_preview: "RTF 预览",
    status_docx_preview: "DOCX 预览",
    status_md_preview: "Markdown 预览",
    // EOL labels stay as technical names (Windows (CRLF) / Unix (LF) / Classic Mac (CR)):
    // Windows 10/11 Notepad in zh-CN shows the same line-ending names untranslated.
    status_eol_crlf: "Windows (CRLF)",
    status_eol_lf: "Unix (LF)",
    status_eol_cr: "Classic Mac (CR)",
    status_word_match_one: "1 个匹配",
    status_word_match_many_suffix: "个匹配",
    mode_vim_normal: "普通",
    mode_vim_insert: "插入",
    mode_vim_visual: "可视",
    mode_vim_select: "选择",
    mode_helix_normal: "Helix 普通",
    mode_helix_insert: "Helix 插入",
    mode_helix_select: "Helix 选择",

    dlg_ok: "确定",
    dlg_yes: "是(&Y)",
    dlg_no: "否(&N)",
    dlg_open: "打开",
    dlg_save: "保存(&S)",
    dlg_dont_save: "不保存(&N)",
    dlg_delete: "删除(&D)",
    dlg_reload: "重新加载(&R)",
    dlg_keep_mine: "保留当前(&K)",
    dlg_update_now: "立即更新(&U)",
    dlg_open_release_page: "打开发布页面",
    dlg_later: "稍后",

    find_title: "查找",
    replace_title: "替换",
    find_what: "查找内容:",
    replace_with: "替换为(&P):",
    find_match_case: "区分大小写(&C)",
    find_wrap_around: "循环(&G)",
    find_direction: "方向",
    find_up: "向上(&U)",
    find_down: "向下(&D)",
    find_next_btn: "查找下一个(&F)",
    find_replace_btn: "替换(&R)",
    find_replace_all_btn: "全部替换(&A)",
    find_count_btn: "计数(&O)",
    find_in_selection: "在选区中(&S)",
    find_search_mode: "搜索模式",
    find_mode_normal: "普通(&N)",
    find_mode_extended: "扩展 (\\n, \\r, \\t, \\0, \\x...)(&X)",
    find_mode_regex: "正则表达式(&E)",
    find_dot_newline: ". 匹配换行符(&W)",
    find_matches_one: "1 个匹配",
    find_matches_many_suffix: "个匹配",
    find_replaced_one: "已替换 1 处",
    find_replaced_prefix: "已替换",
    find_replaced_suffix: "处",
    find_invalid_regex_prefix: "无效的正则表达式:",
    find_cannot_find_prefix: "找不到",
    find_wrapped_top: "已从顶部查找下一个",
    find_wrapped_bottom: "已从底部查找下一个",

    pwd_title: "需要密码",
    pwd_empty_err: "请输入文档密码。",
    pwd_prompt_suffix: "受密码保护。请输入密码以打开。",
    pwd_protected_suffix: "受密码保护。",
    about_version_prefix: "版本",
    about_by: "作者：Nikko Gonzales",
    about_story: "使用 Rust 重建的原生 Win32 增强版记事本，结合了 Windows 10 记事本的核心行为与现代 Windows 11 界面。\n\n完整支持经典编码、混合换行符、.LOG 时间戳和查找/替换，并扩展了标签页、默认深色模式、语法高亮、文件夹面板、快速打开、Markdown 预览，以及 PDF、CSV/TSV、电子表格、Word、RTF、图片、SVG 和 ZIP 压缩包内置查看器。\n\n快速、离线、专注：无 Copilot、无 Bing、无需登录、无遥测。\n\n基于 MIT 协议开源。",
    assoc_title: "文件关联",
    assoc_header: "选择要为 RENotepad 注册的扩展名，然后在 Windows 设置中设为默认应用：",
    assoc_add_ext: "添加扩展名(&A)",
    assoc_remove: "移除(&R)",
    assoc_win_defaults: "Windows 默认应用(&W)...",

    prompt_save_prefix: "是否将更改保存到",
    prompt_create_missing_1: "找不到文件",
    prompt_create_missing_2: "。\n\n是否创建新文件？",
    prompt_reload_body: "此文件已被其他程序修改。\n是否重新加载？",
    prompt_overwrite_body: "此文件自打开后已被其他程序修改。\n保存将覆盖那些更改。",
    prompt_overwrite_deleted_body: "此文件自打开后已被其他程序删除或移动。\n保存将重新创建该文件。",
    prompt_unicode_ansi: "此文件包含 Unicode 格式的字符，如果以 ANSI 编码保存将会丢失。要保留 Unicode 信息，请点击“取消”，然后在“编码”下拉列表中选择一种 Unicode 编码。是否继续？",
    prompt_delete_unsaved_suffix: "已打开且有未保存的更改。\n\n仍要将其移至回收站吗？标签页会保持打开，您仍可以保存文本。",
    dlg_import_pins_title: "从记事本导入固定文件",
    dlg_update_avail_title: "发现新版本",
    dlg_check_updates_title: "检查更新",
    msg_update_avail_1: "已发布，当前版本为",
    msg_update_avail_2: "点击“立即更新”将自动下载、校验并安装新版本。",
    msg_update_up_to_date: "已是最新版本。",
    msg_update_failed: "无法检查更新。",

    msg_checking_updates: "正在检查更新…",
    msg_importing_pins: "正在从记事本导入固定文件…",
    msg_json_already_formatted: "此 JSON 已格式化。",
    msg_json_too_deep: "JSON 嵌套过深，无法格式化。",
    msg_json_invalid_prefix: "无效 JSON，位于",
    msg_json_formatted_on_open: "已格式化压缩的 JSON，保存即可保留新排版。",
    msg_following_tail: "正在实时跟踪文件尾部。",
    msg_open_file_or_folder_first: "请先打开文件或文件夹。",
    msg_widen_for_folder_pane: "请加宽窗口以显示文件夹面板。",
    msg_save_first_to_reveal: "请先保存文件，才能在文件夹面板中定位。",
    msg_file_outside_folder: "当前文件不在已打开的文件夹内。",
    msg_no_bookmarks: "此文档中没有书签。",
    outline_title: "大纲",
    outline_filter_placeholder: "筛选标题...",
    msg_no_headings: "此文档中未找到 Markdown 或 Org 标题。",
    quick_open_title: "快速打开",
    explorer_loading: "正在加载...",
    explorer_cant_open_prefix: "无法打开此文件夹：",
    explorer_items_shown: "共 {total} 项，已显示 {shown} 项",
    explorer_link_suffix: "（链接）",
    explorer_filter_placeholder: "筛选文件...",
    explorer_filter_tip: "按名称或路径筛选文件（Esc 清除，向下键进入结果）",
    explorer_filter_showing: "共 {total} 个匹配项，已显示 {shown} 个",
    explorer_filter_none: "没有匹配的文件",
    explorer_filter_searching: "正在搜索...",
    image_render_failed_prefix: "无法渲染图片：",
    image_render_failed_suffix: "\n请使用菜单栏按钮查看原始代码或十六进制。",
    docx_open_failed_prefix: "打开 DOCX 失败：",
    docx_parse_failed_prefix: "解析 DOCX 失败：",
    docx_parse_xml_failed_prefix: "解析 DOCX XML 失败：",
    docx_entry_prefix: "条目 ",
    docx_missing_prefix: "缺少条目 ",
    docx_missing_suffix: "：",
    docx_read_failed_prefix: "读取条目 ",
    docx_read_failed_suffix: " 失败：",
    docx_too_large_mid_size: " 过大（",
    docx_too_large_mid_after_size: "），无法安全打开（XML 上限 ",
    docx_too_large_mid_plain: " 过大，无法安全打开（XML 上限 ",
    docx_too_large_suffix: " 字节）。",
    docx_invalid_utf8_mid: " 不是有效的 UTF-8 XML：",
    table_spreadsheet_open_failed_prefix: "打开电子表格失败：",
    table_read_sheet_prefix: "读取工作表 ",
    table_read_sheet_suffix: " 失败：",
    table_zip_open_failed_prefix: "打开 ZIP 失败：",
    table_zip_invalid_prefix: "ZIP 压缩包无效：",
    zip_col_name: "名称",
    zip_col_size: "大小",
    zip_col_packed: "压缩后大小",
    zip_col_ratio: "压缩率",
    zip_col_modified: "修改时间",
    zip_entry_one: "个条目",
    zip_entry_many: "个条目",
    zip_summary_template: "{count} {word} · {size}（已压缩 {packed}）",
    file_too_large_prefix: "文件 ",
    file_too_large_mid: " 对 ",
    file_too_large_suffix: " 过大，无法打开。",
    setup_window_title: "RE:Notepad 安装程序",
    setup_heading: "安装 RE:Notepad {version}",
    setup_subtitle: "用 Rust 重建的 Windows 10 记事本，采用 Windows 11 外观。",
    setup_scope: "安装对象：",
    setup_scope_me: "仅为我安装（无需管理员权限）(&J)",
    setup_scope_all: "所有用户（需要管理员权限）(&A)",
    setup_dir: "安装位置：",
    setup_browse: "浏览(&B)...",
    setup_desktop: "创建桌面快捷方式(&D)",
    setup_edit_with: "在文件右键菜单中添加“使用 RENotepad 编辑”(&E)",
    setup_pins: "导入记事本中已固定的文件(&P)",
    setup_default_apps: "安装后打开 Windows 默认应用设置(&W)",
    setup_launch: "安装后启动 RE:Notepad(&L)",
    setup_install: "安装(&I)",
    setup_failed: "安装未能完成：",
    setup_needs_admin: "为所有用户安装需要管理员权限。选择“仅为我安装”即可无需管理员权限安装。",
    setup_bad_dir: "请输入完整的文件夹路径，例如 C:\\Apps\\RENotepad。",
    setup_done: "RE:Notepad {version} 已安装。",
    uninstall_title: "卸载 RE:Notepad",
    uninstall_confirm: "要从此电脑中移除 RE:Notepad 及其快捷方式和文件类型关联吗？你的设置和文档会保留。",
    uninstall_button: "卸载",
    uninstall_done: "已从此电脑中移除 RE:Notepad。",
    uninstall_not_installed: "RE:Notepad 未为当前用户或所有用户安装。",
};

#[cfg(test)]
mod tests {
    use super::*;

    fn all_entries(s: &Strings) -> Vec<(&'static str, &'static str)> {
        vec![
            ("menu_file", s.menu_file),
            ("menu_edit", s.menu_edit),
            ("menu_view", s.menu_view),
            ("file_new_tab", s.file_new_tab),
            ("file_new_window", s.file_new_window),
            ("file_open", s.file_open),
            ("file_open_folder", s.file_open_folder),
            ("file_quick_open", s.file_quick_open),
            ("file_recent", s.file_recent),
            ("file_save", s.file_save),
            ("file_save_as", s.file_save_as),
            ("file_save_all", s.file_save_all),
            ("file_pin", s.file_pin),
            ("file_page_setup", s.file_page_setup),
            ("file_print", s.file_print),
            ("file_close_tab", s.file_close_tab),
            ("file_close_window", s.file_close_window),
            ("file_exit", s.file_exit),
            ("edit_undo", s.edit_undo),
            ("edit_redo", s.edit_redo),
            ("edit_cut", s.edit_cut),
            ("edit_copy", s.edit_copy),
            ("edit_paste", s.edit_paste),
            ("edit_delete", s.edit_delete),
            ("edit_find", s.edit_find),
            ("edit_find_next", s.edit_find_next),
            ("edit_find_prev", s.edit_find_prev),
            ("edit_replace", s.edit_replace),
            ("edit_goto", s.edit_goto),
            ("edit_select_all", s.edit_select_all),
            ("edit_time_date", s.edit_time_date),
            ("edit_duplicate", s.edit_duplicate),
            ("edit_format_json", s.edit_format_json),
            ("edit_bookmarks", s.edit_bookmarks),
            ("edit_bookmark_toggle", s.edit_bookmark_toggle),
            ("edit_bookmark_next", s.edit_bookmark_next),
            ("edit_bookmark_prev", s.edit_bookmark_prev),
            ("edit_bookmark_clear", s.edit_bookmark_clear),
            ("edit_bookmark_delete_lines", s.edit_bookmark_delete_lines),
            ("edit_bookmark_remove_unbookmarked", s.edit_bookmark_remove_unbookmarked),
            ("edit_line_ops", s.edit_line_ops),
            ("edit_line_remove_empty", s.edit_line_remove_empty),
            ("edit_line_remove_blank", s.edit_line_remove_blank),
            ("edit_line_remove_dupes", s.edit_line_remove_dupes),
            ("edit_line_sort_asc", s.edit_line_sort_asc),
            ("edit_line_sort_desc", s.edit_line_sort_desc),
            ("edit_line_trim_trailing", s.edit_line_trim_trailing),
            ("edit_font", s.edit_font),
            ("view_zoom", s.view_zoom),
            ("view_zoom_in", s.view_zoom_in),
            ("view_zoom_out", s.view_zoom_out),
            ("view_zoom_reset", s.view_zoom_reset),
            ("view_status_bar", s.view_status_bar),
            ("view_word_wrap", s.view_word_wrap),
            ("view_syntax", s.view_syntax),
            ("view_follow_tail", s.view_follow_tail),
            ("view_line_numbers", s.view_line_numbers),
            ("view_outline", s.view_outline),
            ("view_folder_pane", s.view_folder_pane),
            ("view_reveal_file", s.view_reveal_file),
            ("view_markdown_preview", s.view_markdown_preview),
            ("view_split_markdown", s.view_split_markdown),
            ("view_split_tabs", s.view_split_tabs),
            ("btn_preview", s.btn_preview),
            ("btn_edit", s.btn_edit),
            ("btn_view_code", s.btn_view_code),
            ("btn_view_hex", s.btn_view_hex),
            ("btn_view_image", s.btn_view_image),
            ("btn_view_table", s.btn_view_table),
            ("btn_view_raw", s.btn_view_raw),
            ("btn_set_default", s.btn_set_default),
            ("tree_open", s.tree_open),
            ("tree_open_new_window", s.tree_open_new_window),
            ("tree_collapse", s.tree_collapse),
            ("tree_expand", s.tree_expand),
            ("tree_set_root", s.tree_set_root),
            ("tree_open_folder", s.tree_open_folder),
            ("tree_refresh", s.tree_refresh),
            ("tree_collapse_all", s.tree_collapse_all),
            ("tree_show_hidden", s.tree_show_hidden),
            ("tree_close_folder", s.tree_close_folder),
            ("tree_reveal_explorer", s.tree_reveal_explorer),
            ("tree_copy_path", s.tree_copy_path),
            ("tree_copy_rel_path", s.tree_copy_rel_path),
            ("tree_new_file", s.tree_new_file),
            ("tree_new_folder", s.tree_new_folder),
            ("tree_rename", s.tree_rename),
            ("tree_delete", s.tree_delete),
            ("settings_dark_mode", s.settings_dark_mode),
            ("settings_backdrop", s.settings_backdrop),
            ("settings_backdrop_none", s.settings_backdrop_none),
            ("settings_backdrop_mica", s.settings_backdrop_mica),
            ("settings_backdrop_acrylic", s.settings_backdrop_acrylic),
            ("settings_opacity", s.settings_opacity),
            ("dlg_opacity_title", s.dlg_opacity_title),
            ("dlg_opacity_desc", s.dlg_opacity_desc),
            ("dlg_opacity_reset", s.dlg_opacity_reset),
            ("tip_pin_jumplist", s.tip_pin_jumplist),
            ("tip_pinned_jumplist", s.tip_pinned_jumplist),
            ("msg_pin_failed", s.msg_pin_failed),
            ("msg_pin_save_first", s.msg_pin_save_first),
            ("msg_pin_already", s.msg_pin_already),
            ("msg_pin_done", s.msg_pin_done),
            ("file_no_recent", s.file_no_recent),
            ("file_clear_recent", s.file_clear_recent),
            ("file_pin_recent_submenu", s.file_pin_recent_submenu),
            ("ctx_close_this_pane", s.ctx_close_this_pane),
            ("settings_language", s.settings_language),
            ("settings_lang_auto", s.settings_lang_auto),
            ("settings_lang_en", s.settings_lang_en),
            ("settings_lang_zh_cn", s.settings_lang_zh_cn),
            ("settings_check_updates", s.settings_check_updates),
            ("settings_auto_updates", s.settings_auto_updates),
            ("settings_format_json", s.settings_format_json),
            ("settings_open_in_existing", s.settings_open_in_existing),
            ("settings_autosave", s.settings_autosave),
            ("settings_smooth_scroll", s.settings_smooth_scroll),
            ("settings_modal_mode", s.settings_modal_mode),
            ("settings_modal_off", s.settings_modal_off),
            ("settings_modal_vim", s.settings_modal_vim),
            ("settings_modal_helix", s.settings_modal_helix),
            ("btn_split_view", s.btn_split_view),
            ("split_single", s.split_single),
            ("split_columns", s.split_columns),
            ("split_rows", s.split_rows),
            ("split_grid", s.split_grid),
            ("split_bsp", s.split_bsp),
            ("split_main_stack", s.split_main_stack),
            ("split_add_pane", s.split_add_pane),
            ("split_close_pane", s.split_close_pane),
            ("tree_display_in_split", s.tree_display_in_split),
            ("tree_split_pane", s.tree_split_pane),
            ("tree_split_new_pane", s.tree_split_new_pane),
            ("settings_import_pins", s.settings_import_pins),
            ("settings_file_assoc", s.settings_file_assoc),
            ("settings_about_prefix", s.settings_about_prefix),
            ("dlg_goto_title", s.dlg_goto_title),
            ("dlg_goto_label", s.dlg_goto_label),
            ("dlg_goto_ok", s.dlg_goto_ok),
            ("dlg_goto_err", s.dlg_goto_err),
            ("dlg_cancel", s.dlg_cancel),
            ("dlg_create", s.dlg_create),
            ("dlg_new_file", s.dlg_new_file),
            ("dlg_new_folder", s.dlg_new_folder),
            ("dlg_name_in_prefix", s.dlg_name_in_prefix),
            ("dlg_name_in_suffix", s.dlg_name_in_suffix),
            ("untitled", s.untitled),
            ("status_ln", s.status_ln),
            ("status_col", s.status_col),
            ("status_char_singular", s.status_char_singular),
            ("status_char_plural", s.status_char_plural),
            ("status_of", s.status_of),
            ("status_large_file", s.status_large_file),
            ("status_hex_ro", s.status_hex_ro),
            ("status_binary_ro", s.status_binary_ro),
            ("status_org_preview", s.status_org_preview),
            ("status_rtf_preview", s.status_rtf_preview),
            ("status_docx_preview", s.status_docx_preview),
            ("status_md_preview", s.status_md_preview),
            ("status_eol_crlf", s.status_eol_crlf),
            ("status_eol_lf", s.status_eol_lf),
            ("status_eol_cr", s.status_eol_cr),
            ("status_word_match_one", s.status_word_match_one),
            ("status_word_match_many_suffix", s.status_word_match_many_suffix),
            ("mode_vim_normal", s.mode_vim_normal),
            ("mode_vim_insert", s.mode_vim_insert),
            ("mode_vim_visual", s.mode_vim_visual),
            ("mode_vim_select", s.mode_vim_select),
            ("mode_helix_normal", s.mode_helix_normal),
            ("mode_helix_insert", s.mode_helix_insert),
            ("mode_helix_select", s.mode_helix_select),
            ("dlg_ok", s.dlg_ok),
            ("dlg_yes", s.dlg_yes),
            ("dlg_no", s.dlg_no),
            ("dlg_open", s.dlg_open),
            ("dlg_save", s.dlg_save),
            ("dlg_dont_save", s.dlg_dont_save),
            ("dlg_delete", s.dlg_delete),
            ("dlg_reload", s.dlg_reload),
            ("dlg_keep_mine", s.dlg_keep_mine),
            ("dlg_update_now", s.dlg_update_now),
            ("dlg_open_release_page", s.dlg_open_release_page),
            ("dlg_later", s.dlg_later),
            ("find_title", s.find_title),
            ("replace_title", s.replace_title),
            ("find_what", s.find_what),
            ("replace_with", s.replace_with),
            ("find_match_case", s.find_match_case),
            ("find_wrap_around", s.find_wrap_around),
            ("find_direction", s.find_direction),
            ("find_up", s.find_up),
            ("find_down", s.find_down),
            ("find_next_btn", s.find_next_btn),
            ("find_replace_btn", s.find_replace_btn),
            ("find_replace_all_btn", s.find_replace_all_btn),
            ("find_count_btn", s.find_count_btn),
            ("find_in_selection", s.find_in_selection),
            ("find_search_mode", s.find_search_mode),
            ("find_mode_normal", s.find_mode_normal),
            ("find_mode_extended", s.find_mode_extended),
            ("find_mode_regex", s.find_mode_regex),
            ("find_dot_newline", s.find_dot_newline),
            ("find_matches_one", s.find_matches_one),
            ("find_matches_many_suffix", s.find_matches_many_suffix),
            ("find_replaced_one", s.find_replaced_one),
            ("find_replaced_prefix", s.find_replaced_prefix),
            ("find_replaced_suffix", s.find_replaced_suffix),
            ("find_invalid_regex_prefix", s.find_invalid_regex_prefix),
            ("find_cannot_find_prefix", s.find_cannot_find_prefix),
            ("find_wrapped_top", s.find_wrapped_top),
            ("find_wrapped_bottom", s.find_wrapped_bottom),
            ("pwd_title", s.pwd_title),
            ("pwd_empty_err", s.pwd_empty_err),
            ("pwd_prompt_suffix", s.pwd_prompt_suffix),
            ("pwd_protected_suffix", s.pwd_protected_suffix),
            ("about_version_prefix", s.about_version_prefix),
            ("about_by", s.about_by),
            ("about_story", s.about_story),
            ("assoc_title", s.assoc_title),
            ("assoc_header", s.assoc_header),
            ("assoc_add_ext", s.assoc_add_ext),
            ("assoc_remove", s.assoc_remove),
            ("assoc_win_defaults", s.assoc_win_defaults),
            ("prompt_save_prefix", s.prompt_save_prefix),
            ("prompt_create_missing_1", s.prompt_create_missing_1),
            ("prompt_create_missing_2", s.prompt_create_missing_2),
            ("prompt_reload_body", s.prompt_reload_body),
        ("prompt_overwrite_body", s.prompt_overwrite_body),
        ("prompt_overwrite_deleted_body", s.prompt_overwrite_deleted_body),
            ("prompt_unicode_ansi", s.prompt_unicode_ansi),
            ("prompt_delete_unsaved_suffix", s.prompt_delete_unsaved_suffix),
            ("dlg_import_pins_title", s.dlg_import_pins_title),
            ("dlg_update_avail_title", s.dlg_update_avail_title),
            ("dlg_check_updates_title", s.dlg_check_updates_title),
            ("msg_update_avail_1", s.msg_update_avail_1),
            ("msg_update_avail_2", s.msg_update_avail_2),
            ("msg_update_up_to_date", s.msg_update_up_to_date),
            ("msg_update_failed", s.msg_update_failed),
            ("msg_checking_updates", s.msg_checking_updates),
            ("msg_importing_pins", s.msg_importing_pins),
            ("msg_json_already_formatted", s.msg_json_already_formatted),
            ("msg_json_too_deep", s.msg_json_too_deep),
            ("msg_json_invalid_prefix", s.msg_json_invalid_prefix),
            ("msg_json_formatted_on_open", s.msg_json_formatted_on_open),
            ("msg_following_tail", s.msg_following_tail),
            ("msg_open_file_or_folder_first", s.msg_open_file_or_folder_first),
            ("msg_widen_for_folder_pane", s.msg_widen_for_folder_pane),
            ("msg_save_first_to_reveal", s.msg_save_first_to_reveal),
            ("msg_file_outside_folder", s.msg_file_outside_folder),
            ("msg_no_bookmarks", s.msg_no_bookmarks),
            ("outline_title", s.outline_title),
            ("outline_filter_placeholder", s.outline_filter_placeholder),
            ("msg_no_headings", s.msg_no_headings),
            ("quick_open_title", s.quick_open_title),
            ("explorer_loading", s.explorer_loading),
            ("explorer_cant_open_prefix", s.explorer_cant_open_prefix),
            ("explorer_items_shown", s.explorer_items_shown),
            ("explorer_link_suffix", s.explorer_link_suffix),
            ("explorer_filter_placeholder", s.explorer_filter_placeholder),
            ("explorer_filter_tip", s.explorer_filter_tip),
            ("explorer_filter_showing", s.explorer_filter_showing),
            ("explorer_filter_none", s.explorer_filter_none),
            ("explorer_filter_searching", s.explorer_filter_searching),
            ("image_render_failed_prefix", s.image_render_failed_prefix),
            ("image_render_failed_suffix", s.image_render_failed_suffix),
            ("docx_open_failed_prefix", s.docx_open_failed_prefix),
            ("docx_parse_failed_prefix", s.docx_parse_failed_prefix),
            ("docx_parse_xml_failed_prefix", s.docx_parse_xml_failed_prefix),
            ("docx_entry_prefix", s.docx_entry_prefix),
            ("docx_missing_prefix", s.docx_missing_prefix),
            ("docx_missing_suffix", s.docx_missing_suffix),
            ("docx_read_failed_prefix", s.docx_read_failed_prefix),
            ("docx_read_failed_suffix", s.docx_read_failed_suffix),
            ("docx_too_large_mid_size", s.docx_too_large_mid_size),
            ("docx_too_large_mid_after_size", s.docx_too_large_mid_after_size),
            ("docx_too_large_mid_plain", s.docx_too_large_mid_plain),
            ("docx_too_large_suffix", s.docx_too_large_suffix),
            ("docx_invalid_utf8_mid", s.docx_invalid_utf8_mid),
            ("table_spreadsheet_open_failed_prefix", s.table_spreadsheet_open_failed_prefix),
            ("table_read_sheet_prefix", s.table_read_sheet_prefix),
            ("table_read_sheet_suffix", s.table_read_sheet_suffix),
            ("table_zip_open_failed_prefix", s.table_zip_open_failed_prefix),
            ("table_zip_invalid_prefix", s.table_zip_invalid_prefix),
            ("zip_col_name", s.zip_col_name),
            ("zip_col_size", s.zip_col_size),
            ("zip_col_packed", s.zip_col_packed),
            ("zip_col_ratio", s.zip_col_ratio),
            ("zip_col_modified", s.zip_col_modified),
            ("zip_entry_one", s.zip_entry_one),
            ("zip_entry_many", s.zip_entry_many),
            ("zip_summary_template", s.zip_summary_template),
            ("file_too_large_prefix", s.file_too_large_prefix),
            ("file_too_large_mid", s.file_too_large_mid),
            ("file_too_large_suffix", s.file_too_large_suffix),
            ("setup_window_title", s.setup_window_title),
            ("setup_heading", s.setup_heading),
            ("setup_subtitle", s.setup_subtitle),
            ("setup_scope", s.setup_scope),
            ("setup_scope_me", s.setup_scope_me),
            ("setup_scope_all", s.setup_scope_all),
            ("setup_dir", s.setup_dir),
            ("setup_browse", s.setup_browse),
            ("setup_desktop", s.setup_desktop),
            ("setup_edit_with", s.setup_edit_with),
            ("setup_pins", s.setup_pins),
            ("setup_default_apps", s.setup_default_apps),
            ("setup_launch", s.setup_launch),
            ("setup_install", s.setup_install),
            ("setup_failed", s.setup_failed),
            ("setup_needs_admin", s.setup_needs_admin),
            ("setup_bad_dir", s.setup_bad_dir),
            ("setup_done", s.setup_done),
            ("uninstall_title", s.uninstall_title),
            ("uninstall_confirm", s.uninstall_confirm),
            ("uninstall_button", s.uninstall_button),
            ("uninstall_done", s.uninstall_done),
            ("uninstall_not_installed", s.uninstall_not_installed),
        ]
    }

    #[test]
    fn locale_resolution_auto_and_explicit() {
        assert_eq!(resolve_lang_from_langid(LangPref::Auto, 0x0804), Lang::ZhCn); // zh-CN
        assert_eq!(resolve_lang_from_langid(LangPref::Auto, 0x1004), Lang::ZhCn); // zh-SG
        assert_eq!(resolve_lang_from_langid(LangPref::Auto, 0x0409), Lang::En);   // en-US
        assert_eq!(resolve_lang_from_langid(LangPref::Auto, 0x0404), Lang::En);   // zh-TW
        assert_eq!(resolve_lang_from_langid(LangPref::Auto, 0x0411), Lang::En);   // ja-JP

        assert_eq!(resolve_lang_from_langid(LangPref::En, 0x0804), Lang::En);
        assert_eq!(resolve_lang_from_langid(LangPref::ZhCn, 0x0409), Lang::ZhCn);
    }

    #[test]
    fn lang_pref_dword_roundtrip() {
        assert_eq!(LangPref::from_dword(LangPref::Auto.to_dword()), LangPref::Auto);
        assert_eq!(LangPref::from_dword(LangPref::En.to_dword()), LangPref::En);
        assert_eq!(LangPref::from_dword(LangPref::ZhCn.to_dword()), LangPref::ZhCn);
        assert_eq!(LangPref::from_dword(-1), LangPref::Auto);
        assert_eq!(LangPref::from_dword(99), LangPref::Auto);
    }

    #[test]
    fn all_zh_cn_and_en_entries_are_non_empty_and_valid() {
        let en = all_entries(&EN);
        let zh = all_entries(&ZH_CN);
        assert_eq!(en.len(), zh.len());
        for (k, v) in &en {
            assert!(!v.trim().is_empty(), "EN entry {k} is empty");
            assert!(!v.contains('\0'), "EN entry {k} contains NUL");
        }
        for (k, v) in &zh {
            assert!(!v.trim().is_empty(), "ZH_CN entry {k} is empty");
            assert!(!v.contains('\0'), "ZH_CN entry {k} contains NUL");
        }
        // Top-level menus preserve Alt+F / Alt+E / Alt+V mnemonics in zh-CN too.
        assert!(ZH_CN.menu_file.contains("&F"));
        assert!(ZH_CN.menu_edit.contains("&E"));
        assert!(ZH_CN.menu_view.contains("&V"));
        // Verify CJK characters are present in zh-CN strings.
        assert!(ZH_CN.menu_file.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c)));
        assert!(ZH_CN.untitled.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c)));
        let has_cjk = |s: &str| s.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c));
        for (name, val) in [
            ("btn_set_default", ZH_CN.btn_set_default),
            ("btn_preview", ZH_CN.btn_preview),
            ("btn_edit", ZH_CN.btn_edit),
            ("btn_view_code", ZH_CN.btn_view_code),
            ("btn_view_hex", ZH_CN.btn_view_hex),
            ("btn_view_image", ZH_CN.btn_view_image),
            ("btn_view_table", ZH_CN.btn_view_table),
            ("btn_view_raw", ZH_CN.btn_view_raw),
            ("settings_backdrop", ZH_CN.settings_backdrop),
            ("settings_backdrop_none", ZH_CN.settings_backdrop_none),
            ("settings_backdrop_mica", ZH_CN.settings_backdrop_mica),
            ("settings_backdrop_acrylic", ZH_CN.settings_backdrop_acrylic),
            ("settings_opacity", ZH_CN.settings_opacity),
            ("dlg_opacity_title", ZH_CN.dlg_opacity_title),
            ("dlg_opacity_desc", ZH_CN.dlg_opacity_desc),
            ("dlg_opacity_reset", ZH_CN.dlg_opacity_reset),
            ("tip_pin_jumplist", ZH_CN.tip_pin_jumplist),
            ("tip_pinned_jumplist", ZH_CN.tip_pinned_jumplist),
            ("msg_pin_failed", ZH_CN.msg_pin_failed),
            ("msg_pin_save_first", ZH_CN.msg_pin_save_first),
            ("msg_pin_already", ZH_CN.msg_pin_already),
            ("msg_pin_done", ZH_CN.msg_pin_done),
            ("file_no_recent", ZH_CN.file_no_recent),
            ("file_clear_recent", ZH_CN.file_clear_recent),
            ("file_pin_recent_submenu", ZH_CN.file_pin_recent_submenu),
            ("ctx_close_this_pane", ZH_CN.ctx_close_this_pane),
            ("settings_open_in_existing", ZH_CN.settings_open_in_existing),
            ("settings_autosave", ZH_CN.settings_autosave),
            ("view_split_markdown", ZH_CN.view_split_markdown),
            ("view_split_tabs", ZH_CN.view_split_tabs),
            ("tree_open", ZH_CN.tree_open),
            ("tree_open_new_window", ZH_CN.tree_open_new_window),
            ("tree_reveal_explorer", ZH_CN.tree_reveal_explorer),
            ("tree_copy_path", ZH_CN.tree_copy_path),
            ("tree_new_file", ZH_CN.tree_new_file),
            ("tree_delete", ZH_CN.tree_delete),
            ("btn_split_view", ZH_CN.btn_split_view),
            ("split_single", ZH_CN.split_single),
            ("split_columns", ZH_CN.split_columns),
            ("split_rows", ZH_CN.split_rows),
            ("split_grid", ZH_CN.split_grid),
            ("split_bsp", ZH_CN.split_bsp),
            ("split_main_stack", ZH_CN.split_main_stack),
            ("split_add_pane", ZH_CN.split_add_pane),
            ("split_close_pane", ZH_CN.split_close_pane),
            ("tree_display_in_split", ZH_CN.tree_display_in_split),
            ("tree_split_pane", ZH_CN.tree_split_pane),
            ("tree_split_new_pane", ZH_CN.tree_split_new_pane),
            ("explorer_filter_placeholder", ZH_CN.explorer_filter_placeholder),
            ("explorer_filter_tip", ZH_CN.explorer_filter_tip),
            ("explorer_filter_showing", ZH_CN.explorer_filter_showing),
            ("explorer_filter_none", ZH_CN.explorer_filter_none),
            ("explorer_filter_searching", ZH_CN.explorer_filter_searching),
            ("setup_scope_me", ZH_CN.setup_scope_me),
            ("setup_scope_all", ZH_CN.setup_scope_all),
            ("setup_desktop", ZH_CN.setup_desktop),
            ("setup_edit_with", ZH_CN.setup_edit_with),
            ("setup_pins", ZH_CN.setup_pins),
            ("setup_launch", ZH_CN.setup_launch),
            ("setup_install", ZH_CN.setup_install),
            ("uninstall_confirm", ZH_CN.uninstall_confirm),
            ("uninstall_button", ZH_CN.uninstall_button),
        ] {
            assert!(has_cjk(val), "ZH_CN.{name} must contain localized Chinese text, got: {val}");
        }
    }

    #[test]
    fn menu_accelerators_are_unique_per_menu_in_en_and_zh_cn() {
        fn mnemonic(s: &str) -> Option<char> {
            let mut chars = s.chars();
            while let Some(c) = chars.next() {
                if c == '\t' { break; }
                if c == '&' {
                    let n = chars.next()?;
                    if n == '&' { continue; }
                    return Some(n.to_ascii_uppercase());
                }
            }
            None
        }
        fn check(lang: Lang, group: &str, items: &[(&str, &str)]) {
            let mut seen: Vec<(char, &str)> = Vec::new();
            for (name, text) in items {
                if let Some(m) = mnemonic(text) {
                    if let Some((_, prev)) = seen.iter().find(|(c, _)| *c == m) {
                        panic!("{lang:?} {group}: accelerator {m} duplicated: {prev} and {name} ({text})");
                    }
                    seen.push((m, name));
                }
            }
        }
        for lang in [Lang::En, Lang::ZhCn] {
            let s = strings_for(lang);
            check(lang, "top", &[("menu_file", s.menu_file), ("menu_edit", s.menu_edit), ("menu_view", s.menu_view), ("settings gear", s.settings_about_prefix)]);
            check(lang, "file", &[("file_new_tab", s.file_new_tab), ("file_new_window", s.file_new_window), ("file_open", s.file_open), ("file_open_folder", s.file_open_folder), ("file_quick_open", s.file_quick_open), ("file_recent", s.file_recent), ("file_save", s.file_save), ("file_save_as", s.file_save_as), ("file_save_all", s.file_save_all), ("file_pin", s.file_pin), ("file_page_setup", s.file_page_setup), ("file_print", s.file_print), ("file_close_tab", s.file_close_tab), ("file_close_window", s.file_close_window), ("file_exit", s.file_exit)]);
            check(lang, "edit", &[("edit_undo", s.edit_undo), ("edit_redo", s.edit_redo), ("edit_cut", s.edit_cut), ("edit_copy", s.edit_copy), ("edit_paste", s.edit_paste), ("edit_delete", s.edit_delete), ("edit_find", s.edit_find), ("edit_find_next", s.edit_find_next), ("edit_find_prev", s.edit_find_prev), ("edit_replace", s.edit_replace), ("edit_goto", s.edit_goto), ("edit_select_all", s.edit_select_all), ("edit_time_date", s.edit_time_date), ("edit_duplicate", s.edit_duplicate), ("edit_format_json", s.edit_format_json), ("edit_bookmarks", s.edit_bookmarks), ("edit_line_ops", s.edit_line_ops), ("edit_font", s.edit_font)]);
            check(lang, "bookmarks", &[("edit_bookmark_toggle", s.edit_bookmark_toggle), ("edit_bookmark_next", s.edit_bookmark_next), ("edit_bookmark_prev", s.edit_bookmark_prev), ("edit_bookmark_clear", s.edit_bookmark_clear), ("edit_bookmark_delete_lines", s.edit_bookmark_delete_lines), ("edit_bookmark_remove_unbookmarked", s.edit_bookmark_remove_unbookmarked)]);
            check(lang, "line-ops", &[("edit_line_remove_empty", s.edit_line_remove_empty), ("edit_line_remove_blank", s.edit_line_remove_blank), ("edit_line_remove_dupes", s.edit_line_remove_dupes), ("edit_line_sort_asc", s.edit_line_sort_asc), ("edit_line_sort_desc", s.edit_line_sort_desc), ("edit_line_trim_trailing", s.edit_line_trim_trailing)]);
            check(lang, "view", &[("view_zoom", s.view_zoom), ("view_status_bar", s.view_status_bar), ("view_word_wrap", s.view_word_wrap), ("view_syntax", s.view_syntax), ("view_follow_tail", s.view_follow_tail), ("view_line_numbers", s.view_line_numbers), ("view_outline", s.view_outline), ("view_folder_pane", s.view_folder_pane), ("view_reveal_file", s.view_reveal_file), ("view_markdown_preview", s.view_markdown_preview), ("view_split_markdown", s.view_split_markdown), ("view_split_tabs", s.view_split_tabs), ("btn_split_view", s.btn_split_view)]);
            check(lang, "zoom", &[("view_zoom_in", s.view_zoom_in), ("view_zoom_out", s.view_zoom_out), ("view_zoom_reset", s.view_zoom_reset)]);
            check(lang, "settings", &[("settings_dark_mode", s.settings_dark_mode), ("settings_backdrop", s.settings_backdrop), ("settings_opacity", s.settings_opacity), ("settings_language", s.settings_language), ("settings_check_updates", s.settings_check_updates), ("settings_auto_updates", s.settings_auto_updates), ("settings_format_json", s.settings_format_json), ("settings_open_in_existing", s.settings_open_in_existing), ("settings_autosave", s.settings_autosave), ("settings_smooth_scroll", s.settings_smooth_scroll), ("settings_modal_mode", s.settings_modal_mode), ("settings_import_pins", s.settings_import_pins), ("settings_file_assoc", s.settings_file_assoc), ("settings_about_prefix", s.settings_about_prefix)]);
            check(lang, "backdrop", &[("settings_backdrop_none", s.settings_backdrop_none), ("settings_backdrop_mica", s.settings_backdrop_mica), ("settings_backdrop_acrylic", s.settings_backdrop_acrylic)]);
            check(lang, "language", &[("settings_lang_auto", s.settings_lang_auto), ("settings_lang_en", s.settings_lang_en), ("settings_lang_zh_cn", s.settings_lang_zh_cn)]);
            check(lang, "modal", &[("settings_modal_off", s.settings_modal_off), ("settings_modal_vim", s.settings_modal_vim), ("settings_modal_helix", s.settings_modal_helix)]);
            check(lang, "tree-file", &[("tree_open", s.tree_open), ("tree_display_in_split", s.tree_display_in_split), ("tree_open_new_window", s.tree_open_new_window), ("tree_reveal_explorer", s.tree_reveal_explorer), ("tree_copy_path", s.tree_copy_path), ("tree_copy_rel_path", s.tree_copy_rel_path), ("tree_new_file", s.tree_new_file), ("tree_new_folder", s.tree_new_folder), ("tree_rename", s.tree_rename), ("tree_delete", s.tree_delete)]);
            check(lang, "tree-dir", &[("tree_collapse", s.tree_collapse), ("tree_expand", s.tree_expand), ("tree_set_root", s.tree_set_root), ("tree_reveal_explorer", s.tree_reveal_explorer), ("tree_copy_path", s.tree_copy_path), ("tree_copy_rel_path", s.tree_copy_rel_path), ("tree_new_file", s.tree_new_file), ("tree_new_folder", s.tree_new_folder), ("tree_rename", s.tree_rename), ("tree_delete", s.tree_delete)]);
            check(lang, "tree-root", &[("tree_open_folder", s.tree_open_folder), ("tree_refresh", s.tree_refresh), ("tree_collapse_all", s.tree_collapse_all), ("tree_show_hidden", s.tree_show_hidden), ("tree_close_folder", s.tree_close_folder), ("tree_reveal_explorer", s.tree_reveal_explorer), ("tree_copy_path", s.tree_copy_path), ("tree_new_file", s.tree_new_file), ("tree_new_folder", s.tree_new_folder)]);
            check(lang, "split", &[("split_single", s.split_single), ("split_columns", s.split_columns), ("split_rows", s.split_rows), ("split_grid", s.split_grid), ("split_bsp", s.split_bsp), ("split_main_stack", s.split_main_stack), ("view_split_markdown", s.view_split_markdown), ("split_add_pane", s.split_add_pane), ("split_close_pane", s.split_close_pane)]);
            check(lang, "setup", &[("setup_scope_me", s.setup_scope_me), ("setup_scope_all", s.setup_scope_all), ("setup_browse", s.setup_browse), ("setup_desktop", s.setup_desktop), ("setup_edit_with", s.setup_edit_with), ("setup_pins", s.setup_pins), ("setup_default_apps", s.setup_default_apps), ("setup_launch", s.setup_launch), ("setup_install", s.setup_install)]);
            // Find and Replace are separate templates (find_template in app/find.rs), so check each dialog on its own.
            // Find dialog: 100% collision-free; EN keeps classic Notepad's W&rap around (Alt+R).
            check(lang, "find-dialog", &[("find_match_case", s.find_match_case), ("find_wrap_around", s.find_wrap_around), ("find_in_selection", s.find_in_selection), ("find_up", s.find_up), ("find_down", s.find_down), ("find_next_btn", s.find_next_btn), ("find_count_btn", s.find_count_btn), ("find_mode_normal", s.find_mode_normal), ("find_mode_extended", s.find_mode_extended), ("find_mode_regex", s.find_mode_regex), ("find_dot_newline", s.find_dot_newline)]);
            // Replace dialog: EN keeps classic Notepad's Re&place with:, &Replace, Replace &All and W&rap around.
            // Note: &Replace and W&rap around share Alt+R here, exactly as in classic Windows 10/11 Notepad;
            // the dialog uses the first match (the checkbox), and pressing Alt+R again reaches the button.
            // zh-CN Replace has no shared letter: 替换(&R) is unique (循环 uses (&G)).
            check(lang, "replace-dialog", &[("replace_with", s.replace_with), ("find_match_case", s.find_match_case), ("find_in_selection", s.find_in_selection), ("find_replace_btn", s.find_replace_btn), ("find_replace_all_btn", s.find_replace_all_btn), ("find_next_btn", s.find_next_btn), ("find_count_btn", s.find_count_btn), ("find_mode_normal", s.find_mode_normal), ("find_mode_extended", s.find_mode_extended), ("find_mode_regex", s.find_mode_regex), ("find_dot_newline", s.find_dot_newline)]);
            // The Find-what label carries no mnemonic: its old &N collided with &Normal in both dialogs (Replace-with keeps classic Re&place with:).
            if lang == Lang::En {
                assert!(mnemonic(s.find_what).is_none() && mnemonic(s.replace_with) == Some('P'));
            }
        }
    }

    #[test]
    fn zh_cn_find_wrapped_and_mode_labels_match_english_meaning() {
        assert_eq!(ZH_CN.find_wrapped_bottom, "已从底部查找下一个");
        assert!(!ZH_CN.find_wrapped_bottom.contains('上'));
        assert_eq!(EN.mode_vim_normal, "NORMAL");
        assert_eq!(EN.mode_helix_normal, "HELIX NOR");
        assert_eq!(ZH_CN.mode_vim_normal, "普通");
        assert_eq!(ZH_CN.mode_vim_insert, "插入");
        assert_eq!(ZH_CN.mode_vim_visual, "可视");
        assert_eq!(ZH_CN.mode_vim_select, "选择");
        assert_eq!(ZH_CN.mode_helix_insert, "Helix 插入");
        assert_eq!(ZH_CN.dlg_name_in_prefix, "名称（位于");
        assert_eq!(ZH_CN.dlg_name_in_suffix, "）");
        assert_eq!(EN.dlg_name_in_prefix, "Name (in ");
        assert_eq!(EN.dlg_name_in_suffix, ")");
    }


    #[test]
    fn wave3_zh_cn_viewer_explorer_quickopen_strings() {
        assert_eq!(EN.quick_open_title, "Quick open");
        assert_eq!(ZH_CN.quick_open_title, "快速打开");
        assert_eq!(ZH_CN.explorer_loading, "正在加载...");
        assert_eq!(EN.explorer_cant_open_prefix, "Can't open this folder: ");
        assert_eq!(ZH_CN.explorer_cant_open_prefix, "无法打开此文件夹：");
        assert_eq!(EN.explorer_items_shown, "{shown} of {total} items shown");
        assert_eq!(ZH_CN.explorer_items_shown, "共 {total} 项，已显示 {shown} 项");
        assert_eq!(EN.explorer_link_suffix, " (link)");
        assert_eq!(ZH_CN.explorer_link_suffix, "（链接）");
        assert_eq!(EN.explorer_filter_placeholder, "Filter files...");
        assert_eq!(ZH_CN.explorer_filter_placeholder, "筛选文件...");
        for s in [EN.explorer_filter_showing, ZH_CN.explorer_filter_showing] {
            assert!(s.contains("{shown}") && s.contains("{total}"), "{s}");
        }
        assert!(!EN.explorer_filter_tip.contains('&') && !ZH_CN.explorer_filter_tip.contains('&'));
        assert_eq!(EN.image_render_failed_prefix, "Could not render image: ");
        assert_eq!(ZH_CN.image_render_failed_prefix, "无法渲染图片：");
        assert_eq!(ZH_CN.image_render_failed_suffix, "\n请使用菜单栏按钮查看原始代码或十六进制。");
        assert_eq!(EN.docx_open_failed_prefix, "Failed to open DOCX: ");
        assert_eq!(ZH_CN.docx_open_failed_prefix, "打开 DOCX 失败：");
        assert_eq!(ZH_CN.docx_parse_failed_prefix, "解析 DOCX 失败：");
        assert_eq!(ZH_CN.docx_parse_xml_failed_prefix, "解析 DOCX XML 失败：");
        assert_eq!(EN.docx_entry_prefix, "Entry ");
        assert_eq!(ZH_CN.docx_entry_prefix, "条目 ");
        assert_eq!(EN.docx_missing_prefix, "Missing ");
        assert_eq!(ZH_CN.docx_missing_prefix, "缺少条目 ");
        assert_eq!(EN.docx_too_large_mid_size, " is too large (");
        assert_eq!(EN.docx_too_large_suffix, " bytes of XML).");
        assert_eq!(ZH_CN.table_spreadsheet_open_failed_prefix, "打开电子表格失败：");
        assert_eq!(ZH_CN.table_read_sheet_prefix, "读取工作表 ");
        assert_eq!(ZH_CN.table_read_sheet_suffix, " 失败：");
        assert_eq!(EN.table_zip_open_failed_prefix, "Failed to open ZIP: ");
        assert_eq!(ZH_CN.table_zip_open_failed_prefix, "打开 ZIP 失败：");
        assert_eq!(ZH_CN.table_zip_invalid_prefix, "ZIP 压缩包无效：");
        assert_eq!([EN.zip_col_name, EN.zip_col_size, EN.zip_col_packed, EN.zip_col_ratio, EN.zip_col_modified], ["Name", "Size", "Packed", "Ratio", "Modified"]);
        assert_eq!([ZH_CN.zip_col_name, ZH_CN.zip_col_size, ZH_CN.zip_col_packed, ZH_CN.zip_col_ratio, ZH_CN.zip_col_modified], ["名称", "大小", "压缩后大小", "压缩率", "修改时间"]);
        assert_eq!(EN.zip_summary_template, "{count} {word} · {size} ({packed} packed)");
        assert_eq!(ZH_CN.zip_summary_template, "{count} {word} · {size}（已压缩 {packed}）");
        assert_eq!(EN.file_too_large_prefix, "The file ");
        assert_eq!(ZH_CN.file_too_large_suffix, " 过大，无法打开。");
        let en_shown = EN.explorer_items_shown.replace("{shown}", "5").replace("{total}", "10");
        assert_eq!(en_shown, "5 of 10 items shown");
        let zh_shown = ZH_CN.explorer_items_shown.replace("{shown}", "5").replace("{total}", "10");
        assert_eq!(zh_shown, "共 10 项，已显示 5 项");
        // EN docx too-large assembly stays byte-identical.
        let en_big = format!("{}{}{}{}{}{}{}", EN.docx_entry_prefix, "word/document.xml", EN.docx_too_large_mid_size, 999, EN.docx_too_large_mid_after_size, 4096, EN.docx_too_large_suffix);
        assert_eq!(en_big, "Entry word/document.xml is too large (999) to open safely (limit 4096 bytes of XML).");
    }

    #[test]
    fn eol_status_labels_match_classic_notepad_in_zh_cn() {
        // Windows 10/11 Notepad in zh-CN keeps these technical line-ending names.
        assert_eq!(ZH_CN.status_eol_crlf, "Windows (CRLF)");
        assert_eq!(ZH_CN.status_eol_lf, "Unix (LF)");
        assert_eq!(ZH_CN.status_eol_cr, "Classic Mac (CR)");
    }

}
