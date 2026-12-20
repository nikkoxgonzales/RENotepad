//! Command search: the Quick open box (Ctrl+Shift+P) lists the menu
//! commands when its text starts with ">". The list comes from the real
//! menus each time the box opens (`read_menu`), so it follows the language
//! and the state (greyed items). `build` and `filter` are pure.

use crate::quick_open;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetMenuItemCount, GetMenuItemInfoW, HMENU, MENUITEMINFOW, MFS_DISABLED, MFT_SEPARATOR, MIIM_FTYPE, MIIM_ID, MIIM_STATE,
    MIIM_STRING, MIIM_SUBMENU,
};

/// Between the parts of a menu path: "View › Split view".
pub const PATH_SEP: &str = " \u{203A} ";

/// One menu item as the menu has it now.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuNode {
    /// The menu text: mnemonic marks and the shortcut after a tab included.
    pub label: String,
    pub id: u16,
    pub enabled: bool,
    /// A submenu's items (empty for a command).
    pub children: Vec<MenuNode>,
}

/// One row of the command search.
#[derive(Clone, Debug, PartialEq)]
pub struct Command {
    pub name: String,
    pub path: String,
    pub shortcut: String,
    pub id: u16,
    pub enabled: bool,
    /// What the search matches: the path parts and the name, joined by '/',
    /// so that a match in the name ranks above a match in the path only.
    key: String,
}

/// The menu text without the mnemonic: "&Open..." and "打开(&O)..." are
/// "Open" and "打开"; "&&" is "&". The ellipsis at the end goes too.
pub fn strip_mnemonic(label: &str) -> String {
    let mut s = label.to_string();
    // The CJK form "打开(&O)": the mark in brackets goes whole.
    if let Some(i) = s.find("(&") {
        let b = s.as_bytes();
        if b.len() >= i + 4 && b[i + 2].is_ascii_alphanumeric() && b[i + 3] == b')' {
            s.replace_range(i..i + 4, "");
        }
    }
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '&' {
            match chars.peek() {
                Some('&') => {
                    out.push('&');
                    chars.next();
                }
                Some(_) => {}
                None => out.push('&'),
            }
        } else {
            out.push(c);
        }
    }
    let t = out.trim_end();
    t.strip_suffix("...").or_else(|| t.strip_suffix('\u{2026}')).unwrap_or(t).trim_end().to_string()
}

/// (name, shortcut) of a menu text: the shortcut follows a tab.
pub fn split_label(label: &str) -> (String, String) {
    match label.split_once('\t') {
        Some((name, key)) => (strip_mnemonic(name), key.trim().to_string()),
        None => (strip_mnemonic(label), String::new()),
    }
}

/// The commands under each top menu, in menu order: (top menu text, its
/// items). A greyed submenu greys all its items. `skip` ids do not show.
pub fn build(tops: &[(String, Vec<MenuNode>)], skip: &[u16]) -> Vec<Command> {
    fn walk(nodes: &[MenuNode], path: &mut Vec<String>, enabled: bool, skip: &[u16], out: &mut Vec<Command>) {
        for n in nodes {
            let (name, shortcut) = split_label(&n.label);
            if name.is_empty() {
                continue;
            }
            if !n.children.is_empty() {
                path.push(name);
                walk(&n.children, path, enabled && n.enabled, skip, out);
                path.pop();
            } else if n.id != 0 && !skip.contains(&n.id) {
                let key = path.iter().chain(std::iter::once(&name)).map(|p| p.replace('/', " ")).collect::<Vec<_>>().join("/");
                out.push(Command { path: path.join(PATH_SEP), name, shortcut, id: n.id, enabled: enabled && n.enabled, key });
            }
        }
    }
    let mut out = Vec::new();
    for (top, items) in tops {
        let mut path = vec![strip_mnemonic(top)];
        walk(items, &mut path, true, skip, &mut out);
    }
    out
}

/// The commands that match `query` (fuzzy, as the file search), best
/// first; menu order for an empty query and between equal scores.
pub fn filter(cmds: &[Command], query: &str, limit: usize) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return (0..cmds.len().min(limit)).collect();
    }
    let keys: Vec<String> = cmds.iter().map(|c| c.key.to_lowercase()).collect();
    let mut scored: Vec<(i32, usize)> = keys.iter().enumerate().filter_map(|(i, k)| quick_open::fuzzy_score_lower(q.as_bytes(), k).map(|s| (s, i))).collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.truncate(limit);
    scored.into_iter().map(|(_, i)| i).collect()
}

