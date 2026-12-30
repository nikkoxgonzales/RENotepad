//! Lightweight compile-time UI localization: one file per language.
//! Zero external dependencies, zero heap allocations on lookup.
//! docs/TRANSLATING.md tells how to change a text or add a language.

mod ar;
mod de;
mod en;
mod es;
mod id;
mod ja;
mod pt_br;
mod zh_cn;

pub use ar::AR;
pub use de::DE;
pub use en::EN;
pub use es::ES;
pub use id::ID;
pub use ja::JA;
pub use pt_br::PT_BR;
pub use zh_cn::ZH_CN;

use std::sync::atomic::{AtomicU8, Ordering};
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;

/// User preference persisted in registry (`iLanguage`). A saved number keeps its meaning.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum LangPref {
    #[default]
    Auto = 0,
    En = 1,
    ZhCn = 2,
    Ja = 3,
    De = 4,
    Es = 5,
    PtBr = 6,
    Ar = 7,
    Id = 8,
}

/// The languages of Settings > Language, each in its own name. The access keys
/// differ from each other and from the A of settings_lang_auto.
pub const CHOICES: [(LangPref, &str); 7] = [
    (LangPref::En, "&English"),
    (LangPref::ZhCn, "简体中文(&C)"),
    (LangPref::Ja, "日本語(&J)"),
    (LangPref::De, "&Deutsch"),
    (LangPref::Es, "E&spañol"),
    (LangPref::PtBr, "&Português (Brasil)"),
    (LangPref::Ar, "العربية(&L)"),
    (LangPref::Id, "&Bahasa Indonesia"),
];

impl LangPref {
    pub fn from_dword(v: i32) -> Self {
        CHOICES.iter().map(|c| c.0).find(|p| p.to_dword() == v).unwrap_or(LangPref::Auto)
    }

    pub fn to_dword(self) -> i32 {
        self as i32
    }
}

/// Active resolved UI language.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En,
    ZhCn,
    Ja,
    De,
    Es,
    PtBr,
    Ar,
    Id,
}

/// Each language, at the index of its number.
pub const ALL: [Lang; 8] = [Lang::En, Lang::ZhCn, Lang::Ja, Lang::De, Lang::Es, Lang::PtBr, Lang::Ar, Lang::Id];

static ACTIVE_LANG: AtomicU8 = AtomicU8::new(Lang::En as u8);

