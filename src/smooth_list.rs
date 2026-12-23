//! A LISTBOX that scrolls by pixel, for the boxes of Quick open, Command search
//! and the Outline.
//!
//! The system control moves by whole rows and draws each row on the screen. Here
//! it stays as the store (texts, item data, selection, screen reader names), and
//! a subclass owns the scroll position, the painting, the mouse and the paging
//! keys. LBS_NOREDRAW keeps the control from drawing by itself. A child
//! SCROLLBAR replaces WS_VSCROLL, whose range the control sets in rows.
//! Each paint goes into one bitmap and then to the screen in one BitBlt.
//! The list always glides; only the Windows setting that turns animations in
//! windows off makes it jump.

use crate::chrome::GdiBackBuffer;
use crate::smooth_scroll::{wheel_delta_to_steps, FrameClock, ScrollAnim};
use crate::{dialogs, theme, wide};
use std::cell::RefCell;
use std::time::Instant;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, EndPaint, FillRect, InvalidateRect, RectVisible, UpdateWindow, HBRUSH, HDC, PAINTSTRUCT, SRCCOPY,
};
use windows_sys::Win32::UI::Controls::SetScrollInfo;
use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, SetFocus, VK_DOWN, VK_END, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RIGHT, VK_UP,
};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, GetWindowSubclass, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// The window style of a list for `attach`: LBS_NOTIFY | LBS_NOREDRAW |
/// LBS_OWNERDRAWFIXED | LBS_HASSTRINGS | LBS_NOINTEGRALHEIGHT.
pub const STYLE: u32 = WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_CLIPCHILDREN | 0x0155;

/// Draws row `index` in `rc`, background included.
pub type DrawRow = unsafe fn(hdc: HDC, index: usize, rc: &RECT, selected: bool);

const WM_LIST_FRAME: u32 = WM_APP + 80;
const SUBCLASS_ID: usize = 1;
/// Scrolls while a drag of the mouse is above or below the list.
const DRAG_TIMER: usize = 0x5C01;
const DRAG_TIMER_MS: u32 = 50;

thread_local! {
    /// One clock for all openings: its thread never ends.
    static CLOCK: RefCell<FrameClock> = RefCell::new(FrameClock::default());
}

struct SmoothList {
    hwnd: HWND,
    bar: HWND,
    bar_w: i32,
    bar_shown: bool,
    row_h: i32,
    /// The scroll position in pixels. It is painted rounded.
    top: f64,
    anim: ScrollAnim,
    last_tick: Instant,
    buf: GdiBackBuffer,
    bg: HBRUSH,
    draw: DrawRow,
    dragging: bool,
    double_click: bool,
}

/// Take over the painting and the scrolling of `list` (made with `STYLE`, its
/// item height set). `bg` must live as long as the list.
pub unsafe fn attach(list: HWND, bg: HBRUSH, draw: DrawRow) {
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(list, &mut rc);
    let bar_w = GetSystemMetricsForDpi(SM_CXVSCROLL, GetDpiForWindow(list).max(96));
    let bar = CreateWindowExW(
        0,
        wide("SCROLLBAR").as_ptr(),
        std::ptr::null(),
        WS_CHILD | SBS_VERT as u32,
        rc.right - bar_w, 0, bar_w, rc.bottom,
        list,
        std::ptr::null_mut(),
        dialogs::hinstance(),
        std::ptr::null(),
    );
    theme::apply_control(bar, "DarkMode_Explorer");
    let s = Box::new(SmoothList {
        hwnd: list,
        bar,
        bar_w,
        bar_shown: false,
        row_h: (SendMessageW(list, LB_GETITEMHEIGHT, 0, 0) as i32).max(1),
        top: 0.0,
        anim: ScrollAnim::default(),
        last_tick: Instant::now(),
        buf: GdiBackBuffer::empty(),
        bg,
        draw,
        dragging: false,
        double_click: false,
    });
    SetWindowSubclass(list, Some(list_proc), SUBCLASS_ID, Box::into_raw(s) as usize);
}

