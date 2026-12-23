//! File › Reopen closed tab (Ctrl+Shift+T). The stack itself is
//! `crate::closed_tabs` (pure, with the unit tests).

use super::*;
use crate::closed_tabs::{self, ClosedTab, Reopen};

/// UI-test hook (tests/ui/reopen_tab.ps1): wparam = what, lparam = a tab.
/// 0: the active tab. 1: close tab lparam, as a middle-click does (post it:
/// the save prompt can open). 2: the split pane of tab lparam, or -1.
/// 3: the tab count. 4: the editor of tab lparam. 5: the entries on the
/// Reopen closed tab stack.
pub(super) const WM_TAB_TEST: u32 = WM_APP + 71;

impl App {
    pub(super) fn test_tab(&mut self, what: usize, tab: isize) -> LRESULT {
        let tab = tab.max(0) as usize;
        match what {
            0 => self.cur as LRESULT,
            1 => self.close_tab(tab) as LRESULT,
            2 => self.view_split.panes().iter().position(|&t| t == tab).map_or(-1, |p| p as LRESULT),
            3 => self.docs.len() as LRESULT,
            4 => self.docs.get(tab).map_or(0, |d| d.edit as LRESULT),
            5 => self.closed_tabs.len() as LRESULT,
            _ => -1,
        }
    }

    /// What tab `i` needs to come back, or None when it is not kept.
    /// `window_closing`: the tab closes because the window closes.
    pub(super) fn closed_tab_snapshot(&self, i: usize, window_closing: bool) -> Option<ClosedTab> {
        let d = self.docs.get(i)?;
        let text = if d.path.is_none() { get_edit_text(d.edit) } else { Vec::new() };
        if !closed_tabs::should_keep(d.path.as_deref(), &text, window_closing) {
            return None;
        }
        let (mut s, mut e) = (0u32, 0u32);
        let top = unsafe {
            SendMessageW(d.edit, EM_GETSEL, &mut s as *mut u32 as usize, &mut e as *mut u32 as isize);
            SendMessageW(d.edit, EM_GETFIRSTVISIBLELINE, 0, 0) as i32
        };
        let pane = if self.view_split.is_multi() { self.view_split.panes().iter().position(|&t| t == i) } else { None };
        Some(ClosedTab {
            path: d.path.clone(),
            text: d.path.is_none().then_some(text),
            index: i,
            sel: (s as usize, e as usize),
            top_line: top,
            pane,
            indent: (d.indent_source == IndentSource::User).then_some(d.indent),
            view: d.view_state(i == self.cur && self.view_split.is_markdown_live()),
        })
    }

    /// Bring back the tab closed last: its place in the tab strip, its split
    /// pane (when split view is still on), caret, selection, scroll, indent
    /// choice, zoom, bookmarks, Follow tail and preview. A file gone from disk shows the error and leaves the stack.
    pub(super) fn reopen_closed_tab(&mut self) {
        let t = match self.closed_tabs.pop(|p| std::path::Path::new(p).is_file()) {
            Reopen::Empty => return,
            Reopen::Gone(p) => {
                self.error(&crate::i18n::tr().msg_file_not_found.replace("{path}", &p));
                return;
            }
            Reopen::Tab(t) => t,
        };
        if let Some(p) = &t.path {
            // Opened again meanwhile: go to that tab.
            if let Some(i) = self.docs.iter().position(|d| d.path.as_deref().is_some_and(|q| q.eq_ignore_ascii_case(p))) {
                self.switch_to(i);
                return;
            }
        }
        let prev_cur = self.cur;
        let prev_mode = self.view_split.mode.clone();
        // An untouched Untitled tab takes the file, as Open does. Not in a
        // split: there each tab keeps its pane.
        let reuse = self.is_pristine(self.cur) && !self.view_split.is_open();
        if !reuse {
            self.new_tab();
        }
        let ok = match &t.path {
            Some(p) => self.load(p, None),
            None => {
                self.put_untitled_text(t.text.as_deref().unwrap_or(&[]));
                true
            }
        };
        if !ok {
            // load showed the error.
            if !reuse {
                self.close_tab_with(self.cur, false);
                self.cur = prev_cur.min(self.docs.len() - 1);
                self.view_split.mode = prev_mode;
                self.apply_split_visibility();
            }
            return;
        }
        let from = self.cur;
        let to = t.index.min(self.docs.len() - 1);
        if from != to {
            let d = self.docs.remove(from);
            self.docs.insert(to, d);
        }
        self.cur = to;
        let remap = |x: usize| closed_tabs::index_after_move(x, from, to);
        match prev_mode {
            split::SplitMode::Multi { layout, panes, active_pane } => {
                let panes: Vec<usize> = panes.iter().map(|&x| remap(x)).collect();
                let active_pane = active_pane.min(panes.len().saturating_sub(1));
                // The old sizes stay when the pane count stays.
                self.view_split.mode = split::SplitMode::Multi { layout, panes: panes.clone(), active_pane };
                let (panes, at) = match t.pane {
                    Some(slot) => closed_tabs::reinsert_pane(panes, to, slot, split::MAX_PANES),
                    None => {
                        // Not in a pane before: the active pane shows it, as a tab switch does.
                        let mut panes = panes;
                        panes[active_pane] = to;
                        (panes, active_pane)
                    }
                };
                self.view_split.set_multi_layout(layout, panes, at);
                self.apply_split_visibility();
            }
            other => {
                self.view_split.mode = other;
                self.switch_to(to);
            }
        }
        if let Some(st) = t.indent {
            let d = self.doc_mut();
            d.indent = st;
            d.indent_source = IndentSource::User;
        }
        // Before the scroll: the zoom changes the lines in view. The preview comes last.
        self.restore_tab_state(self.cur, &crate::session::TabState { preview: false, ..t.view.clone() });
        self.fit_scrollbars();
        let len = self.doc().shadow.len();
        let s = t.sel.0.min(len);
        let end = t.sel.1.min(len).max(s);
        unsafe { SendMessageW(self.edit(), EM_SETSEL, s, end as isize) };
        self.restore_top_line(Some(t.top_line));
        self.docs[self.cur].saved_top_line = Some(t.top_line);
        if t.view.preview && !self.view_split.is_markdown_live() && self.preview().is_null() && matches!(self.doc().kind, DocKind::Markdown | DocKind::Text) {
            self.set_preview(true);
        }
        self.sync_gutter();
        self.update_title();
        self.invalidate_chrome();
        self.update_status();
        self.schedule_autosave();
        unsafe { SetFocus(self.view()) };
    }

    /// The text of a closed Untitled tab, into the active (new) tab. It
    /// stays modified: it was never saved.
    fn put_untitled_text(&mut self, text: &[u16]) {
        let mut w = text.to_vec();
        w.push(0);
        let e = self.edit();
        SUPPRESS.with(|f| f.set(true));
        unsafe {
            SetWindowTextW(e, w.as_ptr());
            SendMessageW(e, EM_SETMODIFY, 1, 0);
        }
        SUPPRESS.with(|f| f.set(false));
        let def = self.default_indent();
        let d = self.doc_mut();
        d.shadow = text.to_vec();
        d.hist.reset();
        d.hist.forget_saved();
        d.rev = d.rev.wrapping_add(1);
        d.detect_indent(def);
    }
}
