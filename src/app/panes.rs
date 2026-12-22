//! Split panes: the header of each pane (file name, x), the frame (accent on
//! the active pane), the red "Closes this pane" preview, and the drop targets
//! of a drag ("Open here"). Geometry and choices are in split.rs; the OLE side
//! is in dragdrop.rs; the picture over a pane is pane_overlay.rs.

use super::*;
use crate::dragdrop::{self, Payload};
use crate::pane_overlay::Kind;
use split::{DropTarget, HeaderPart};

/// UI-test hook (tests/ui/drag_panes.ps1): wparam = client x | y << 16.
/// lparam 0 clears the drop highlight; 1 shows it as a file drag over that
/// point would; 0x100 + k drops tab k there. Answers the target: 0 none,
/// 1000 the whole editor, i + 1 pane i.
pub(super) const WM_DROP_PROBE: u32 = WM_APP + 63;
/// UI-test hook for the pane headers: wparam = pane. lparam 0 answers the
/// middle of its x (x | y << 16), 5 a point on its title, 0 when there is no
/// such pane; 1 holds the red preview on it, 2 lets it go; 3 answers a global
/// atom with the x's tooltip ("title\ntext"); 4 answers the pane with the red
/// preview + 1 (0 none) | the overlay kind << 8 (1 drop, 2 close).
pub(super) const WM_PANE_HEADER: u32 = WM_APP + 64;
/// A drop to carry out after the OLE drag loop: LPARAM = Box<(DropTarget, Payload)>.
pub(super) const WM_DROP_APPLY: u32 = WM_APP + 65;

fn win(r: split::PaneRect) -> RECT {
    pane_rect_to_win(r)
}

fn target_code(t: Option<DropTarget>) -> isize {
    match t {
        None => 0,
        Some(DropTarget::Editor) => 1000,
        Some(DropTarget::Pane(i)) => i as isize + 1,
    }
}

/// OLE DragEnter / DragOver: show the target under client point (x, y).
/// `tab`: a tab of this window is dragged (the tab strip is no target for it).
pub fn drop_over(x: i32, y: i32, tab: bool) -> bool {
    let Some(a) = try_app() else { return false };
    let t = a.drop_target_at(x, y, tab);
    a.set_drop_highlight(t);
    t.is_some()
}

/// OLE DragLeave and the end of Drop: no highlight.
pub fn drop_over_end() {
    if let Some(a) = try_app() {
        a.set_drop_highlight(None);
    }
}

/// OLE Drop at client point (x, y). The open runs after the drag loop
/// (WM_DROP_APPLY): a prompt inside it would hold the source's drag.
pub fn drop_apply(x: i32, y: i32, p: Payload) -> bool {
    let Some(a) = try_app() else { return false };
    let Some(t) = a.drop_target_at(x, y, matches!(p, Payload::Tab(_))) else { return false };
    let b = Box::into_raw(Box::new((t, p)));
    if unsafe { PostMessageW(a.hwnd, WM_DROP_APPLY, 0, b as isize) } == 0 {
        drop(unsafe { Box::from_raw(b) });
        return false;
    }
    true
}