/// The rows are new: show them from the top, in one paint.
pub unsafe fn refilled(list: HWND) {
    let mut data = 0usize;
    if GetWindowSubclass(list, Some(list_proc), SUBCLASS_ID, &mut data) == 0 {
        return;
    }
    let s = &mut *(data as *mut SmoothList);
    s.stop();
    s.top = 0.0;
    s.sync_bar();
    InvalidateRect(list, std::ptr::null(), 0);
}

/// The position nearest to `top` that shows row `i` in full.
fn into_view(top: f64, page: i32, row_h: i32, i: i32) -> f64 {
    let y = f64::from(i * row_h);
    // The upper limit last, so that a page smaller than a row shows its start.
    top.max(y + f64::from(row_h - page)).min(y)
}

/// The row that a paging key selects from `cur` (-1: none). None: not such a key.
fn key_row(vk: u16, cur: i32, count: i32, page_rows: i32) -> Option<i32> {
    let step = (page_rows - 1).max(1);
    let next = match vk {
        VK_UP | VK_LEFT => cur - 1,
        VK_DOWN | VK_RIGHT => cur + 1,
        VK_PRIOR => cur - step,
        VK_NEXT => cur + step,
        VK_HOME => 0,
        VK_END => count - 1,
        _ => return None,
    };
    Some(next.min(count - 1).max(0))
}

/// Windows' "Animation effects" setting.
unsafe fn animations_on() -> bool {
    let mut on: i32 = 1;
    SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut on as *mut i32 as *mut _, 0);
    on != 0
}

impl SmoothList {
    unsafe fn count(&self) -> i32 {
        (SendMessageW(self.hwnd, LB_GETCOUNT, 0, 0) as i32).max(0)
    }

    unsafe fn selected(&self) -> i32 {
        SendMessageW(self.hwnd, LB_GETCURSEL, 0, 0) as i32
    }

    /// The part with the rows: the client area without the scrollbar.
    unsafe fn area(&self) -> RECT {
        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(self.hwnd, &mut rc);
        if self.bar_shown {
            rc.right = (rc.right - self.bar_w).max(0);
        }
        rc
    }

    unsafe fn max_top(&self) -> f64 {
        f64::from((self.count() * self.row_h - self.area().bottom).max(0))
    }

    fn row_rect(&self, i: i32, area: &RECT) -> RECT {
        let y = i * self.row_h - self.top.round() as i32;
        RECT { left: 0, top: y, right: area.right, bottom: y + self.row_h }
    }

    /// The row at `y` of the client area.
    unsafe fn row_at(&self, y: i32) -> Option<i32> {
        let i = (y + self.top.round() as i32).div_euclid(self.row_h);
        (i >= 0 && i < self.count()).then_some(i)
    }

    unsafe fn invalidate_row(&self, i: i32) {
        if i >= 0 {
            let rc = self.row_rect(i, &self.area());
            InvalidateRect(self.hwnd, &rc, 0);
        }
    }

    /// Range, page and position of the scrollbar. Hidden when all rows fit.
    unsafe fn sync_bar(&mut self) {
        let page = self.area().bottom;
        let total = self.count() * self.row_h;
        let mut si: SCROLLINFO = std::mem::zeroed();
        si.cbSize = std::mem::size_of::<SCROLLINFO>() as u32;
        si.fMask = SIF_RANGE | SIF_PAGE | SIF_POS;
        si.nMax = (total - 1).max(0);
        si.nPage = page.max(0) as u32;
        si.nPos = self.top.round() as i32;
        SetScrollInfo(self.bar, SB_CTL, &si, 1);
        let show = total > page;
        if show != self.bar_shown {
            self.bar_shown = show;
            ShowWindow(self.bar, if show { SW_SHOWNA } else { SW_HIDE });
            InvalidateRect(self.hwnd, std::ptr::null(), 0);
        }
    }