/// The items of `menu` as it is now: separators out, `skip` submenus out
/// (File › Recent files: files, not commands).
///
/// # Safety
/// `menu` is a menu handle of this process.
pub unsafe fn read_menu(menu: HMENU, skip: HMENU) -> Vec<MenuNode> {
    let mut out = Vec::new();
    let count = GetMenuItemCount(menu);
    for pos in 0..count.max(0) {
        let mut buf = [0u16; 256];
        let mut mii: MENUITEMINFOW = std::mem::zeroed();
        mii.cbSize = std::mem::size_of::<MENUITEMINFOW>() as u32;
        mii.fMask = MIIM_STRING | MIIM_ID | MIIM_STATE | MIIM_SUBMENU | MIIM_FTYPE;
        mii.dwTypeData = buf.as_mut_ptr();
        mii.cch = buf.len() as u32 - 1;
        if GetMenuItemInfoW(menu, pos as u32, 1, &mut mii) == 0 || mii.fType & MFT_SEPARATOR != 0 {
            continue;
        }
        if !mii.hSubMenu.is_null() && mii.hSubMenu == skip {
            continue;
        }
        let label = String::from_utf16_lossy(&buf[..(mii.cch as usize).min(buf.len())]);
        let children = if mii.hSubMenu.is_null() { Vec::new() } else { read_menu(mii.hSubMenu, skip) };
        out.push(MenuNode { label, id: mii.wID as u16, enabled: mii.fState & MFS_DISABLED == 0, children });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{EN, ZH_CN};

    fn item(label: &str, id: u16, enabled: bool) -> MenuNode {
        MenuNode { label: label.into(), id, enabled, children: Vec::new() }
    }
    fn sub(label: &str, enabled: bool, children: Vec<MenuNode>) -> MenuNode {
        MenuNode { label: label.into(), id: 0, enabled, children }
    }

    #[test]
    fn mnemonics_and_the_ellipsis_are_stripped() {
        assert_eq!(strip_mnemonic("&Open..."), "Open");
        assert_eq!(strip_mnemonic("Save &as..."), "Save as");
        assert_eq!(strip_mnemonic("Fish && chips"), "Fish & chips");
        assert_eq!(strip_mnemonic("打开(&O)..."), "打开");
        assert_eq!(strip_mnemonic("简体中文 (&Chinese)"), "简体中文 (Chinese)");
        assert_eq!(strip_mnemonic("&2"), "2");
        assert_eq!(strip_mnemonic("Version (2)"), "Version (2)", "brackets without a mnemonic stay");
        assert_eq!(split_label("&Close tab\tCtrl+W"), ("Close tab".into(), "Ctrl+W".into()));
        assert_eq!(split_label("E&xit"), ("Exit".into(), String::new()));
    }

    #[test]
    fn commands_carry_their_path_shortcut_and_state() {
        let tops = vec![
            ("&File".to_string(), vec![item("&New tab\tCtrl+N", 1, true), item("Recent", 0, true), item("&Save\tCtrl+S", 4, false)]),
            ("&View".to_string(), vec![
                sub("&Zoom", true, vec![item("Zoom &in\tCtrl+Plus", 40, true)]),
                sub("Split view", false, vec![item("&Columns", 83, true)]),
                item("&Command search...", 168, true),
            ]),
        ];
        let c = build(&tops, &[168]);
        let rows: Vec<(&str, &str, &str, u16, bool)> = c.iter().map(|c| (c.name.as_str(), c.path.as_str(), c.shortcut.as_str(), c.id, c.enabled)).collect();
        assert_eq!(rows, vec![
            ("New tab", "File", "Ctrl+N", 1, true),
            ("Save", "File", "Ctrl+S", 4, false),
            ("Zoom in", "View \u{203A} Zoom", "Ctrl+Plus", 40, true),
            ("Columns", "View \u{203A} Split view", "", 83, false),
        ], "an item with id 0 and a skipped id do not show; a greyed submenu greys its items");
    }

    #[test]
    fn the_search_is_fuzzy_and_ranks_the_name_first() {
        let tops = vec![
            ("&View".to_string(), vec![item("&Word wrap", 32, true), item("&Status bar", 43, true), sub("&Zoom", true, vec![item("Zoom &in", 40, true), item("Zoom &out", 41, true)])]),
        ];
        let c = build(&tops, &[]);
        let names = |q: &str| filter(&c, q, 10).into_iter().map(|i| c[i].name.clone()).collect::<Vec<_>>();
        assert_eq!(names("word wrap"), vec!["Word wrap"]);
        assert_eq!(names("WRAP"), vec!["Word wrap"], "case does not count");
        assert_eq!(names("zmin"), vec!["Zoom in"], "letters in order, with gaps");
        assert_eq!(names("zoom")[0], "Zoom in", "a name match ranks above a path-only match");
        assert_eq!(names(""), vec!["Word wrap", "Status bar", "Zoom in", "Zoom out"]);
        assert!(names("qqq").is_empty());
        assert_eq!(filter(&c, "", 2), vec![0, 1]);
    }

    #[test]
    fn the_list_follows_the_language() {
        let menu = |s: &crate::i18n::Strings| {
            vec![
                (s.menu_file.to_string(), vec![item(s.file_open, 3, true), item(s.file_close_tab, 10, true)]),
                (s.menu_view.to_string(), vec![item(s.view_word_wrap, 32, true), sub(s.btn_split_view, true, vec![item(s.split_columns, 83, true)])]),
            ]
        };
        let en = build(&menu(&EN), &[]);
        assert_eq!((en[0].name.as_str(), en[0].path.as_str(), en[0].shortcut.as_str()), ("Open", "File", "Ctrl+O"));
        let zh = build(&menu(&ZH_CN), &[]);
        assert_eq!((zh[0].name.as_str(), zh[0].path.as_str(), zh[0].shortcut.as_str()), ("打开", "文件", "Ctrl+O"));
        assert_eq!((zh[1].name.as_str(), zh[1].shortcut.as_str()), ("关闭标签页", "Ctrl+W"));
        assert_eq!(zh[2].name, "自动换行");
        assert_eq!(zh[3].path, format!("查看{PATH_SEP}{}", ZH_CN.btn_split_view));
        assert!(zh.iter().all(|c| !c.name.contains('&') && !c.name.contains("(&")));
        let hits = filter(&zh, "换行", 5);
        assert_eq!(zh[hits[0]].name, "自动换行", "CJK text matches as a substring");
    }
}
