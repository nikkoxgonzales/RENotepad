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
    pub view_folder_pane: &'static str,
    pub view_reveal_file: &'static str,
    pub view_markdown_preview: &'static str,

    // Settings menu
    pub settings_dark_mode: &'static str,
    pub settings_language: &'static str,
    pub settings_lang_auto: &'static str,
    pub settings_lang_en: &'static str,
    pub settings_lang_zh_cn: &'static str,
    pub settings_check_updates: &'static str,
    pub settings_auto_updates: &'static str,
    pub settings_format_json: &'static str,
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
}

pub const EN: Strings = Strings {
    menu_file: "&File",
    menu_edit: "&Edit",
    menu_view: "&View",

    file_new_tab: "&New tab\tCtrl+N",
    file_new_window: "New &window\tCtrl+Shift+N",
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
    edit_redo: "&Redo\tCtrl+Y",
    edit_cut: "Cu&t\tCtrl+X",
    edit_copy: "&Copy\tCtrl+C",
    edit_paste: "&Paste\tCtrl+V",
    edit_delete: "De&lete\tDel",
    edit_find: "&Find...\tCtrl+F",
    edit_find_next: "Find &next\tF3",
    edit_find_prev: "Find pre&vious\tShift+F3",
    edit_replace: "&Replace...\tCtrl+H",
    edit_goto: "&Go to...\tCtrl+G",
    edit_select_all: "Select &all\tCtrl+A",
    edit_time_date: "Time/&date\tF5",
    edit_duplicate: "Duplicate l&ine\tCtrl+D",
    edit_format_json: "Format &JSON\tShift+Alt+F",
    edit_font: "F&ont...",

    view_zoom: "&Zoom",
    view_zoom_in: "Zoom &in\tCtrl+Plus",
    view_zoom_out: "Zoom &out\tCtrl+Minus",
    view_zoom_reset: "&Restore default zoom\tCtrl+0",
    view_status_bar: "&Status bar",
    view_word_wrap: "&Word wrap",
    view_syntax: "Syntax &colors",
    view_follow_tail: "Follow &tail",
    view_line_numbers: "&Line numbers",
    view_folder_pane: "&Folder pane\tCtrl+B",
    view_reveal_file: "Reveal active &file in pane",
    view_markdown_preview: "&Markdown preview\tCtrl+Shift+M",

    settings_dark_mode: "&Dark mode",
    settings_language: "&Language",
    settings_lang_auto: "&Auto (System)",
    settings_lang_en: "&English",
    settings_lang_zh_cn: "简体中文 (&Chinese)",
    settings_check_updates: "Check for &updates",
    settings_auto_updates: "Check for updates at &startup",
    settings_format_json: "&Format minified JSON files on open",
    settings_import_pins: "&Import pinned files from Notepad",
    settings_file_assoc: "File &associations...",
    settings_about_prefix: "&About",

    dlg_goto_title: "Go to line",
    dlg_goto_label: "Line number",
    dlg_goto_ok: "Go to",
    dlg_goto_err: "The line number is beyond the total number of lines",
    dlg_cancel: "Cancel",
    dlg_create: "Create",
    dlg_new_file: "New file",
    dlg_new_folder: "New folder",

    untitled: "Untitled",
    status_ln: "Ln",
    status_col: "Col",
    status_char_singular: "character",
    status_char_plural: "characters",
    status_of: "of",
    status_large_file: "Large file",
    status_hex_ro: "Hex, read-only",
    status_binary_ro: "Binary, read-only",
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
    edit_redo: "重做(&R)\tCtrl+Y",
    edit_cut: "剪切(&T)\tCtrl+X",
    edit_copy: "复制(&C)\tCtrl+C",
    edit_paste: "粘贴(&P)\tCtrl+V",
    edit_delete: "删除(&L)\tDel",
    edit_find: "查找(&F)...\tCtrl+F",
    edit_find_next: "查找下一个(&N)\tF3",
    edit_find_prev: "查找上一个(&V)\tShift+F3",
    edit_replace: "替换(&R)...\tCtrl+H",
    edit_goto: "转到(&G)...\tCtrl+G",
    edit_select_all: "全选(&A)\tCtrl+A",
    edit_time_date: "时间/日期(&D)\tF5",
    edit_duplicate: "复制当前行(&I)\tCtrl+D",
    edit_format_json: "格式化 JSON(&J)\tShift+Alt+F",
    edit_font: "字体(&O)...",

    view_zoom: "缩放(&Z)",
    view_zoom_in: "放大(&I)\tCtrl+Plus",
    view_zoom_out: "缩小(&O)\tCtrl+Minus",
    view_zoom_reset: "恢复默认缩放(&R)\tCtrl+0",
    view_status_bar: "状态栏(&S)",
    view_word_wrap: "自动换行(&W)",
    view_syntax: "语法高亮(&C)",
    view_follow_tail: "实时跟踪尾部(&T)",
    view_line_numbers: "行号(&L)",
    view_folder_pane: "文件夹面板(&F)\tCtrl+B",
    view_reveal_file: "在面板中定位当前文件(&F)",
    view_markdown_preview: "Markdown 预览(&M)\tCtrl+Shift+M",

    settings_dark_mode: "深色模式(&D)",
    settings_language: "语言(&L)",
    settings_lang_auto: "自动跟随系统(&A)",
    settings_lang_en: "English (&E)",
    settings_lang_zh_cn: "简体中文(&C)",
    settings_check_updates: "检查更新(&U)",
    settings_auto_updates: "启动时自动检查更新(&S)",
    settings_format_json: "打开压缩的 JSON 文件时自动格式化(&F)",
    settings_import_pins: "从记事本导入固定文件(&I)",
    settings_file_assoc: "文件关联(&A)...",
    settings_about_prefix: "关于(&A)",

    dlg_goto_title: "转到行",
    dlg_goto_label: "行号",
    dlg_goto_ok: "转到",
    dlg_goto_err: "行号超过了总行数",
    dlg_cancel: "取消",
    dlg_create: "创建",
    dlg_new_file: "新建文件",
    dlg_new_folder: "新建文件夹",

    untitled: "无标题",
    status_ln: "行",
    status_col: "列",
    status_char_singular: "个字符",
    status_char_plural: "个字符",
    status_of: "/",
    status_large_file: "大文件",
    status_hex_ro: "十六进制，只读",
    status_binary_ro: "二进制，只读",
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
            ("view_folder_pane", s.view_folder_pane),
            ("view_reveal_file", s.view_reveal_file),
            ("view_markdown_preview", s.view_markdown_preview),
            ("settings_dark_mode", s.settings_dark_mode),
            ("settings_language", s.settings_language),
            ("settings_lang_auto", s.settings_lang_auto),
            ("settings_lang_en", s.settings_lang_en),
            ("settings_lang_zh_cn", s.settings_lang_zh_cn),
            ("settings_check_updates", s.settings_check_updates),
            ("settings_auto_updates", s.settings_auto_updates),
            ("settings_format_json", s.settings_format_json),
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
            ("untitled", s.untitled),
            ("status_ln", s.status_ln),
            ("status_col", s.status_col),
            ("status_char_singular", s.status_char_singular),
            ("status_char_plural", s.status_char_plural),
            ("status_of", s.status_of),
            ("status_large_file", s.status_large_file),
            ("status_hex_ro", s.status_hex_ro),
            ("status_binary_ro", s.status_binary_ro),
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
    }
}