    unsafe fn set_top(&mut self, top: f64) {
        let old = self.top.round() as i32;
        self.top = top.clamp(0.0, self.max_top());
        let new = self.top.round() as i32;
        if new == old {
            return;
        }
        let area = self.area();
        InvalidateRect(self.hwnd, &area, 0);
        let mut si: SCROLLINFO = std::mem::zeroed();
        si.cbSize = std::mem::size_of::<SCROLLINFO>() as u32;
        si.fMask = SIF_POS;
        si.nPos = new;
        SetScrollInfo(self.bar, SB_CTL, &si, 1);
    }

    fn stop(&mut self) {
        self.anim.cancel();
        CLOCK.with(|c| c.borrow_mut().stop());
    }

    /// Where the list is, or goes to.
    fn goal(&self) -> f64 {
        if self.anim.is_active() { self.anim.target_pos() } else { self.top }
    }

    unsafe fn glide_to(&mut self, target: f64) {
        let was_active = self.anim.is_active();
        self.anim.glide_to(self.top, target, 0.0, self.max_top());
        if !self.anim.is_active() {
            self.stop();
        } else if !animations_on() {
            if let Some(pos) = self.anim.step(f64::INFINITY) {
                self.set_top(pos);
            }
            self.stop();
        } else if !was_active {
            self.last_tick = Instant::now();
            CLOCK.with(|c| {
                let mut c = c.borrow_mut();
                // The last frame of a closed box was never taken.
                c.frame_taken();
                c.start(self.hwnd, WM_LIST_FRAME);
            });
        }
    }

    unsafe fn frame(&mut self) {
        CLOCK.with(|c| c.borrow().frame_taken());
        let now = Instant::now();
        // 100 ms at most after a stall, as in SmoothScroller::step_now.
        let dt = (now.saturating_duration_since(self.last_tick).as_secs_f64() * 1000.0).min(100.0);
        self.last_tick = now;
        if let Some(pos) = self.anim.step(dt) {
            self.set_top(pos);
        }
        if !self.anim.is_active() {
            self.stop();
        }
        // Paint in this frame, also while keys and wheel messages wait.
        UpdateWindow(self.hwnd);
    }

    unsafe fn show_row(&mut self, i: i32) {
        if i >= 0 {
            let goal = self.goal();
            let want = into_view(goal, self.area().bottom, self.row_h, i);
            if want != goal {
                self.glide_to(want);
            }
        }
    }

    unsafe fn select(&self, i: i32) {
        SendMessageW(self.hwnd, LB_SETCURSEL, i as WPARAM, 0);
    }

    /// Give a message to the control. A changed selection repaints its two rows.
    unsafe fn forward(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        let old = self.selected();
        let r = DefSubclassProc(self.hwnd, msg, wp, lp);
        let new = self.selected();
        if new != old {
            self.invalidate_row(old);
            self.invalidate_row(new);
        }
        if new != old || msg == LB_SETCURSEL {
            self.show_row(new);
        }
        r
    }

    /// Draw the rows that `target` needs into the bitmap, then copy it once.
    unsafe fn paint(&mut self, target: HDC, dirty: &RECT) {
        let area = self.area();
        if area.right <= 0 || area.bottom <= 0 {
            return;
        }
        let mem = self.buf.ensure(target, area.right, area.bottom);
        let hdc = if mem.is_null() { target } else { mem };
        let (count, selected) = (self.count(), self.selected());
        let first = self.top.round() as i32 / self.row_h;
        for i in first..count {
            let rc = self.row_rect(i, &area);
            if rc.top >= area.bottom {
                break;
            }
            // Outside the update region the copy is clipped too.
            if RectVisible(target, &rc) != 0 {
                (self.draw)(hdc, i as usize, &rc, i == selected);
            }
        }
        let end = self.row_rect(count, &area).top;
        if end < area.bottom {
            let rest = RECT { top: end.max(0), ..area };
            FillRect(hdc, &rest, self.bg);
        }
        if !mem.is_null() {
            let (w, h) = (dirty.right.min(area.right) - dirty.left, dirty.bottom - dirty.top);
            BitBlt(target, dirty.left, dirty.top, w, h, mem, dirty.left, dirty.top, SRCCOPY);
        }
    }