thread_local! {
    /// The second pane of the same file had the focus last, not the tab's editor.
    pub(super) static SECOND_PANE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

impl App {
    /// The tab that split pane `pane` shows.
    fn pane_tab(&self, pane: usize) -> Option<usize> {
        match &self.view_split.mode {
            split::SplitMode::Multi { panes, .. } => panes.get(pane).copied(),
            split::SplitMode::SameDoc | split::SplitMode::MarkdownLive => (pane < 2).then_some(self.cur),
            split::SplitMode::Off => None,
        }
    }

    /// The pane drawn as the active one.
    pub(super) fn shown_active_pane(&self) -> usize {
        match &self.view_split.mode {
            split::SplitMode::Multi { active_pane, .. } => *active_pane,
            split::SplitMode::SameDoc if !self.split_clone_edit.is_null() && unsafe { GetFocus() } == self.split_clone_edit => 1,
            _ => 0,
        }
    }

    /// The editor that commands act on: the second pane of the same file when it
    /// had the focus last (a dialog or a menu can have it now), else the tab's editor.
    pub(super) fn pane_edit(&self) -> HWND {
        if SECOND_PANE.with(|s| s.get()) && self.view_split.is_same_doc() && !self.split_clone_edit.is_null() { self.split_clone_edit } else { self.edit() }
    }

    /// Run `f`, which works on the tab's editor, for the pane `h`. For the second pane
    /// of the same file the tab's editor gets that pane's selection first, and the
    /// result goes back to the pane. The tab's editor keeps its own caret and view.
    pub(super) fn on_pane<R>(&mut self, h: HWND, f: impl FnOnce(&mut Self) -> R) -> R {
        if h.is_null() || h != self.split_clone_edit {
            return f(self);
        }
        let main = self.edit();
        let (own, sel) = (self.sel(), dialogs::edit_sel(h));
        unsafe {
            let top = SendMessageW(main, EM_GETFIRSTVISIBLELINE, 0, 0);
            // A selection made upward has its caret at the start.
            let up = SendMessageW(h, EM_GETCARETINDEX, 0, 0) as usize == sel.0;
            let (anchor, caret) = if up { (sel.1, sel.0) } else { sel };
            SendMessageW(main, EM_SETSEL, anchor, caret as isize);
            let second = SECOND_PANE.with(|s| s.replace(false));
            let r = f(self);
            // The command can close the pane or show another tab.
            if self.split_clone_edit != h || self.edit() != main {
                return r;
            }
            SECOND_PANE.with(|s| s.set(second));
            let now = self.sel();
            if now != sel {
                let up = now.0 != now.1 && SendMessageW(main, EM_GETCARETINDEX, 0, 0) as usize == now.0;
                let (anchor, caret) = if up { (now.1, now.0) } else { now };
                SendMessageW(h, EM_SETSEL, anchor, caret as isize);
                if now != (0, GetWindowTextLengthW(h).max(0) as usize) {
                    SendMessageW(h, EM_SCROLLCARET, 0, 0); // not for Select all
                }
            }
            SendMessageW(main, EM_SETSEL, own.0, own.1 as isize);
            let moved = top - SendMessageW(main, EM_GETFIRSTVISIBLELINE, 0, 0);
            if moved != 0 {
                SendMessageW(main, EM_LINESCROLL, 0, moved);
            }
            // A dialog gave the focus back to the tab's editor.
            if second && GetFocus() == main {
                SetFocus(h);
            }
            r
        }
    }

    /// The header, x and content of each split pane; empty with no split.
    pub(super) fn pane_chromes(&self) -> Vec<split::PaneChrome> {
        if !self.view_split.is_open() {
            return Vec::new();
        }
        let Some(mg) = self.multi_split_geo() else { return Vec::new() };
        let (hh, fr, cw) = (self.s(split::PANE_HEADER_H), self.s(split::PANE_FRAME).max(1), self.s(split::PANE_CLOSE_W));
        mg.panes.iter().map(|&p| split::pane_chrome(p, hh, fr, cw)).collect()
    }

    fn pane_title(&self, pane: usize) -> String {
        let Some(t) = self.pane_tab(pane).filter(|&t| t < self.docs.len()) else { return String::new() };
        let mut s = self.tab_title(t);
        if self.view_split.is_markdown_live() && pane == 1 {
            s = format!("{s} \u{00B7} {}", i18n::tr().btn_preview);
        }
        if self.doc_modified(t) {
            s.push_str(" \u{2022}");
        }
        s
    }

    /// WM_PAINT: the frame and the header of each split pane.
    pub(super) fn paint_split_panes(&self, hdc: HDC) {
        let active = self.shown_active_pane();
        let red = self.split_hdr.red_preview();
        for (i, c) in self.pane_chromes().iter().enumerate() {
            let look = chrome::SplitPaneLook {
                active: i == active,
                close_hover: self.split_hdr.hover == Some((i, HeaderPart::Close)),
                close_pressed: self.split_hdr.pressed == Some(i),
                red: red == Some(i),
            };
            self.chrome.paint_split_pane(hdc, &win(c.pane), &win(c.header), &win(c.close), &win(c.content), &self.pane_title(i), look);
        }
    }

    /// Paint the pane frames and headers again (the editors stay).
    pub(super) fn invalidate_split_panes(&self) {
        for c in self.pane_chromes() {
            unsafe { InvalidateRect(self.hwnd, &win(c.pane), 0) };
        }
    }

    /// WM_MOUSEMOVE: the hover of the pane headers.
    pub(super) fn split_header_move(&mut self, x: i32, y: i32) {
        let hit = split::hit_header(&self.pane_chromes(), x, y);
        if hit != self.split_hdr.hover {
            let was_close = matches!(self.split_hdr.hover, Some((_, HeaderPart::Close)));
            self.split_hdr.hover = hit;
            self.invalidate_split_panes();
            self.refresh_pane_overlay();
            if was_close || matches!(hit, Some((_, HeaderPart::Close))) {
                self.move_chrome_tip();
            }
        }
    }

    /// WM_MOUSELEAVE: no header hover.
    pub(super) fn split_header_leave(&mut self) {
        if self.split_hdr.hover.take().is_some() {
            self.invalidate_split_panes();
            self.refresh_pane_overlay();
            self.move_chrome_tip();
        }
    }

    /// WM_LBUTTONDOWN: true when a pane header took the click.
    pub(super) fn split_header_down(&mut self, x: i32, y: i32) -> bool {
        match split::hit_header(&self.pane_chromes(), x, y) {
            Some((i, HeaderPart::Close)) => {
                self.split_hdr.pressed = Some(i);
                unsafe { SetCapture(self.hwnd) };
                self.invalidate_split_panes();
                self.refresh_pane_overlay();
                true
            }
            Some((i, HeaderPart::Title)) => {
                self.activate_pane_by_header(i);
                true
            }
            None => false,
        }
    }

    /// WM_LBUTTONUP: a release on the x that was pressed closes its pane.
    pub(super) fn split_header_up(&mut self, x: i32, y: i32) -> bool {
        let Some(i) = self.split_hdr.pressed.take() else { return false };
        unsafe {
            if GetCapture() == self.hwnd {
                ReleaseCapture();
            }
        }
        if split::hit_header(&self.pane_chromes(), x, y) == Some((i, HeaderPart::Close)) {
            self.close_pane_by_header(i);
        } else {
            self.invalidate_split_panes();
            self.refresh_pane_overlay();
        }
        true
    }

    /// WM_MBUTTONUP: a middle click on a header closes that pane.
    pub(super) fn split_header_middle(&mut self, x: i32, y: i32) -> bool {
        match split::hit_header(&self.pane_chromes(), x, y) {
            Some((i, _)) => {
                self.close_pane_by_header(i);
                true
            }
            None => false,
        }
    }

    /// WM_CAPTURECHANGED: a pressed x lets go.
    pub(super) fn split_header_cancel(&mut self) {
        if self.split_hdr.pressed.take().is_some() {
            self.invalidate_split_panes();
            self.refresh_pane_overlay();
        }
    }

    /// The menu item *Close active split pane* is selected (keyboard or
    /// pointer): preview it on the active pane. None when it is not.
    pub(super) fn set_held_close_preview(&mut self, pane: Option<usize>) {
        if self.split_hdr.held != pane {
            self.split_hdr.held = pane;
            self.invalidate_split_panes();
            self.refresh_pane_overlay();
        }
    }

    /// Close pane `i` from its header: the pane goes, its tab stays open.
    fn close_pane_by_header(&mut self, i: usize) {
        self.split_hdr = split::HeaderState::default();
        self.overlay.hide();
        self.close_specific_split_pane(i);
        self.move_chrome_tip();
    }

    fn activate_pane_by_header(&mut self, i: usize) {
        let target = if self.view_split.is_same_doc() {
            if i == 1 { self.split_clone_edit } else { self.edit() }
        } else if self.view_split.is_markdown_live() {
            if i == 1 { self.preview() } else { self.edit() }
        } else {
            self.activate_split_pane(i);
            self.view()
        };
        if !target.is_null() {
            unsafe { SetFocus(target) };
        }
        self.invalidate_split_panes();
    }

    /// The rectangle of the hovered x, for the tooltip.
    pub(super) fn pane_close_tip_rect(&self) -> Option<RECT> {
        let Some((i, HeaderPart::Close)) = self.split_hdr.hover else { return None };
        self.pane_chromes().get(i).map(|c| win(c.close))
    }

    /// Show the overlay that the state asks for: a drop target first, else a
    /// close preview, else none.
    pub(super) fn refresh_pane_overlay(&mut self) {
        let tr = i18n::tr();
        let want = if let Some(t) = self.drop_hl {
            match t {
                DropTarget::Pane(i) => self.pane_chromes().get(i).map(|c| win(c.pane)),
                DropTarget::Editor => Some(win(self.split_area())),
            }
            .map(|r| (r, Kind::Drop, tr.drop_open_here))
        } else if let Some(i) = self.split_hdr.red_preview() {
            self.pane_chromes().get(i).map(|c| (win(c.content), Kind::Close, tr.pane_closes_this))
        } else {
            None
        };
        match want {
            Some((r, k, label)) => self.overlay.show(self.hwnd, r, k, label, self.dpi),
            None => self.overlay.hide(),
        }
    }

    pub(super) fn set_drop_highlight(&mut self, t: Option<DropTarget>) {
        if self.drop_hl != t {
            self.drop_hl = t;
            self.refresh_pane_overlay();
        }
    }

    /// The drop target under client point (x, y). For a tab only the panes
    /// (or the editor) count, not the tab strip and the menu bar.
    pub(super) fn drop_target_at(&self, x: i32, y: i32, tab: bool) -> Option<DropTarget> {
        let mut rc: RECT = unsafe { std::mem::zeroed() };
        unsafe { GetClientRect(self.hwnd, &mut rc) };
        let area = self.split_area();
        if tab && y < area.top {
            return None;
        }
        let panes = if self.view_split.is_open() { self.multi_split_geo().map(|g| g.panes).unwrap_or_default() } else { Vec::new() };
        split::drop_target(x, y, &panes, self.shown_active_pane(), area, rc.right)
    }

    /// Carry out a drop: files open (a folder becomes the folder pane's root),
    /// a tab shows in the pane.
    pub(super) fn apply_drop(&mut self, t: DropTarget, p: Payload) {
        let pane = match t {
            DropTarget::Pane(i) if self.view_split.is_multi() => Some(i),
            _ => None,
        };
        match p {
            Payload::Files(paths) => {
                for f in paths {
                    if std::path::Path::new(&f).is_dir() {
                        self.set_folder(Some(f.into()));
                    } else if let Some(i) = pane {
                        self.open_path_in_split_pane(&f, Some(i));
                    } else {
                        self.open_path(&f, None);
                    }
                }
            }
            Payload::Tab(k) if k < self.docs.len() => match pane {
                Some(i) => self.show_tab_in_pane(k, i),
                None => {
                    if k != self.cur {
                        self.switch_to(k);
                    }
                    unsafe { SetFocus(self.view()) };
                }
            },
            Payload::Tab(_) => {}
        }
    }

    /// Show tab `k` in split pane `slot`; a tab already in another pane
    /// swaps places (each tab shows in one pane at most).
    fn show_tab_in_pane(&mut self, k: usize, slot: usize) {
        if self.view_split.is_markdown_live() {
            self.drop_live_previews();
        }
        let layout = self.view_split.layout_kind().unwrap_or(split::SplitLayout::Columns);
        let (panes, target) = split::place_in_pane(self.view_split.panes().to_vec(), k, Some(slot), self.docs.len(), self.cur);
        if panes.len() >= 2 {
            self.view_split.set_multi_layout(layout, panes, target);
        } else {
            self.view_split.close();
        }
        self.cur = k;
        self.apply_split_visibility();
        unsafe { SetFocus(self.view()) };
    }

    /// A press on tab `i` that turns into a drag: drag the tab with its
    /// picture. Posted clicks (the UI tests) never drag: the button is not down.
    pub(super) fn maybe_drag_tab(&mut self, i: usize, x: i32, y: i32) {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_LBUTTON;
        if i >= self.docs.len() || unsafe { GetKeyState(VK_LBUTTON as i32) } >= 0 {
            return;
        }
        let mut pt = POINT { x, y };
        unsafe { ClientToScreen(self.hwnd, &mut pt) };
        if unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::DragDetect(self.hwnd, pt) } == 0 {
            return;
        }
        let name = self.tab_title(i);
        let icon_of = self.docs[i].path.clone().unwrap_or_else(|| format!("{name}.txt"));
        dragdrop::drag_tab(self.hwnd, i, &name, &icon_of, self.dpi);
    }

    /// WM_DROP_PROBE (UI tests).
    pub(super) fn test_drop_probe(&mut self, wparam: WPARAM, lparam: LPARAM) -> isize {
        let (x, y) = ((wparam & 0xFFFF) as i16 as i32, ((wparam >> 16) & 0xFFFF) as i16 as i32);
        match lparam {
            0 => {
                self.set_drop_highlight(None);
                0
            }
            1 => {
                let t = self.drop_target_at(x, y, false);
                self.set_drop_highlight(t);
                target_code(t)
            }
            l if l >= 0x100 => {
                let t = self.drop_target_at(x, y, true);
                self.set_drop_highlight(None);
                if let Some(t) = t {
                    self.apply_drop(t, Payload::Tab((l - 0x100) as usize));
                }
                target_code(t)
            }
            _ => 0,
        }
    }

    /// WM_PANE_HEADER (UI tests).
    pub(super) fn test_pane_header(&mut self, pane: usize, op: isize) -> isize {
        let ch = self.pane_chromes();
        let pack = |x: i32, y: i32| (x as isize & 0xFFFF) | ((y as isize & 0xFFFF) << 16);
        match op {
            0 => ch.get(pane).map_or(0, |c| pack((c.close.left + c.close.right) / 2, (c.close.top + c.close.bottom) / 2)),
            5 => ch.get(pane).map_or(0, |c| pack(c.header.left + self.s(12), (c.header.top + c.header.bottom) / 2)),
            1 if pane < ch.len() => {
                self.set_held_close_preview(Some(pane));
                1
            }
            2 => {
                self.set_held_close_preview(None);
                1
            }
            3 => {
                let w = wide(i18n::tr().tip_close_pane);
                unsafe { windows_sys::Win32::System::DataExchange::GlobalAddAtomW(w.as_ptr()) as isize }
            }
            4 => {
                let kind = match self.overlay.shown() {
                    Some((_, Kind::Drop)) => 1,
                    Some((_, Kind::Close)) => 2,
                    None => 0,
                };
                self.split_hdr.red_preview().map_or(0, |i| i as isize + 1) | (kind << 8)
            }
            _ => 0,
        }
    }
}