/// Resolve a `LangPref` against a Windows `LANGID` (from `GetUserDefaultUILanguage`).
pub fn resolve_lang_from_langid(pref: LangPref, langid: u16) -> Lang {
    match pref {
        LangPref::En => Lang::En,
        LangPref::ZhCn => Lang::ZhCn,
        LangPref::Ja => Lang::Ja,
        LangPref::De => Lang::De,
        LangPref::Es => Lang::Es,
        LangPref::PtBr => Lang::PtBr,
        LangPref::Ar => Lang::Ar,
        LangPref::Id => Lang::Id,
        LangPref::Auto => {
            let primary = langid & 0x03FF;
            let sub = (langid >> 10) & 0x3F;
            match primary {
                // Arabic: any sublanguage (Egypt, Saudi Arabia, the Gulf...).
                0x01 => Lang::Ar,
                // SUBLANG_CHINESE_SIMPLIFIED (0x02) or SINGAPORE (0x04)
                0x04 if sub == 0x02 || sub == 0x04 => Lang::ZhCn,
                0x11 => Lang::Ja,
                0x07 => Lang::De,
                0x0A => Lang::Es,
                // Portugal too: there is one Portuguese.
                0x16 => Lang::PtBr,
                // Indonesian (Bahasa Indonesia)
                0x21 => Lang::Id,
                _ => Lang::En,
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

#[cfg(test)]
thread_local!(static TEST_LANG: std::cell::Cell<Option<Lang>> = const { std::cell::Cell::new(None) });

/// Runs `f` once in each language. Only this test's thread changes its language.
#[cfg(test)]
pub fn in_each_language(mut f: impl FnMut(Lang)) {
    for lang in ALL {
        TEST_LANG.set(Some(lang));
        f(lang);
    }
    TEST_LANG.set(None);
}

/// Return the active UI language.
pub fn current_lang() -> Lang {
    #[cfg(test)]
    if let Some(lang) = TEST_LANG.get() {
        return lang;
    }
    ALL[ACTIVE_LANG.load(Ordering::Relaxed) as usize]
}

/// Return the compile-time string table for `lang`.
pub fn strings_for(lang: Lang) -> &'static Strings {
    match lang {
        Lang::En => &EN,
        Lang::ZhCn => &ZH_CN,
        Lang::Ja => &JA,
        Lang::De => &DE,
        Lang::Es => &ES,
        Lang::PtBr => &PT_BR,
        Lang::Ar => &AR,
        Lang::Id => &ID,
    }
}

/// The letter after the single & of a label: Alt+letter runs or opens it.
pub fn access_key(label: &str) -> Option<char> {
    let mut chars = label.chars().take_while(|&c| c != '\t');
    while let Some(c) = chars.next() {
        if c == '&' {
            match chars.next()? {
                '&' => {}
                k => return Some(k.to_ascii_uppercase()),
            }
        }
    }
    None
}

/// A label for a popup menu. Windows reads a menu text from the left, so in Arabic a
/// Latin word split the text into parts in the wrong order. The two marks around the name
/// give it the right-to-left reading order. The shortcut after the tab stays, and a name
/// with no Arabic letter, for example "Windows (CRLF)".
pub fn menu_text(label: &str) -> Vec<u16> {
    let (name, keys) = label.split_at(label.find('\t').unwrap_or(label.len()));
    if current_lang() != Lang::Ar || !name.chars().any(|c| ('\u{0600}'..='\u{06FF}').contains(&c)) {
        return crate::wide(label);
    }
    crate::wide(&format!("{}{name}{}{keys}", READING_MARKS[0], READING_MARKS[1]))
}

/// Start and end of the right-to-left reading order in a menu text.
pub const READING_MARKS: [char; 2] = ['\u{202B}', '\u{202C}'];

/// Return the compile-time string table for the currently active UI language.
pub fn tr() -> &'static Strings {
    strings_for(current_lang())
}

macro_rules! strings {
    ($($(#[$doc:meta])* $name:ident,)*) => {
        /// One text per field: a language that misses one does not compile.
        pub struct Strings {
            $($(#[$doc])* pub $name: &'static str,)*
        }

        #[cfg(test)]
        impl Strings {
            /// Each text with its field name.
            pub fn entries(&self) -> Vec<(&'static str, &'static str)> {
                vec![$((stringify!($name), self.$name),)*]
            }
        }
    };
}

impl Strings {
    /// An English shortcut such as "Ctrl+Shift+M" with the key names of this language.
    pub fn shortcut(&self, en: &str) -> String {
        let keys: Vec<&str> = en
            .split('+')
            .map(|k| match k {
                "Ctrl" => self.key_ctrl,
                "Shift" => self.key_shift,
                "Del" => self.key_del,
                "Enter" => self.key_enter,
                "Plus" => self.key_plus,
                "Minus" => self.key_minus,
                k => k,
            })
            .collect();
        keys.join("+")
    }
}

strings! {
    // Menu bar
    menu_file,
    menu_edit,
    menu_view,

    // File menu
    file_new_tab,
    file_new_window,
    file_open,
    file_open_folder,
    file_quick_open,
    file_recent,
    file_save,
    file_save_as,
    file_save_all,
    file_pin,
    /// The same File menu item when the active file is pinned. Same mnemonic as file_pin.
    file_unpin,
    file_page_setup,
    file_print,
    file_close_tab,
    file_close_window,
    file_exit,

    // Edit menu
    edit_undo,
    edit_redo,
    edit_cut,
    edit_copy,
    edit_paste,
    edit_delete,
    edit_find,
    edit_find_in_files,
    edit_find_next,
    edit_find_prev,
    edit_replace,
    edit_goto,
    edit_select_all,
    edit_time_date,
    edit_duplicate,
    edit_format_json,
    edit_bookmarks,
    edit_bookmark_toggle,
    edit_bookmark_next,
    edit_bookmark_prev,
    edit_bookmark_clear,
    edit_bookmark_delete_lines,
    edit_bookmark_remove_unbookmarked,
    edit_line_ops,
    edit_line_remove_empty,
    edit_line_remove_blank,
    edit_line_remove_dupes,
    edit_line_sort_asc,
    edit_line_sort_desc,
    edit_line_trim_trailing,
    edit_font,

    // View menu
    view_zoom,
    view_zoom_in,
    view_zoom_out,
    view_zoom_reset,
    view_status_bar,
    view_word_wrap,
    view_rtl,
    view_syntax,
    view_show_whitespace,
    view_show_arrows,
    view_auto_complete,
    view_follow_tail,
    view_line_numbers,
    view_outline,
    view_folder_pane,
    view_reveal_file,
    view_markdown_preview,
    view_split_markdown,
    view_split_tabs,

    // Chrome toolbar buttons
    btn_preview,
    btn_edit,
    btn_view_code,
    btn_view_hex,
    btn_view_image,
    btn_view_table,
    btn_view_raw,
    btn_set_default,
    /// Toolbar tooltips (two lines): "name\nsentence". `chrome::tip_shortcut` puts
    /// the shortcut after the name, so it can not differ from the accelerators.
    tip_pane,
    tip_new_tab,
    tip_tab_list,
    tip_close_tab,
    /// The x of a split pane's header (two lines, no shortcut).
    tip_close_pane,
    /// The red preview over a split pane while the pointer or the menu is on its close action.
    pane_closes_this,
    /// The label of the pane that a dragged file or tab opens in.
    drop_open_here,
    tip_menu_file,
    tip_menu_edit,
    tip_menu_view,
    tip_set_default,
    tip_pin,
    tip_unpin,
    tip_line_numbers,
    tip_auto_complete,
    tip_command_search,
    tip_word_wrap,
    tip_split_view,
    tip_settings,
    tip_mode_preview,
    tip_mode_edit,
    tip_mode_code,
    tip_mode_hex,
    tip_mode_image,
    tip_mode_table,
    tip_mode_raw,
    /// Settings › Toolbar buttons: show or hide 3 menu-bar buttons (issue #125).
    settings_toolbar_buttons,
    toolbar_btn_pin,
    toolbar_btn_line_numbers,
    toolbar_btn_auto_complete,
    toolbar_btn_command_search,
    toolbar_btn_word_wrap,
    toolbar_btn_split_view,
    toolbar_btn_folder_pane,
    toolbar_btn_preview,

    // Folder pane context menu
    tree_open,
    tree_open_new_window,
    tree_collapse,
    tree_expand,
    tree_set_root,
    tree_open_folder,
    tree_refresh,
    tree_collapse_all,
    tree_show_hidden,
    tree_close_folder,
    tree_reveal_explorer,
    tree_copy_path,
    tree_copy_rel_path,
    tree_new_file,
    tree_new_folder,
    tree_rename,
    tree_delete,

    // Settings menu
    settings_dark_mode,
    settings_backdrop,
    settings_backdrop_none,
    settings_backdrop_mica,
    settings_backdrop_acrylic,
    settings_opacity,
    dlg_opacity_title,
    dlg_opacity_desc,
    dlg_opacity_reset,
    tip_pin_jumplist,
    tip_unpin_jumplist,
    msg_pin_failed,
    msg_unpin_failed,
    msg_unpin_done,
    msg_pin_save_first,
    msg_pin_already,
    msg_pin_done,
    file_no_recent,
    file_clear_recent,
    file_pin_recent_submenu,
    ctx_close_this_pane,
    settings_language,
    settings_lang_auto,
    settings_check_updates,
    settings_auto_updates,
    settings_format_json,
    settings_trim_on_save,
    settings_open_in_existing,
    settings_autosave,
    settings_smooth_scroll,
    /// Settings › Tab width submenu (issue #123).
    settings_tab_width,
    /// Status bar indent part: "{n}" is the indent width.
    status_indent_spaces,
    status_indent_tab,
    /// The indent label when .editorconfig set it: {label} is "Spaces: 4".
    status_indent_ec_mark,
    /// The grayed first line of the indent menu that explains the mark.
    indent_from_editorconfig,
    /// The status bar indent menu.
    indent_use_spaces,
    indent_use_tabs,
    /// "{n}" is 2, 4 or 8.
    indent_tab_width_item,
    indent_convert_spaces,
    indent_convert_tabs,
    settings_modal_mode,
    settings_modal_off,
    settings_modal_vim,
    settings_modal_helix,
    btn_split_view,
    split_single,
    split_columns,
    split_rows,
    split_grid,
    split_bsp,
    split_main_stack,
    split_add_pane,
    split_close_pane,
    tree_display_in_split,
    tree_split_pane,
    tree_split_new_pane,
    settings_import_pins,
    settings_file_assoc,
    /// {app} is the name of this app.
    settings_about,

    // Dialogs
    dlg_goto_title,
    dlg_goto_label,
    dlg_goto_ok,
    dlg_goto_err,
    dlg_cancel,
    dlg_create,
    dlg_new_file,
    dlg_new_folder,
    dlg_name_in_prefix,
    dlg_name_in_suffix,

    // Status bar & tab labels
    untitled,
    status_ln,
    status_col,
    status_char_singular,
    status_char_plural,
    status_of,
    status_large_file,
    status_hex_ro,
    status_binary_ro,
    status_org_preview,
    status_rtf_preview,
    status_docx_preview,
    status_md_preview,
    status_eol_crlf,
    status_eol_lf,
    status_eol_cr,
    status_word_match_one,
    status_word_match_many_suffix,

    // Modal editing status labels (Vim / Helix presets)
    mode_vim_normal,
    mode_vim_insert,
    mode_vim_visual,
    mode_vim_select,
    mode_helix_normal,
    mode_helix_insert,
    mode_helix_select,

    // Common dialog buttons
    dlg_ok,
    dlg_yes,
    dlg_no,
    dlg_open,
    dlg_save,
    dlg_dont_save,
    dlg_delete,
    dlg_reload,
    dlg_keep_mine,
    dlg_update_now,
    dlg_open_release_page,
    dlg_later,

    // Find / Replace dialog & messages
    find_title,
    replace_title,
    find_what,
    replace_with,
    find_match_case,
    find_whole_word,
    find_wrap_around,
    find_direction,
    find_all,
    find_up,
    find_down,
    find_next_btn,
    find_replace_btn,
    find_replace_all_btn,
    find_count_btn,
    find_in_selection,
    find_search_mode,
    find_mode_normal,
    find_mode_extended,
    find_mode_regex,
    find_dot_newline,
    find_matches_one,
    find_matches_many_suffix,
    find_place,
    find_replaced_one,
    find_replaced_many,
    find_invalid_regex_prefix,
    find_cannot_find,
    find_wrapped_top,
    find_wrapped_bottom,

    // Password, About, File Associations dialogs
    pwd_title,
    pwd_empty_err,
    pwd_prompt_suffix,
    pwd_protected_suffix,
    about_version_prefix,
    about_portable,
    msg_portable_readonly,
    about_by,
    about_story,
    assoc_title,
    assoc_header,
    assoc_add_ext,
    assoc_remove,
    assoc_win_defaults,

    // Prompts (save, create, reload, unicode, delete, updates, pins)
    prompt_save,
    prompt_create_file,
    prompt_reload_body,
    prompt_overwrite_body,
    prompt_overwrite_deleted_body,
    prompt_unicode_ansi,
    prompt_delete_unsaved_suffix,
    dlg_import_pins_title,
    dlg_update_avail_title,
    dlg_check_updates_title,
    msg_update_avail_1,
    msg_update_avail_2,
    msg_update_up_to_date,
    msg_update_failed,

    // Transient status bar messages
    msg_checking_updates,
    msg_importing_pins,
    msg_json_already_formatted,
    msg_json_too_deep,
    msg_json_invalid_prefix,
    msg_json_formatted_on_open,
    msg_following_tail,
    msg_view_only,
    msg_widen_for_folder_pane,
    msg_save_first_to_reveal,
    msg_file_outside_folder,
    msg_no_bookmarks,
    outline_title,
    outline_filter_placeholder,
    msg_no_headings,

    // Wave 3: viewers, Explorer, Quick Open, file errors
    quick_open_title,
    explorer_loading,
    explorer_cant_open_prefix,
    explorer_items_shown,
    explorer_link_suffix,
    explorer_filter_placeholder,
    explorer_filter_tip,
    explorer_filter_showing,
    explorer_filter_none,
    explorer_filter_searching,
    /// Find in files: the switch, the boxes, and the first row of the results.
    explorer_mode_names,
    explorer_mode_text,
    explorer_text_placeholder,
    explorer_text_tip,
    explorer_pattern_placeholder,
    explorer_case_tip,
    explorer_regex_tip,
    explorer_text_found,
    explorer_text_capped,
    explorer_text_none,
    image_render_failed_prefix,
    image_render_failed_suffix,
    // Image editor (image_view/editor.rs).
    img_group_selection,
    img_group_image,
    img_group_tools,
    img_group_brushes,
    img_group_shapes,
    img_group_size,
    img_group_colors,
    img_select_rect,
    img_select_all,
    img_select_delete,
    img_crop,
    img_resize,
    img_rotate,
    img_flip,
    img_rotate_right,
    img_rotate_left,
    img_rotate_180,
    img_flip_vertical,
    img_flip_horizontal,
    img_tool_hand,
    img_tool_pencil,
    img_tool_fill,
    img_tool_text,
    img_tool_eraser,
    img_tool_picker,
    img_tool_magnifier,
    img_brush_brush,
    img_brush_marker,
    img_brush_highlighter,
    img_brush_pencil,
    img_shape_names,
    img_outline,
    img_outline_none,
    img_outline_solid,
    img_fill,
    img_fill_none,
    img_fill_solid,
    img_size_px,
    img_color1,
    img_color2,
    img_edit_colors,
    img_scroll_left,
    img_scroll_right,
    img_group_layers,
    img_layers_close,
    img_layer_add,
    img_layer_name,
    img_layer_copy_name,
    img_layer_show_hide,
    img_layer_hidden,
    img_layer_up,
    img_layer_down,
    img_layer_duplicate,
    img_layer_merge,
    img_layer_delete,
    img_layer_opacity,
    pdf_group_navigate,
    pdf_group_annotate,
    pdf_group_style,
    pdf_group_colors,
    pdf_group_actions,
    pdf_tool_hand,
    pdf_tool_text,
    pdf_tool_draw,
    pdf_tool_highlight,
    pdf_tool_eraser,
    pdf_tool_shapes,
    pdf_shape_names,
    pdf_insert_image,
    pdf_zoom_in,
    pdf_zoom_out,
    pdf_zoom_reset,
    pdf_fit_width,
    pdf_prev_page,
    pdf_next_page,
    pdf_stroke,
    pdf_font_size,
    pdf_font_pt,
    pdf_active_color,
    pdf_edit_colors,
    pdf_undo,
    pdf_redo,
    pdf_save,
    pdf_print,
    pdf_save_protected,
    pdf_save_letters,
    img_resize_title,
    img_resize_percent,
    img_resize_pixels,
    img_resize_horizontal,
    img_resize_vertical,
    img_resize_keep,
    img_resize_err,
    img_save_failed_prefix,
    docx_open_failed_prefix,
    docx_parse_failed_prefix,
    docx_parse_xml_failed_prefix,
    docx_entry_prefix,
    docx_missing_prefix,
    docx_missing_suffix,
    docx_read_failed_prefix,
    docx_read_failed_suffix,
    docx_too_large_mid_size,
    docx_too_large_mid_after_size,
    docx_too_large_mid_plain,
    docx_too_large_suffix,
    docx_invalid_utf8_mid,
    table_spreadsheet_open_failed_prefix,
    table_read_sheet_prefix,
    table_read_sheet_suffix,
    table_zip_open_failed_prefix,
    table_zip_invalid_prefix,
    zip_col_name,
    zip_col_size,
    zip_col_packed,
    zip_col_ratio,
    zip_col_modified,
    zip_entry_one,
    zip_entry_many,
    zip_summary_template,
    file_too_large_prefix,
    file_too_large_mid,
    file_too_large_suffix,
    setup_window_title,
    setup_heading,
    setup_subtitle,
    setup_scope,
    setup_scope_me,
    setup_scope_all,
    setup_dir,
    setup_browse,
    setup_desktop,
    setup_edit_with,
    setup_pins,
    setup_default_apps,
    setup_launch,
    setup_install,
    setup_failed,
    setup_needs_admin,
    setup_bad_dir,
    setup_done,
    uninstall_title,
    uninstall_confirm,
    uninstall_button,
    uninstall_done,
    uninstall_not_installed,
    file_new_image,
    file_new_image_clipboard,
    file_reveal_explorer,
    file_properties,
    edit_paste_layer,
    edit_clear_canvas,
    view_fit_window,
    view_layers_panel,
    file_reopen_tab,
    /// The right-click menu of a tab, with file_close_tab and file_reopen_tab.
    tab_close_others,
    tab_close_right,
    tab_close_left,
    tab_close_all,
    view_command_search,
    quick_open_cmd_hint,
    /// Command search names of Settings › Toolbar buttons (the menu says only "Split view").
    cmd_show_split_btn,
    cmd_show_pin_btn,
    cmd_show_line_numbers_btn,
    cmd_show_auto_complete_btn,
    cmd_show_command_search_btn,
    cmd_show_word_wrap_btn,
    cmd_show_folder_pane_btn,
    cmd_show_preview_btn,
    cmd_path_eol,
    cmd_path_encoding,
    cmd_path_indent,
    status_cursor_px,
    status_sel_px,
    status_size_px,
    status_layers_count,
    status_unsaved,
    status_page_of,
    status_edit_one,
    status_edits,
    status_fit_width,
    status_fit_page,
    status_unsaved_edits,
    status_page_pt,
    status_row_of,
    status_rows_cols,
    status_sheet_of,
    status_cols,
    status_words,
    status_gate_readonly,
    dlg_new_image_title,
    dlg_new_image_label,
    dlg_new_image_create,
    dlg_new_image_transparent,
    dlg_new_image_err,
    msg_no_clipboard_image,
    dlg_goto_page_title,
    dlg_goto_page_label,
    dlg_goto_page_err,
    dlg_props_title,
    dlg_props_resize,
    prop_path,
    prop_size,
    prop_dimensions,
    prop_format,
    prop_layers,
    prop_pages,
    prop_page_size,
    prop_annotations,
    prop_lines,
    prop_chars,
    prop_encoding,
    prop_not_saved,
    prop_rows,
    prop_columns,

    // Files that are not there, names of new files
    msg_file_not_found,
    msg_recent_removed,
    msg_cannot_read,
    name_invalid,
    name_exists,
    name_bad_rename,

    // The report of the import of pinned files
    pins_failed,
    /// {app} is the name of this app.
    pins_done_one,
    pins_done_many,
    pins_already_one,
    pins_already_many,
    pins_missing_one,
    pins_missing_many,
    pins_none,

    // File associations
    assoc_col_ext,
    assoc_col_desc,
    assoc_col_status,
    assoc_state_default,
    assoc_state_registered,
    assoc_state_off,
    assoc_custom_ext,
    /// One name for each of assoc::BUILTIN_EXTS, in its order, with | between them.
    assoc_type_names,
    /// The type of a text file in File Explorer.
    file_type_name,
    /// The item in the context menu of a file, written by Setup.
    shell_edit_with,

    // Open and Save dialogs
    filter_txt,
    filter_all,
    filter_pdf,
    filter_img,
    filter_bmp,
    dlg_encoding,
    enc_auto_detect,
    enc_utf8_bom,

    // The card before a large or binary file
    gate_large,
    gate_binary,
    gate_binary_large,
    gate_open_text,
    gate_open_file,
    gate_close_tab,
    hex_showing,

    // Print
    print_no_printer,
    print_cannot_open,
    print_margins,
    print_cannot_start,
    print_failed,
    print_no_image,
    print_no_pages,

    // Tables
    table_rows,
    table_rows_matched,
    table_no_match,
    table_filter_cue,
    table_no_rows,
    table_column,

    // PDF and image errors
    pdf_unavailable,
    pdf_open_failed_prefix,
    pdf_cancelled,
    pdf_wrong_password,
    pdf_no_page,
    pdf_write_failed_prefix,
    img_file_empty,
    img_bad_file_prefix,
    img_nothing_to_save,

    // Update check errors
    upd_no_release,
    upd_rate_limited,
    upd_http,

    // Names of keys in shown text. The shortcuts in the menus use the same names
    key_ctrl,
    key_shift,
    key_del,
    key_enter,
    key_plus,
    key_minus,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_follows_the_windows_language() {
        for (langid, lang) in [
            (0x0409, Lang::En),   // en-US
            (0x040C, Lang::En),   // fr-FR: no French texts
            (0x0804, Lang::ZhCn), // zh-CN
            (0x1004, Lang::ZhCn), // zh-SG
            (0x0404, Lang::En),   // zh-TW
            (0x0411, Lang::Ja),
            (0x0407, Lang::De),
            (0x0C07, Lang::De), // de-AT
            (0x0C0A, Lang::Es), // es-ES
            (0x080A, Lang::Es), // es-MX
            (0x0416, Lang::PtBr),
            (0x0816, Lang::PtBr), // pt-PT
        ] {
            assert_eq!(resolve_lang_from_langid(LangPref::Auto, langid), lang, "{langid:#06x}");
        }
        assert_eq!(resolve_lang_from_langid(LangPref::En, 0x0804), Lang::En);
        assert_eq!(resolve_lang_from_langid(LangPref::ZhCn, 0x0409), Lang::ZhCn);
    }

    #[test]
    fn saved_language_numbers_keep_their_meaning() {
        let saved = [LangPref::Auto, LangPref::En, LangPref::ZhCn, LangPref::Ja, LangPref::De, LangPref::Es, LangPref::PtBr];
        for (n, pref) in saved.into_iter().enumerate() {
            assert_eq!((LangPref::from_dword(n as i32), pref.to_dword()), (pref, n as i32));
        }
        assert_eq!(LangPref::from_dword(-1), LangPref::Auto);
        assert_eq!(LangPref::from_dword(99), LangPref::Auto);
    }

    #[test]
    fn each_choice_of_the_menu_gives_its_own_language() {
        for ((pref, _), lang) in CHOICES.into_iter().zip(ALL) {
            assert_eq!(resolve_lang_from_langid(pref, 0x0409), lang);
            assert_eq!(ALL[lang as usize], lang, "ALL is in the order of the numbers");
        }
    }

    #[test]
    fn every_text_is_filled() {
        for lang in ALL {
            for (k, v) in strings_for(lang).entries() {
                assert!(!v.trim().is_empty() && !v.contains('\0'), "{lang:?} {k}: {v:?}");
            }
        }
    }

    #[test]
    fn only_arabic_menu_texts_get_the_reading_order() {
        let menu = |s: &str| String::from_utf16(&menu_text(s)).unwrap();
        in_each_language(|lang| {
            assert_eq!(menu("Windows (CRLF)\tCtrl+W"), "Windows (CRLF)\tCtrl+W\0", "{lang:?}");
            let marked = menu(AR.view_split_markdown);
            if lang == Lang::Ar {
                let (name, keys) = AR.view_split_markdown.split_once('\t').unwrap();
                assert_eq!(marked, format!("\u{202B}{name}\u{202C}\t{keys}\0"));
                assert_eq!(menu(AR.view_zoom), format!("\u{202B}{}\u{202C}\0", AR.view_zoom));
            } else {
                assert_eq!(marked, format!("{}\0", AR.view_split_markdown), "{lang:?}");
            }
        });
    }

    /// The {names} of a text, sorted.
    fn placeholders(s: &str) -> Vec<&str> {
        let mut out: Vec<&str> = s.split('{').skip(1).filter_map(|p| p.split_once('}')).map(|p| p.0).collect();
        out.sort_unstable();
        out
    }

    #[test]
    fn placeholders_lists_and_shortcuts_are_as_in_english() {
        for lang in ALL {
            let s = strings_for(lang);
            for ((k, en), (_, v)) in EN.entries().into_iter().zip(s.entries()) {
                assert_eq!(placeholders(v), placeholders(en), "{lang:?} {k}: {v:?}");
                assert_eq!(v.split('|').count(), en.split('|').count(), "{lang:?} {k}: {v:?}");
                let key = |t: &'static str| t.split_once('\t').map(|p| p.1);
                assert_eq!(key(v).map(str::to_string), key(en).map(|e| s.shortcut(e)), "{lang:?} {k}: {v:?}");
                let label = |t: &'static str| t.split('\t').next().unwrap_or("").ends_with("...");
                assert_eq!(label(v), label(en), "{lang:?} {k}: the ... at the end: {v:?}");
                assert!(access_key(v).is_some() || access_key(en).is_none(), "{lang:?} {k}: an access key as in English: {v:?}");
                assert!(access_key(v).is_none_or(|c| c == '{' || c.is_ascii_alphanumeric()), "{lang:?} {k}: a letter that each keyboard has: {v:?}");
            }
        }
    }

    /// Texts that may stay as in English: signs, units and names of Windows, Vim
    /// and Helix in each language, then words that a language shares with English.
    fn same_as_english(lang: Lang) -> Vec<&'static str> {
        let mut ok = vec![
            "status_indent_ec_mark", "status_eol_crlf", "status_eol_lf", "status_eol_cr", "dlg_name_in_suffix", "img_size_px", "pdf_font_pt", "docx_missing_suffix",
            "docx_read_failed_suffix", "table_read_sheet_suffix", "file_too_large_suffix", "status_cursor_px", "status_size_px", "status_page_pt",
            "key_ctrl", "key_shift", "key_del", "key_enter", "settings_modal_vim", "settings_modal_helix", "status_of",
        ];
        ok.extend_from_slice(match lang {
            Lang::En => &[],
            Lang::ZhCn => &["key_plus", "key_minus"],
            Lang::Ja => &["dlg_ok"],
            Lang::De => &[
                "view_zoom", "settings_backdrop_mica", "split_bsp", "dlg_name_in_prefix", "mode_vim_normal", "mode_helix_normal", "dlg_ok", "find_mode_normal", "about_version_prefix", "img_group_tools",
                "img_tool_text", "img_brush_marker", "pdf_tool_text", "img_resize_horizontal", "zip_col_name", "dlg_new_image_transparent", "prop_format", "assoc_col_status", "filter_bmp", "key_plus", "key_minus",
            ],
            Lang::Es => &[
                "view_zoom", "settings_backdrop_mica", "split_bsp", "mode_vim_normal", "mode_vim_visual", "mode_helix_normal", "mode_helix_insert", "mode_helix_select", "dlg_no", "find_mode_normal",
                "img_color1", "img_color2", "img_resize_horizontal", "img_resize_vertical",
            ],
            Lang::PtBr => &[
                "view_zoom", "settings_backdrop_mica", "split_bsp", "status_ln", "status_col", "mode_vim_normal", "mode_vim_visual", "mode_helix_normal", "mode_helix_insert", "mode_helix_select", "dlg_ok",
                "find_mode_normal", "explorer_link_suffix", "img_resize_pixels", "img_resize_horizontal", "img_resize_vertical", "assoc_col_status", "filter_bmp",
            ],
            Lang::Ar => &["key_plus", "key_minus", "split_bsp"],
            Lang::Id => &[],
        });
        ok
    }

    #[test]
    fn no_text_is_left_in_english() {
        let plain = |s: &str| s.split('\t').next().unwrap_or("").replace('&', "");
        // Kana, and the Chinese characters that Japanese uses too.
        let cjk = |s: &str| s.chars().any(|c| ('\u{3040}'..='\u{30FF}').contains(&c) || ('\u{4E00}'..='\u{9FFF}').contains(&c));
        for lang in ALL.into_iter().filter(|&l| l != Lang::En) {
            let ok = same_as_english(lang);
            for ((k, en), (_, v)) in EN.entries().into_iter().zip(strings_for(lang).entries()) {
                let left = plain(v) == plain(en) || matches!(lang, Lang::ZhCn | Lang::Ja) && !cjk(v);
                assert!(!left || ok.contains(&k), "{lang:?} {k} is in English: {v:?}");
            }
        }
    }

    #[test]
    fn access_keys_are_unique_per_menu_and_dialog() {
        fn check(lang: Lang, group: &str, items: &[(&str, &str)]) {
            let mut seen: Vec<(char, &str)> = Vec::new();
            for (name, text) in items {
                if let Some(m) = access_key(text) {
                    if let Some((_, prev)) = seen.iter().find(|(c, _)| *c == m) {
                        panic!("{lang:?} {group}: accelerator {m} duplicated: {prev} and {name} ({text})");
                    }
                    seen.push((m, name));
                }
            }
        }
        for lang in ALL {
            let s = strings_for(lang);
            // Pin and Unpin are one menu item that changes its label: one mnemonic.
            assert_eq!(access_key(s.file_unpin), access_key(s.file_pin), "{lang:?}: file_unpin must keep file_pin's mnemonic");
            assert_ne!(s.tip_pin_jumplist, s.tip_unpin_jumplist, "{lang:?}: pin and unpin tooltips must differ");
            assert_ne!(s.tip_pin, s.tip_unpin, "{lang:?}: pin and unpin tooltips must differ");
            check(lang, "top", &[("menu_file", s.menu_file), ("menu_edit", s.menu_edit), ("menu_view", s.menu_view)]);
            check(lang, "file", &[("file_new_tab", s.file_new_tab), ("file_new_window", s.file_new_window), ("file_open", s.file_open), ("file_open_folder", s.file_open_folder), ("file_quick_open", s.file_quick_open), ("file_recent", s.file_recent), ("file_save", s.file_save), ("file_save_as", s.file_save_as), ("file_save_all", s.file_save_all), ("file_pin", s.file_pin), ("file_page_setup", s.file_page_setup), ("file_print", s.file_print), ("file_close_tab", s.file_close_tab), ("file_reopen_tab", s.file_reopen_tab), ("file_close_window", s.file_close_window), ("file_exit", s.file_exit), ("file_new_image", s.file_new_image), ("file_new_image_clipboard", s.file_new_image_clipboard), ("file_reveal_explorer", s.file_reveal_explorer), ("file_properties", s.file_properties)]);
            check(lang, "tab", &[("file_close_tab", s.file_close_tab), ("tab_close_others", s.tab_close_others), ("tab_close_right", s.tab_close_right), ("tab_close_left", s.tab_close_left), ("tab_close_all", s.tab_close_all), ("file_reopen_tab", s.file_reopen_tab)]);
            check(lang, "edit", &[("edit_undo", s.edit_undo), ("edit_redo", s.edit_redo), ("edit_cut", s.edit_cut), ("edit_copy", s.edit_copy), ("edit_paste", s.edit_paste), ("edit_delete", s.edit_delete), ("edit_find", s.edit_find), ("edit_find_in_files", s.edit_find_in_files), ("edit_find_next", s.edit_find_next), ("edit_find_prev", s.edit_find_prev), ("edit_replace", s.edit_replace), ("edit_goto", s.edit_goto), ("edit_select_all", s.edit_select_all), ("edit_time_date", s.edit_time_date), ("edit_duplicate", s.edit_duplicate), ("edit_format_json", s.edit_format_json), ("edit_bookmarks", s.edit_bookmarks), ("edit_line_ops", s.edit_line_ops), ("edit_font", s.edit_font), ("edit_paste_layer", s.edit_paste_layer), ("edit_clear_canvas", s.edit_clear_canvas)]);
            check(lang, "bookmarks", &[("edit_bookmark_toggle", s.edit_bookmark_toggle), ("edit_bookmark_next", s.edit_bookmark_next), ("edit_bookmark_prev", s.edit_bookmark_prev), ("edit_bookmark_clear", s.edit_bookmark_clear), ("edit_bookmark_delete_lines", s.edit_bookmark_delete_lines), ("edit_bookmark_remove_unbookmarked", s.edit_bookmark_remove_unbookmarked)]);
            check(lang, "line-ops", &[("edit_line_remove_empty", s.edit_line_remove_empty), ("edit_line_remove_blank", s.edit_line_remove_blank), ("edit_line_remove_dupes", s.edit_line_remove_dupes), ("edit_line_sort_asc", s.edit_line_sort_asc), ("edit_line_sort_desc", s.edit_line_sort_desc), ("edit_line_trim_trailing", s.edit_line_trim_trailing)]);
            check(lang, "view", &[("view_zoom", s.view_zoom), ("view_status_bar", s.view_status_bar), ("view_word_wrap", s.view_word_wrap), ("view_rtl", s.view_rtl), ("view_syntax", s.view_syntax), ("view_show_whitespace", s.view_show_whitespace), ("view_show_arrows", s.view_show_arrows), ("view_auto_complete", s.view_auto_complete), ("view_follow_tail", s.view_follow_tail), ("view_line_numbers", s.view_line_numbers), ("view_outline", s.view_outline), ("view_command_search", s.view_command_search), ("view_folder_pane", s.view_folder_pane), ("view_reveal_file", s.view_reveal_file), ("view_markdown_preview", s.view_markdown_preview), ("view_split_markdown", s.view_split_markdown), ("view_split_tabs", s.view_split_tabs), ("btn_split_view", s.btn_split_view), ("view_fit_window", s.view_fit_window), ("view_layers_panel", s.view_layers_panel)]);
            check(lang, "zoom", &[("view_zoom_in", s.view_zoom_in), ("view_zoom_out", s.view_zoom_out), ("view_zoom_reset", s.view_zoom_reset)]);
            check(lang, "settings", &[("settings_dark_mode", s.settings_dark_mode), ("settings_backdrop", s.settings_backdrop), ("settings_opacity", s.settings_opacity), ("settings_language", s.settings_language), ("settings_check_updates", s.settings_check_updates), ("settings_auto_updates", s.settings_auto_updates), ("settings_format_json", s.settings_format_json), ("settings_open_in_existing", s.settings_open_in_existing), ("settings_autosave", s.settings_autosave), ("settings_smooth_scroll", s.settings_smooth_scroll), ("settings_trim_on_save", s.settings_trim_on_save), ("settings_tab_width", s.settings_tab_width), ("settings_toolbar_buttons", s.settings_toolbar_buttons), ("settings_modal_mode", s.settings_modal_mode), ("settings_import_pins", s.settings_import_pins), ("settings_file_assoc", s.settings_file_assoc), ("settings_about", s.settings_about)]);
            check(lang, "backdrop", &[("settings_backdrop_none", s.settings_backdrop_none), ("settings_backdrop_mica", s.settings_backdrop_mica), ("settings_backdrop_acrylic", s.settings_backdrop_acrylic)]);
            let mut languages = vec![("settings_lang_auto", s.settings_lang_auto)];
            languages.extend(CHOICES.map(|(_, name)| (name, name)));
            check(lang, "language", &languages);
            check(lang, "recent", &[("file_clear_recent", s.file_clear_recent), ("file_pin_recent_submenu", s.file_pin_recent_submenu)]);
            check(lang, "associations", &[("assoc_add_ext", s.assoc_add_ext), ("assoc_remove", s.assoc_remove), ("assoc_win_defaults", s.assoc_win_defaults), ("dlg_save", s.dlg_save)]);
            check(lang, "save-prompt", &[("dlg_save", s.dlg_save), ("dlg_dont_save", s.dlg_dont_save)]);
            check(lang, "yes-no", &[("dlg_yes", s.dlg_yes), ("dlg_no", s.dlg_no)]);
            check(lang, "toolbar-buttons", &[("toolbar_btn_pin", s.toolbar_btn_pin), ("toolbar_btn_auto_complete", s.toolbar_btn_auto_complete), ("toolbar_btn_command_search", s.toolbar_btn_command_search), ("toolbar_btn_word_wrap", s.toolbar_btn_word_wrap), ("toolbar_btn_line_numbers", s.toolbar_btn_line_numbers), ("toolbar_btn_split_view", s.toolbar_btn_split_view), ("toolbar_btn_folder_pane", s.toolbar_btn_folder_pane), ("toolbar_btn_preview", s.toolbar_btn_preview)]);
            let tw2 = s.indent_tab_width_item.replace("{n}", "2");
            check(lang, "indent", &[("indent_use_spaces", s.indent_use_spaces), ("indent_use_tabs", s.indent_use_tabs), ("indent_convert_spaces", s.indent_convert_spaces), ("indent_convert_tabs", s.indent_convert_tabs), ("indent_tab_width_item", tw2.as_str())]);
            check(lang, "modal", &[("settings_modal_off", s.settings_modal_off), ("settings_modal_vim", s.settings_modal_vim), ("settings_modal_helix", s.settings_modal_helix)]);
            check(lang, "tree-file", &[("tree_open", s.tree_open), ("tree_display_in_split", s.tree_display_in_split), ("tree_open_new_window", s.tree_open_new_window), ("tree_reveal_explorer", s.tree_reveal_explorer), ("tree_copy_path", s.tree_copy_path), ("tree_copy_rel_path", s.tree_copy_rel_path), ("tree_new_file", s.tree_new_file), ("tree_new_folder", s.tree_new_folder), ("tree_rename", s.tree_rename), ("tree_delete", s.tree_delete)]);
            check(lang, "tree-dir", &[("tree_collapse", s.tree_collapse), ("tree_expand", s.tree_expand), ("tree_set_root", s.tree_set_root), ("tree_reveal_explorer", s.tree_reveal_explorer), ("tree_copy_path", s.tree_copy_path), ("tree_copy_rel_path", s.tree_copy_rel_path), ("tree_new_file", s.tree_new_file), ("tree_new_folder", s.tree_new_folder), ("tree_rename", s.tree_rename), ("tree_delete", s.tree_delete)]);
            check(lang, "tree-root", &[("tree_open_folder", s.tree_open_folder), ("tree_refresh", s.tree_refresh), ("tree_collapse_all", s.tree_collapse_all), ("tree_show_hidden", s.tree_show_hidden), ("tree_close_folder", s.tree_close_folder), ("tree_reveal_explorer", s.tree_reveal_explorer), ("tree_copy_path", s.tree_copy_path), ("tree_new_file", s.tree_new_file), ("tree_new_folder", s.tree_new_folder)]);
            check(lang, "split", &[("split_single", s.split_single), ("split_columns", s.split_columns), ("split_rows", s.split_rows), ("split_grid", s.split_grid), ("split_bsp", s.split_bsp), ("split_main_stack", s.split_main_stack), ("view_split_markdown", s.view_split_markdown), ("split_add_pane", s.split_add_pane), ("split_close_pane", s.split_close_pane)]);
            check(lang, "setup", &[("setup_scope_me", s.setup_scope_me), ("setup_scope_all", s.setup_scope_all), ("setup_browse", s.setup_browse), ("setup_desktop", s.setup_desktop), ("setup_edit_with", s.setup_edit_with), ("setup_pins", s.setup_pins), ("setup_default_apps", s.setup_default_apps), ("setup_launch", s.setup_launch), ("setup_install", s.setup_install)]);
            check(lang, "image-select", &[("img_select_rect", s.img_select_rect), ("img_select_all", s.img_select_all), ("img_select_delete", s.img_select_delete)]);
            check(lang, "image-rotate", &[("img_rotate_right", s.img_rotate_right), ("img_rotate_left", s.img_rotate_left), ("img_rotate_180", s.img_rotate_180)]);
            check(lang, "image-flip", &[("img_flip_vertical", s.img_flip_vertical), ("img_flip_horizontal", s.img_flip_horizontal)]);
            check(lang, "image-brushes", &[("img_brush_brush", s.img_brush_brush), ("img_brush_marker", s.img_brush_marker), ("img_brush_highlighter", s.img_brush_highlighter), ("img_brush_pencil", s.img_brush_pencil)]);
            check(lang, "image-outline", &[("img_outline_none", s.img_outline_none), ("img_outline_solid", s.img_outline_solid)]);
            check(lang, "image-fill", &[("img_fill_none", s.img_fill_none), ("img_fill_solid", s.img_fill_solid)]);
            check(lang, "new-image-dialog", &[("dlg_new_image_transparent", s.dlg_new_image_transparent)]);
            check(lang, "properties-dialog", &[("dlg_props_resize", s.dlg_props_resize)]);
            check(lang, "image-resize", &[("img_resize_percent", s.img_resize_percent), ("img_resize_pixels", s.img_resize_pixels), ("img_resize_horizontal", s.img_resize_horizontal), ("img_resize_vertical", s.img_resize_vertical), ("img_resize_keep", s.img_resize_keep), ("dlg_ok", s.dlg_ok), ("dlg_cancel", s.dlg_cancel)]);
            // Find and Replace are separate templates (find_template in app/find.rs), so check each dialog on its own.
            // Find dialog: 100% collision-free; EN keeps classic Notepad's W&rap around (Alt+R).
            check(lang, "find-dialog", &[("find_match_case", s.find_match_case), ("find_whole_word", s.find_whole_word), ("find_wrap_around", s.find_wrap_around), ("find_in_selection", s.find_in_selection), ("find_all", s.find_all), ("find_up", s.find_up), ("find_down", s.find_down), ("find_next_btn", s.find_next_btn), ("find_count_btn", s.find_count_btn), ("find_mode_normal", s.find_mode_normal), ("find_mode_extended", s.find_mode_extended), ("find_mode_regex", s.find_mode_regex), ("find_dot_newline", s.find_dot_newline)]);
            // Replace dialog: EN keeps classic Notepad's Re&place with:, &Replace, Replace &All and W&rap around.
            // Note: &Replace and W&rap around share Alt+R here, exactly as in classic Windows 10/11 Notepad;
            // the dialog uses the first match (the checkbox), and pressing Alt+R again reaches the button.
            // The other languages have no shared letter, so there the checkbox is in the check.
            let mut replace = vec![("replace_with", s.replace_with), ("find_all", s.find_all), ("find_up", s.find_up), ("find_down", s.find_down), ("find_match_case", s.find_match_case), ("find_whole_word", s.find_whole_word), ("find_in_selection", s.find_in_selection), ("find_replace_btn", s.find_replace_btn), ("find_replace_all_btn", s.find_replace_all_btn), ("find_next_btn", s.find_next_btn), ("find_count_btn", s.find_count_btn), ("find_mode_normal", s.find_mode_normal), ("find_mode_extended", s.find_mode_extended), ("find_mode_regex", s.find_mode_regex), ("find_dot_newline", s.find_dot_newline)];
            if lang != Lang::En {
                replace.push(("find_wrap_around", s.find_wrap_around));
            }
            check(lang, "replace-dialog", &replace);
            // The Find-what label carries no mnemonic: its old &N collided with &Normal in both dialogs (Replace-with keeps classic Re&place with:).
            if lang == Lang::En {
                assert!(access_key(s.find_what).is_none() && access_key(s.replace_with) == Some('P'));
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
        assert_eq!(EN.quick_open_cmd_hint, "Type > to search commands");
        assert_eq!(ZH_CN.quick_open_cmd_hint, "输入 > 搜索命令");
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

    /// Each toolbar tooltip has two lines in each language: a name, then one
    /// sentence that ends with a full stop. No mnemonic, tab or shortcut.
    #[test]
    fn every_toolbar_tooltip_has_a_name_and_a_sentence() {
        for (lang, s) in ALL.map(|l| (l, strings_for(l))) {
            let tips: Vec<_> = s.entries().into_iter().filter(|(k, _)| k.starts_with("tip_") && !k.ends_with("_jumplist")).collect();
            assert_eq!(tips.len(), 24, "{lang:?}: the toolbar has 23 tooltip texts, the split pane header's x 1");
            for (k, v) in tips {
                let lines: Vec<&str> = v.split('\n').collect();
                assert_eq!(lines.len(), 2, "{lang:?} {k}: two lines: {v:?}");
                let (name, sentence) = (lines[0], lines[1]);
                assert!(!name.trim().is_empty() && name.trim() == name, "{lang:?} {k}: name {name:?}");
                assert!(!name.contains(['&', '\t', '(', ')', '（', '）']), "{lang:?} {k}: the name has no mnemonic or shortcut: {name:?}");
                assert!(!sentence.contains(['&', '\t']), "{lang:?} {k}: {sentence:?}");
                let stop = if matches!(lang, Lang::ZhCn | Lang::Ja) { '。' } else { '.' };
                assert!(sentence.ends_with(stop), "{lang:?} {k}: the sentence ends with {stop:?}: {sentence:?}");
            }
        }
    }

    #[test]
    fn eol_status_labels_match_classic_notepad_in_zh_cn() {
        // Windows 10/11 Notepad in zh-CN keeps these technical line-ending names.
        assert_eq!(ZH_CN.status_eol_crlf, "Windows (CRLF)");
        assert_eq!(ZH_CN.status_eol_lf, "Unix (LF)");
        assert_eq!(ZH_CN.status_eol_cr, "Classic Mac (CR)");
    }

}