    unsafe fn wheel(&mut self, delta: i16) {
        let mut lines: u32 = 3;
        SystemParametersInfoW(SPI_GETWHEELSCROLLLINES, 0, &mut lines as *mut u32 as *mut _, 0);
        // u32::MAX: a page for each notch.
        let (lines, px) = if lines == u32::MAX { (1, self.area().bottom) } else { (lines, self.row_h) };
        let by = wheel_delta_to_steps(delta, lines, f64::from(px), true);
        self.glide_to(self.goal() + by);
    }

    unsafe fn scroll_bar(&mut self, code: i32) {
        let (row, page) = (f64::from(self.row_h), f64::from(self.area().bottom));
        match code {
            SB_LINEUP => self.glide_to(self.goal() - row),
            SB_LINEDOWN => self.glide_to(self.goal() + row),
            SB_PAGEUP => self.glide_to(self.goal() - page),
            SB_PAGEDOWN => self.glide_to(self.goal() + page),
            SB_TOP => self.glide_to(0.0),
            SB_BOTTOM => self.glide_to(self.max_top()),
            SB_THUMBTRACK | SB_THUMBPOSITION => {
                let mut si: SCROLLINFO = std::mem::zeroed();
                si.cbSize = std::mem::size_of::<SCROLLINFO>() as u32;
                si.fMask = SIF_TRACKPOS;
                if GetScrollInfo(self.bar, SB_CTL, &mut si) != 0 {
                    // The thumb is under the pointer: no glide after it.
                    self.stop();
                    self.set_top(f64::from(si.nTrackPos));
                }
            }
            _ => {}
        }
    }

    unsafe fn end_drag(&mut self) {
        self.dragging = false;
        KillTimer(self.hwnd, DRAG_TIMER);
    }

    /// The mouse is at `y` with the button down: select the row there. Above or
    /// below the list, the timer selects one row after the other.
    unsafe fn drag_to(&mut self, y: i32) {
        if y < 0 || y >= self.area().bottom {
            SetTimer(self.hwnd, DRAG_TIMER, DRAG_TIMER_MS, None);
            return;
        }
        KillTimer(self.hwnd, DRAG_TIMER);
        if let Some(i) = self.row_at(y) {
            if i != self.selected() {
                self.select(i);
            }
        }
    }

    unsafe fn drag_tick(&mut self) {
        let mut pt = std::mem::zeroed();
        GetCursorPos(&mut pt);
        windows_sys::Win32::Graphics::Gdi::ScreenToClient(self.hwnd, &mut pt);
        let (cur, count) = (self.selected(), self.count());
        let next = if pt.y < 0 { cur - 1 } else { cur + 1 };
        if next >= 0 && next < count {
            self.select(next);
        }
    }
}

fn y_of(lp: LPARAM) -> i32 {
    i32::from((lp >> 16) as i16)
}

