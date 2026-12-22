//! Lightweight compile-time UI localization (English and Simplified Chinese).
//! Zero external dependencies, zero heap allocations on lookup.

mod en;
mod zh_cn;

pub use en::EN;
pub use zh_cn::ZH_CN;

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
    toolbar_btn_split_view,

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
    settings_lang_en,
    settings_lang_zh_cn,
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
    find_wrap_around,
    find_direction,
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
    about_by,
    about_story,
    assoc_title,
    assoc_header,
    assoc_add_ext,
    assoc_remove,
    assoc_win_defaults,

    // Prompts (save, create, reload, unicode, delete, updates, pins)
    prompt_save,
    prompt_create_missing_1,
    prompt_create_missing_2,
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
        let en = EN.entries();
        let zh = ZH_CN.entries();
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
            ("tip_pane", ZH_CN.tip_pane),
            ("tip_new_tab", ZH_CN.tip_new_tab),
            ("tip_tab_list", ZH_CN.tip_tab_list),
            ("tip_close_tab", ZH_CN.tip_close_tab),
            ("tip_close_pane", ZH_CN.tip_close_pane),
            ("pane_closes_this", ZH_CN.pane_closes_this),
            ("drop_open_here", ZH_CN.drop_open_here),
            ("tip_menu_file", ZH_CN.tip_menu_file),
            ("tip_menu_edit", ZH_CN.tip_menu_edit),
            ("tip_menu_view", ZH_CN.tip_menu_view),
            ("tip_set_default", ZH_CN.tip_set_default),
            ("tip_pin", ZH_CN.tip_pin),
            ("tip_unpin", ZH_CN.tip_unpin),
            ("tip_line_numbers", ZH_CN.tip_line_numbers),
            ("tip_auto_complete", ZH_CN.tip_auto_complete),
            ("tip_split_view", ZH_CN.tip_split_view),
            ("tip_settings", ZH_CN.tip_settings),
            ("tip_mode_preview", ZH_CN.tip_mode_preview),
            ("tip_mode_edit", ZH_CN.tip_mode_edit),
            ("tip_mode_code", ZH_CN.tip_mode_code),
            ("tip_mode_hex", ZH_CN.tip_mode_hex),
            ("tip_mode_image", ZH_CN.tip_mode_image),
            ("tip_mode_table", ZH_CN.tip_mode_table),
            ("tip_mode_raw", ZH_CN.tip_mode_raw),
            ("settings_toolbar_buttons", ZH_CN.settings_toolbar_buttons),
            ("settings_tab_width", ZH_CN.settings_tab_width),
            ("status_indent_spaces", ZH_CN.status_indent_spaces),
            ("status_indent_tab", ZH_CN.status_indent_tab),
            ("view_show_whitespace", ZH_CN.view_show_whitespace),
            ("view_show_arrows", ZH_CN.view_show_arrows),
            ("view_auto_complete", ZH_CN.view_auto_complete),
            ("settings_trim_on_save", ZH_CN.settings_trim_on_save),
            ("indent_from_editorconfig", ZH_CN.indent_from_editorconfig),
            ("indent_use_spaces", ZH_CN.indent_use_spaces),
            ("indent_use_tabs", ZH_CN.indent_use_tabs),
            ("indent_tab_width_item", ZH_CN.indent_tab_width_item),
            ("indent_convert_spaces", ZH_CN.indent_convert_spaces),
            ("indent_convert_tabs", ZH_CN.indent_convert_tabs),
            ("toolbar_btn_pin", ZH_CN.toolbar_btn_pin),
            ("toolbar_btn_line_numbers", ZH_CN.toolbar_btn_line_numbers),
            ("toolbar_btn_auto_complete", ZH_CN.toolbar_btn_auto_complete),
            ("toolbar_btn_split_view", ZH_CN.toolbar_btn_split_view),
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
            ("tip_unpin_jumplist", ZH_CN.tip_unpin_jumplist),
            ("file_pin", ZH_CN.file_pin),
            ("file_unpin", ZH_CN.file_unpin),
            ("msg_pin_failed", ZH_CN.msg_pin_failed),
            ("msg_unpin_failed", ZH_CN.msg_unpin_failed),
            ("msg_unpin_done", ZH_CN.msg_unpin_done),
            ("msg_pin_save_first", ZH_CN.msg_pin_save_first),
            ("msg_pin_already", ZH_CN.msg_pin_already),
            ("msg_pin_done", ZH_CN.msg_pin_done),
            ("file_no_recent", ZH_CN.file_no_recent),
            ("file_clear_recent", ZH_CN.file_clear_recent),
            ("file_pin_recent_submenu", ZH_CN.file_pin_recent_submenu),
            ("ctx_close_this_pane", ZH_CN.ctx_close_this_pane),
            ("tab_close_others", ZH_CN.tab_close_others),
            ("tab_close_right", ZH_CN.tab_close_right),
            ("tab_close_left", ZH_CN.tab_close_left),
            ("tab_close_all", ZH_CN.tab_close_all),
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
        // Every image editor string is translated.
        for (name, val) in zh.iter().filter(|(k, _)| k.starts_with("img_")) {
            assert!(has_cjk(val), "ZH_CN.{name} must contain localized Chinese text, got: {val}");
        }
        assert!(zh.iter().filter(|(k, _)| k.starts_with("img_")).count() >= 50);
        // Every PDF ribbon string is translated.
        for (name, val) in zh.iter().filter(|(k, _)| k.starts_with("pdf_")) {
            assert!(has_cjk(val), "ZH_CN.{name} must contain localized Chinese text, got: {val}");
        }
        assert!(zh.iter().filter(|(k, _)| k.starts_with("pdf_")).count() >= 28);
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
            // Pin and Unpin are one menu item that changes its label: one mnemonic.
            assert_eq!(mnemonic(s.file_unpin), mnemonic(s.file_pin), "{lang:?}: file_unpin must keep file_pin's mnemonic");
            assert_ne!(s.tip_pin_jumplist, s.tip_unpin_jumplist, "{lang:?}: pin and unpin tooltips must differ");
            check(lang, "top", &[("menu_file", s.menu_file), ("menu_edit", s.menu_edit), ("menu_view", s.menu_view), ("settings gear", s.settings_about)]);
            check(lang, "file", &[("file_new_tab", s.file_new_tab), ("file_new_window", s.file_new_window), ("file_open", s.file_open), ("file_open_folder", s.file_open_folder), ("file_quick_open", s.file_quick_open), ("file_recent", s.file_recent), ("file_save", s.file_save), ("file_save_as", s.file_save_as), ("file_save_all", s.file_save_all), ("file_pin", s.file_pin), ("file_page_setup", s.file_page_setup), ("file_print", s.file_print), ("file_close_tab", s.file_close_tab), ("file_reopen_tab", s.file_reopen_tab), ("file_close_window", s.file_close_window), ("file_exit", s.file_exit), ("file_new_image", s.file_new_image), ("file_new_image_clipboard", s.file_new_image_clipboard), ("file_reveal_explorer", s.file_reveal_explorer), ("file_properties", s.file_properties)]);
            check(lang, "tab", &[("file_close_tab", s.file_close_tab), ("tab_close_others", s.tab_close_others), ("tab_close_right", s.tab_close_right), ("tab_close_left", s.tab_close_left), ("tab_close_all", s.tab_close_all), ("file_reopen_tab", s.file_reopen_tab)]);
            check(lang, "edit", &[("edit_undo", s.edit_undo), ("edit_redo", s.edit_redo), ("edit_cut", s.edit_cut), ("edit_copy", s.edit_copy), ("edit_paste", s.edit_paste), ("edit_delete", s.edit_delete), ("edit_find", s.edit_find), ("edit_find_next", s.edit_find_next), ("edit_find_prev", s.edit_find_prev), ("edit_replace", s.edit_replace), ("edit_goto", s.edit_goto), ("edit_select_all", s.edit_select_all), ("edit_time_date", s.edit_time_date), ("edit_duplicate", s.edit_duplicate), ("edit_format_json", s.edit_format_json), ("edit_bookmarks", s.edit_bookmarks), ("edit_line_ops", s.edit_line_ops), ("edit_font", s.edit_font), ("edit_paste_layer", s.edit_paste_layer), ("edit_clear_canvas", s.edit_clear_canvas)]);
            check(lang, "bookmarks", &[("edit_bookmark_toggle", s.edit_bookmark_toggle), ("edit_bookmark_next", s.edit_bookmark_next), ("edit_bookmark_prev", s.edit_bookmark_prev), ("edit_bookmark_clear", s.edit_bookmark_clear), ("edit_bookmark_delete_lines", s.edit_bookmark_delete_lines), ("edit_bookmark_remove_unbookmarked", s.edit_bookmark_remove_unbookmarked)]);
            check(lang, "line-ops", &[("edit_line_remove_empty", s.edit_line_remove_empty), ("edit_line_remove_blank", s.edit_line_remove_blank), ("edit_line_remove_dupes", s.edit_line_remove_dupes), ("edit_line_sort_asc", s.edit_line_sort_asc), ("edit_line_sort_desc", s.edit_line_sort_desc), ("edit_line_trim_trailing", s.edit_line_trim_trailing)]);
            check(lang, "view", &[("view_zoom", s.view_zoom), ("view_status_bar", s.view_status_bar), ("view_word_wrap", s.view_word_wrap), ("view_syntax", s.view_syntax), ("view_show_whitespace", s.view_show_whitespace), ("view_show_arrows", s.view_show_arrows), ("view_auto_complete", s.view_auto_complete), ("view_follow_tail", s.view_follow_tail), ("view_line_numbers", s.view_line_numbers), ("view_outline", s.view_outline), ("view_command_search", s.view_command_search), ("view_folder_pane", s.view_folder_pane), ("view_reveal_file", s.view_reveal_file), ("view_markdown_preview", s.view_markdown_preview), ("view_split_markdown", s.view_split_markdown), ("view_split_tabs", s.view_split_tabs), ("btn_split_view", s.btn_split_view), ("view_fit_window", s.view_fit_window), ("view_layers_panel", s.view_layers_panel)]);
            check(lang, "zoom", &[("view_zoom_in", s.view_zoom_in), ("view_zoom_out", s.view_zoom_out), ("view_zoom_reset", s.view_zoom_reset)]);
            check(lang, "settings", &[("settings_dark_mode", s.settings_dark_mode), ("settings_backdrop", s.settings_backdrop), ("settings_opacity", s.settings_opacity), ("settings_language", s.settings_language), ("settings_check_updates", s.settings_check_updates), ("settings_auto_updates", s.settings_auto_updates), ("settings_format_json", s.settings_format_json), ("settings_open_in_existing", s.settings_open_in_existing), ("settings_autosave", s.settings_autosave), ("settings_smooth_scroll", s.settings_smooth_scroll), ("settings_trim_on_save", s.settings_trim_on_save), ("settings_tab_width", s.settings_tab_width), ("settings_toolbar_buttons", s.settings_toolbar_buttons), ("settings_modal_mode", s.settings_modal_mode), ("settings_import_pins", s.settings_import_pins), ("settings_file_assoc", s.settings_file_assoc), ("settings_about", s.settings_about)]);
            check(lang, "backdrop", &[("settings_backdrop_none", s.settings_backdrop_none), ("settings_backdrop_mica", s.settings_backdrop_mica), ("settings_backdrop_acrylic", s.settings_backdrop_acrylic)]);
            check(lang, "language", &[("settings_lang_auto", s.settings_lang_auto), ("settings_lang_en", s.settings_lang_en), ("settings_lang_zh_cn", s.settings_lang_zh_cn)]);
            check(lang, "toolbar-buttons", &[("toolbar_btn_pin", s.toolbar_btn_pin), ("toolbar_btn_auto_complete", s.toolbar_btn_auto_complete), ("toolbar_btn_line_numbers", s.toolbar_btn_line_numbers), ("toolbar_btn_split_view", s.toolbar_btn_split_view)]);
            let tw2 = s.indent_tab_width_item.replace("{n}", "2");
            check(lang, "indent", &[("indent_use_spaces", s.indent_use_spaces), ("indent_use_tabs", s.indent_use_tabs), ("indent_convert_spaces", s.indent_convert_spaces), ("indent_convert_tabs", s.indent_convert_tabs), ("indent_tab_width_item", tw2.as_str())]);
            for k in ["status_indent_spaces", "status_indent_tab", "indent_tab_width_item"] {
                let v = s.entries().into_iter().find(|(n, _)| *n == k).map(|(_, v)| v).unwrap_or_default();
                assert!(v.contains("{n}"), "{lang:?} {k} must keep the {{n}} placeholder: {v}");
            }
            assert!(s.status_indent_ec_mark.contains("{label}"), "{lang:?} status_indent_ec_mark must keep {{label}}");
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
        let has_cjk = |s: &str| s.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c));
        for (lang, s) in [(Lang::En, &EN), (Lang::ZhCn, &ZH_CN)] {
            let tips: Vec<_> = s.entries().into_iter().filter(|(k, _)| k.starts_with("tip_") && !k.ends_with("_jumplist")).collect();
            assert_eq!(tips.len(), 22, "{lang:?}: the toolbar has 21 tooltip texts, the split pane header's x 1");
            for (k, v) in tips {
                let lines: Vec<&str> = v.split('\n').collect();
                assert_eq!(lines.len(), 2, "{lang:?} {k}: two lines: {v:?}");
                let (name, sentence) = (lines[0], lines[1]);
                assert!(!name.trim().is_empty() && name.trim() == name, "{lang:?} {k}: name {name:?}");
                assert!(!name.contains(['&', '\t', '(', ')', '（', '）']), "{lang:?} {k}: the name has no mnemonic or shortcut: {name:?}");
                assert!(!sentence.contains(['&', '\t']), "{lang:?} {k}: {sentence:?}");
                let stop = if lang == Lang::En { '.' } else { '。' };
                assert!(sentence.ends_with(stop), "{lang:?} {k}: the sentence ends with {stop:?}: {sentence:?}");
                if lang == Lang::ZhCn {
                    assert!(has_cjk(name) && has_cjk(sentence), "{k}: the zh-CN tooltip is in Chinese: {v:?}");
                }
            }
        }
        assert_ne!(EN.tip_pin, EN.tip_unpin);
        assert_ne!(ZH_CN.tip_pin, ZH_CN.tip_unpin);
    }

    #[test]
    fn eol_status_labels_match_classic_notepad_in_zh_cn() {
        // Windows 10/11 Notepad in zh-CN keeps these technical line-ending names.
        assert_eq!(ZH_CN.status_eol_crlf, "Windows (CRLF)");
        assert_eq!(ZH_CN.status_eol_lf, "Unix (LF)");
        assert_eq!(ZH_CN.status_eol_cr, "Classic Mac (CR)");
    }

}