unsafe extern "system" fn list_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, data: usize) -> LRESULT {
    let s = &mut *(data as *mut SmoothList);
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            s.paint(hdc, &ps.rcPaint);
            EndPaint(hwnd, &ps);
            0
        }
        WM_PRINTCLIENT => {
            let area = s.area();
            s.paint(wp as HDC, &area);
            0
        }
        // The control stays in its no-redraw state (LBS_NOREDRAW).
        WM_SETREDRAW => 0,
        WM_LIST_FRAME => {
            s.frame();
            0
        }
        WM_VSCROLL => {
            s.scroll_bar((wp & 0xFFFF) as i32);
            0
        }
        WM_MOUSEWHEEL => {
            // Not with Shift or Ctrl. Never to the parent, which sends its wheel here.
            if wp & 0x000C == 0 {
                s.wheel((wp >> 16) as i16);
            }
            0
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            SetFocus(hwnd);
            // The rows stand still under the pointer until the button is up.
            s.stop();
            if let Some(i) = s.row_at(y_of(lp)) {
                s.double_click = msg == WM_LBUTTONDBLCLK;
                s.dragging = true;
                SetCapture(hwnd);
                s.select(i);
            }
            0
        }
        WM_MOUSEMOVE => {
            if s.dragging {
                s.drag_to(y_of(lp));
            }
            0
        }
        WM_TIMER if wp == DRAG_TIMER => {
            s.drag_tick();
            0
        }
        WM_LBUTTONUP => {
            if s.dragging {
                s.end_drag();
                ReleaseCapture();
                if std::mem::take(&mut s.double_click) && s.row_at(y_of(lp)).is_some() {
                    let id = GetDlgCtrlID(hwnd) as usize & 0xFFFF;
                    SendMessageW(GetParent(hwnd), WM_COMMAND, id | ((LBN_DBLCLK as usize) << 16), hwnd as LPARAM);
                }
            }
            0
        }
        WM_CAPTURECHANGED => {
            s.end_drag();
            0
        }
        WM_KEYDOWN => {
            let count = s.count();
            match key_row(wp as u16, s.selected(), count, s.area().bottom / s.row_h) {
                Some(i) => {
                    if count > 0 {
                        s.select(i);
                    }
                    0
                }
                None => s.forward(msg, wp, lp),
            }
        }
        // WM_CHAR: the control selects the next row that starts with the letter.
        LB_SETCURSEL | LB_SELECTSTRING | WM_CHAR => s.forward(msg, wp, lp),
        // The control counts in whole rows from its own top row: screen readers
        // and scripts get the real places from here.
        LB_GETITEMRECT => {
            let i = wp as i32;
            if lp == 0 || i < 0 || i >= s.count() {
                return LB_ERR as LRESULT;
            }
            *(lp as *mut RECT) = s.row_rect(i, &s.area());
            1
        }
        LB_ITEMFROMPOINT => {
            let (x, y) = (i32::from(lp as i16), y_of(lp));
            let (area, count) = (s.area(), s.count());
            let inside = x >= 0 && x < area.right && y >= 0 && y < area.bottom;
            match s.row_at(y) {
                Some(i) if inside => i as LRESULT,
                Some(i) => (i | 0x1_0000) as LRESULT,
                None => (((if y < 0 { 0 } else { count - 1 }) & 0xFFFF) | 0x1_0000) as LRESULT,
            }
        }
        LB_GETTOPINDEX => (s.top.round() as i32 / s.row_h) as LRESULT,
        LB_SETTOPINDEX => {
            s.stop();
            s.set_top((wp as i32 as f64) * f64::from(s.row_h));
            0
        }
        WM_NCDESTROY => {
            s.stop();
            RemoveWindowSubclass(hwnd, Some(list_proc), SUBCLASS_ID);
            drop(Box::from_raw(data as *mut SmoothList));
            DefSubclassProc(hwnd, msg, wp, lp)
        }
        _ => DefSubclassProc(hwnd, msg, wp, lp),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_comes_into_view_by_the_shortest_way() {
        // Rows of 26 in a page of 100.
        assert_eq!(into_view(0.0, 100, 26, 2), 0.0, "in view: no move");
        assert_eq!(into_view(0.0, 100, 26, 3), 4.0, "half below: only the hidden part");
        assert_eq!(into_view(60.0, 100, 26, 1), 26.0, "above: to the top edge");
    }

    #[test]
    fn paging_keys_stay_in_the_list() {
        assert_eq!(key_row(VK_DOWN, -1, 30, 10), Some(0));
        assert_eq!(key_row(VK_UP, 0, 30, 10), Some(0));
        assert_eq!(key_row(VK_NEXT, 0, 30, 10), Some(9));
        assert_eq!(key_row(VK_NEXT, 25, 30, 10), Some(29));
        assert_eq!(key_row(VK_PRIOR, 5, 30, 10), Some(0));
        assert_eq!(key_row(VK_END, 5, 30, 10), Some(29));
        assert_eq!(key_row(0x41, 5, 30, 10), None);
    }
}
