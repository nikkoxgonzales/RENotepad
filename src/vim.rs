//! Optional Vim-style modal editing state machine (Normal / Insert / Visual).
//! Pure UTF-16 buffer logic with zero Win32 dependencies so all motions,
//! operators, and edge cases are directly unit-testable.

/// Active modal editing mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Normal,
    Insert,
    Visual,
}

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Mode::Normal => "NORMAL",
            Mode::Insert => "INSERT",
            Mode::Visual => "VISUAL",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PendingKey {
    G,
    D,
    Y,
}

/// Key event fed into the modal state machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VimKey {
    Esc,
    CtrlR,
    Char(char),
}

/// Resulting editor action returned by `VimState::handle_key`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VimAction {
    /// Let the native EDIT control handle the key normally (Insert mode).
    PassThrough,
    /// Key was consumed with no buffer or selection change.
    Consumed,
    /// Update selection / caret to UTF-16 range `(start, end)`.
    SetSel(usize, usize),
    /// Replace UTF-16 range `[start, end)` with `text` and set caret to `caret`.
    Replace {
        start: usize,
        end: usize,
        text: Vec<u16>,
        caret: usize,
    },
    /// Trigger document undo (`u`).
    Undo,
    /// Trigger document redo (`Ctrl+R`).
    Redo,
    /// Open Find dialog (`/`).
    OpenFind,
}

/// Self-contained Vim modal state machine.
#[derive(Clone, Debug, Default)]
pub struct VimState {
    mode: Mode,
    pending: Option<PendingKey>,
    visual_anchor: Option<usize>,
    yank_buffer: Vec<u16>,
    yank_linewise: bool,
}

impl VimState {
    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn reset_to_normal(&mut self) {
        self.mode = Mode::Normal;
        self.pending = None;
        self.visual_anchor = None;
    }

    #[cfg(test)]
    pub fn yank_text(&self) -> (&[u16], bool) {
        (&self.yank_buffer, self.yank_linewise)
    }

    pub fn handle_key(&mut self, key: VimKey, text: &[u16], sel: (usize, usize)) -> VimAction {
        let len = text.len();
        let s = sel.0.min(len);
        let e = sel.1.min(len);
        let caret = if s <= e { e } else { s };

        match self.mode {
            Mode::Insert => match key {
                VimKey::Esc => {
                    self.mode = Mode::Normal;
                    self.pending = None;
                    self.visual_anchor = None;
                    let (ls, _) = line_bounds(text, caret);
                    let pos = if caret > ls { caret - 1 } else { caret };
                    VimAction::SetSel(pos, pos)
                }
                _ => VimAction::PassThrough,
            },
            Mode::Normal => self.handle_normal(key, text, s),
            Mode::Visual => self.handle_visual(key, text, (s, e)),
        }
    }

    fn handle_normal(&mut self, key: VimKey, text: &[u16], caret: usize) -> VimAction {
        if key == VimKey::Esc {
            self.pending = None;
            return VimAction::SetSel(caret, caret);
        }
        if key == VimKey::CtrlR {
            self.pending = None;
            return VimAction::Redo;
        }
        let VimKey::Char(ch) = key else {
            return VimAction::Consumed;
        };

        if let Some(p) = self.pending.take() {
            return match (p, ch) {
                (PendingKey::G, 'g') => VimAction::SetSel(0, 0),
                (PendingKey::D, 'd') => self.delete_current_line(text, caret),
                (PendingKey::Y, 'y') => {
                    let (ls, le) = line_bounds(text, caret);
                    self.yank_buffer = text[ls..le].to_vec();
                    self.yank_linewise = true;
                    VimAction::Consumed
                }
                _ => VimAction::Consumed,
            };
        }

        match ch {
            'g' => {
                self.pending = Some(PendingKey::G);
                VimAction::Consumed
            }
            'd' => {
                self.pending = Some(PendingKey::D);
                VimAction::Consumed
            }
            'y' => {
                self.pending = Some(PendingKey::Y);
                VimAction::Consumed
            }
            'h' | 'j' | 'k' | 'l' | 'w' | 'b' | 'e' | '0' | '$' | 'G' => {
                let next = apply_motion(ch, text, caret);
                VimAction::SetSel(next, next)
            }
            'i' => {
                self.mode = Mode::Insert;
                VimAction::SetSel(caret, caret)
            }
            'a' => {
                self.mode = Mode::Insert;
                let (_, le) = line_bounds(text, caret);
                let next = if caret < le { caret + 1 } else { caret };
                VimAction::SetSel(next, next)
            }
            'I' => {
                self.mode = Mode::Insert;
                let (ls, le) = line_bounds(text, caret);
                let mut pos = ls;
                while pos < le && is_space(text[pos]) {
                    pos += 1;
                }
                VimAction::SetSel(pos, pos)
            }
            'A' => {
                self.mode = Mode::Insert;
                let (_, le) = line_bounds(text, caret);
                VimAction::SetSel(le, le)
            }
            'o' => {
                self.mode = Mode::Insert;
                let (_, le) = line_bounds(text, caret);
                let eol = detect_eol(text);
                let new_caret = le + eol.len();
                VimAction::Replace { start: le, end: le, text: eol, caret: new_caret }
            }
            'O' => {
                self.mode = Mode::Insert;
                let (ls, _) = line_bounds(text, caret);
                let eol = detect_eol(text);
                VimAction::Replace { start: ls, end: ls, text: eol, caret: ls }
            }
            'v' => {
                self.mode = Mode::Visual;
                self.visual_anchor = Some(caret);
                let (_, le) = line_bounds(text, caret);
                let end = if caret < le { caret + 1 } else { caret };
                VimAction::SetSel(caret, end)
            }
            'x' => {
                let (_, le) = line_bounds(text, caret);
                if caret < le {
                    self.yank_buffer = vec![text[caret]];
                    self.yank_linewise = false;
                    VimAction::Replace { start: caret, end: caret + 1, text: Vec::new(), caret }
                } else {
                    VimAction::Consumed
                }
            }
            'p' => self.paste(text, caret),
            'u' => VimAction::Undo,
            '/' => VimAction::OpenFind,
            _ => VimAction::Consumed,
        }
    }

    fn handle_visual(&mut self, key: VimKey, text: &[u16], sel: (usize, usize)) -> VimAction {
        let anchor = self.visual_anchor.unwrap_or(sel.0).min(text.len());
        let active = if sel.0 == anchor { sel.1 } else { sel.0 };

        if key == VimKey::Esc {
            self.mode = Mode::Normal;
            self.visual_anchor = None;
            self.pending = None;
            return VimAction::SetSel(active, active);
        }
        let VimKey::Char(ch) = key else {
            return VimAction::Consumed;
        };

        if let Some(PendingKey::G) = self.pending.take() {
            if ch == 'g' {
                return VimAction::SetSel(0, anchor);
            }
            return VimAction::Consumed;
        }

        match ch {
            'v' => {
                self.mode = Mode::Normal;
                self.visual_anchor = None;
                VimAction::SetSel(active, active)
            }
            'g' => {
                self.pending = Some(PendingKey::G);
                VimAction::Consumed
            }
            'h' | 'j' | 'k' | 'l' | 'w' | 'b' | 'e' | '0' | '$' | 'G' => {
                let next = apply_motion(ch, text, active);
                let (lo, hi) = if anchor <= next { (anchor, next) } else { (next, anchor) };
                VimAction::SetSel(lo, hi)
            }
            'd' | 'x' => {
                let (mut lo, mut hi) = (sel.0.min(sel.1), sel.0.max(sel.1));
                if lo == hi && lo < text.len() {
                    hi = lo + 1;
                }
                lo = lo.min(text.len());
                hi = hi.min(text.len());
                self.yank_buffer = text[lo..hi].to_vec();
                self.yank_linewise = false;
                self.mode = Mode::Normal;
                self.visual_anchor = None;
                if lo < hi {
                    VimAction::Replace { start: lo, end: hi, text: Vec::new(), caret: lo }
                } else {
                    VimAction::SetSel(lo, lo)
                }
            }
            'y' => {
                let (lo, hi) = (sel.0.min(sel.1).min(text.len()), sel.0.max(sel.1).min(text.len()));
                self.yank_buffer = text[lo..hi].to_vec();
                self.yank_linewise = false;
                self.mode = Mode::Normal;
                self.visual_anchor = None;
                VimAction::SetSel(lo, lo)
            }
            _ => VimAction::Consumed,
        }
    }

    fn delete_current_line(&mut self, text: &[u16], caret: usize) -> VimAction {
        if text.is_empty() {
            self.yank_buffer.clear();
            self.yank_linewise = true;
            return VimAction::Consumed;
        }
        let (ls, le) = line_bounds(text, caret);
        self.yank_buffer = text[ls..le].to_vec();
        self.yank_linewise = true;

        let eol_after = eol_len_at(text, le);
        if eol_after > 0 {
            VimAction::Replace { start: ls, end: le + eol_after, text: Vec::new(), caret: ls }
        } else if ls > 0 {
            // Last line: remove the preceding line break as well.
            let prev_eol_start = if ls >= 2 && text[ls - 2] == b'\r' as u16 && text[ls - 1] == b'\n' as u16 {
                ls - 2
            } else {
                ls - 1
            };
            let new_caret = line_bounds(text, prev_eol_start).0;
            VimAction::Replace { start: prev_eol_start, end: le, text: Vec::new(), caret: new_caret }
        } else {
            VimAction::Replace { start: 0, end: le, text: Vec::new(), caret: 0 }
        }
    }

    fn paste(&self, text: &[u16], caret: usize) -> VimAction {
        if self.yank_buffer.is_empty() {
            return VimAction::Consumed;
        }
        if self.yank_linewise {
            if text.is_empty() {
                return VimAction::Replace {
                    start: 0,
                    end: 0,
                    text: self.yank_buffer.clone(),
                    caret: 0,
                };
            }
            let (_, le) = line_bounds(text, caret);
            let eol = detect_eol(text);
            let mut inserted = Vec::with_capacity(eol.len() + self.yank_buffer.len());
            inserted.extend_from_slice(&eol);
            inserted.extend_from_slice(&self.yank_buffer);
            let new_caret = le + eol.len();
            VimAction::Replace { start: le, end: le, text: inserted, caret: new_caret }
        } else {
            let (_, le) = line_bounds(text, caret);
            let pos = if caret < le { caret + 1 } else { caret };
            let new_caret = pos + self.yank_buffer.len().saturating_sub(1);
            VimAction::Replace {
                start: pos,
                end: pos,
                text: self.yank_buffer.clone(),
                caret: new_caret,
            }
        }
    }
}

fn is_newline(c: u16) -> bool {
    c == b'\n' as u16 || c == b'\r' as u16
}

fn is_space(c: u16) -> bool {
    c == b' ' as u16 || c == b'\t' as u16
}

fn is_word_char(c: u16) -> bool {
    c == b'_' as u16 || char::from_u32(c as u32).is_some_and(|ch| ch.is_alphanumeric())
}

fn eol_len_at(text: &[u16], pos: usize) -> usize {
    if pos >= text.len() {
        0
    } else if text[pos] == b'\r' as u16 && text.get(pos + 1) == Some(&(b'\n' as u16)) {
        2
    } else if is_newline(text[pos]) {
        1
    } else {
        0
    }
}

fn detect_eol(text: &[u16]) -> Vec<u16> {
    for i in 0..text.len() {
        if text[i] == b'\r' as u16 && text.get(i + 1) == Some(&(b'\n' as u16)) {
            return vec![b'\r' as u16, b'\n' as u16];
        }
        if text[i] == b'\n' as u16 {
            return vec![b'\n' as u16];
        }
    }
    vec![b'\r' as u16, b'\n' as u16]
}

/// Returns `(line_start, line_end_excluding_eol)` for the line containing `pos`.
pub fn line_bounds(text: &[u16], pos: usize) -> (usize, usize) {
    let mut p = pos.min(text.len());
    // If caret landed on \n of a \r\n pair, step back to \r.
    if p > 0 && p < text.len() && text[p] == b'\n' as u16 && text[p - 1] == b'\r' as u16 {
        p -= 1;
    }
    let mut ls = p;
    while ls > 0 && !is_newline(text[ls - 1]) {
        ls -= 1;
    }
    let mut le = p;
    while le < text.len() && !is_newline(text[le]) {
        le += 1;
    }
    (ls, le)
}

fn apply_motion(ch: char, text: &[u16], caret: usize) -> usize {
    let len = text.len();
    let pos = caret.min(len);
    let (ls, le) = line_bounds(text, pos);
    match ch {
        'h' => if pos > ls { pos - 1 } else { ls },
        'l' => if pos < le { pos + 1 } else { le },
        '0' => ls,
        '$' => le,
        'G' => {
            if len == 0 {
                0
            } else {
                line_bounds(text, len).0
            }
        }
        'j' => {
            let col = pos - ls;
            let eol = eol_len_at(text, le);
            if eol == 0 {
                pos
            } else {
                let next_ls = le + eol;
                let (_, next_le) = line_bounds(text, next_ls);
                (next_ls + col).min(next_le)
            }
        }
        'k' => {
            if ls == 0 {
                pos
            } else {
                let col = pos - ls;
                let prev_end = if ls >= 2 && text[ls - 2] == b'\r' as u16 && text[ls - 1] == b'\n' as u16 {
                    ls - 2
                } else {
                    ls - 1
                };
                let (prev_ls, prev_le) = line_bounds(text, prev_end);
                (prev_ls + col).min(prev_le)
            }
        }
        'w' => next_word_start(text, pos),
        'b' => prev_word_start(text, pos),
        'e' => next_word_end(text, pos),
        _ => pos,
    }
}

fn next_word_start(text: &[u16], pos: usize) -> usize {
    let len = text.len();
    if pos >= len {
        return len;
    }
    let mut i = pos;
    if is_word_char(text[i]) {
        while i < len && is_word_char(text[i]) {
            i += 1;
        }
    } else if !is_space(text[i]) && !is_newline(text[i]) {
        while i < len && !is_word_char(text[i]) && !is_space(text[i]) && !is_newline(text[i]) {
            i += 1;
        }
    }
    while i < len && (is_space(text[i]) || is_newline(text[i])) {
        i += 1;
    }
    i
}

fn prev_word_start(text: &[u16], pos: usize) -> usize {
    if pos == 0 || text.is_empty() {
        return 0;
    }
    let mut i = pos.min(text.len()) - 1;
    while i > 0 && (is_space(text[i]) || is_newline(text[i])) {
        i -= 1;
    }
    if is_word_char(text[i]) {
        while i > 0 && is_word_char(text[i - 1]) {
            i -= 1;
        }
    } else if !is_space(text[i]) && !is_newline(text[i]) {
        while i > 0 && !is_word_char(text[i - 1]) && !is_space(text[i - 1]) && !is_newline(text[i - 1]) {
            i -= 1;
        }
    }
    i
}

fn next_word_end(text: &[u16], pos: usize) -> usize {
    let len = text.len();
    if len == 0 || pos + 1 >= len {
        return len.saturating_sub(1);
    }
    let mut i = pos + 1;
    while i < len && (is_space(text[i]) || is_newline(text[i])) {
        i += 1;
    }
    if i >= len {
        return len.saturating_sub(1);
    }
    if is_word_char(text[i]) {
        while i + 1 < len && is_word_char(text[i + 1]) {
            i += 1;
        }
    } else {
        while i + 1 < len && !is_word_char(text[i + 1]) && !is_space(text[i + 1]) && !is_newline(text[i + 1]) {
            i += 1;
        }
    }
    i
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn s(v: &[u16]) -> String {
        String::from_utf16_lossy(v)
    }

    fn apply_action(buf: &mut Vec<u16>, sel: &mut (usize, usize), act: VimAction) {
        match act {
            VimAction::SetSel(a, b) => *sel = (a, b),
            VimAction::Replace { start, end, text, caret } => {
                buf.splice(start..end, text);
                *sel = (caret, caret);
            }
            _ => {}
        }
    }

    #[test]
    fn mode_transitions_and_escape() {
        let mut vim = VimState::default();
        let buf = u("hello world");
        assert_eq!(vim.mode(), Mode::Normal);
        assert_eq!(vim.mode().label(), "NORMAL");

        // Enter Insert via i
        assert_eq!(vim.handle_key(VimKey::Char('i'), &buf, (2, 2)), VimAction::SetSel(2, 2));
        assert_eq!(vim.mode(), Mode::Insert);
        assert_eq!(vim.mode().label(), "INSERT");
        assert_eq!(vim.handle_key(VimKey::Char('x'), &buf, (2, 2)), VimAction::PassThrough);

        // Esc returns to Normal and steps caret back 1 within line
        assert_eq!(vim.handle_key(VimKey::Esc, &buf, (3, 3)), VimAction::SetSel(2, 2));
        assert_eq!(vim.mode(), Mode::Normal);

        // Enter Visual via v and exit via Esc
        assert_eq!(vim.handle_key(VimKey::Char('v'), &buf, (2, 2)), VimAction::SetSel(2, 3));
        assert_eq!(vim.mode(), Mode::Visual);
        assert_eq!(vim.mode().label(), "VISUAL");
        assert_eq!(vim.handle_key(VimKey::Esc, &buf, (2, 5)), VimAction::SetSel(5, 5));
        assert_eq!(vim.mode(), Mode::Normal);
    }

    #[test]
    fn motions_hjkl_words_line_bounds_and_gg_g() {
        let mut vim = VimState::default();
        let buf = u("alpha beta\r\ngamma delta\r\nomega");

        // l, h, $, 0
        assert_eq!(vim.handle_key(VimKey::Char('l'), &buf, (0, 0)), VimAction::SetSel(1, 1));
        assert_eq!(vim.handle_key(VimKey::Char('h'), &buf, (1, 1)), VimAction::SetSel(0, 0));
        assert_eq!(vim.handle_key(VimKey::Char('h'), &buf, (0, 0)), VimAction::SetSel(0, 0));
        assert_eq!(vim.handle_key(VimKey::Char('$'), &buf, (2, 2)), VimAction::SetSel(10, 10));
        assert_eq!(vim.handle_key(VimKey::Char('0'), &buf, (10, 10)), VimAction::SetSel(0, 0));

        // w, e, b
        assert_eq!(vim.handle_key(VimKey::Char('w'), &buf, (0, 0)), VimAction::SetSel(6, 6));
        assert_eq!(vim.handle_key(VimKey::Char('e'), &buf, (6, 6)), VimAction::SetSel(9, 9));
        assert_eq!(vim.handle_key(VimKey::Char('b'), &buf, (9, 9)), VimAction::SetSel(6, 6));

        // j, k preserve column
        assert_eq!(vim.handle_key(VimKey::Char('j'), &buf, (3, 3)), VimAction::SetSel(15, 15));
        assert_eq!(vim.handle_key(VimKey::Char('k'), &buf, (15, 15)), VimAction::SetSel(3, 3));

        // G and gg
        assert_eq!(vim.handle_key(VimKey::Char('G'), &buf, (0, 0)), VimAction::SetSel(25, 25));
        assert_eq!(vim.handle_key(VimKey::Char('g'), &buf, (25, 25)), VimAction::Consumed);
        assert_eq!(vim.handle_key(VimKey::Char('g'), &buf, (25, 25)), VimAction::SetSel(0, 0));
    }

    #[test]
    fn dd_yy_p_x_and_open_lines() {
        let mut vim = VimState::default();
        let mut buf = u("first\r\nsecond\r\nthird");
        let mut sel = (7, 7); // start of "second"

        // yy + p duplicates line below
        assert_eq!(vim.handle_key(VimKey::Char('y'), &buf, sel), VimAction::Consumed);
        assert_eq!(vim.handle_key(VimKey::Char('y'), &buf, sel), VimAction::Consumed);
        assert_eq!(s(vim.yank_text().0), "second");
        assert!(vim.yank_text().1);

        let act = vim.handle_key(VimKey::Char('p'), &buf, sel);
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(s(&buf), "first\r\nsecond\r\nsecond\r\nthird");

        // dd deletes current line
        assert_eq!(vim.handle_key(VimKey::Char('d'), &buf, sel), VimAction::Consumed);
        let act = vim.handle_key(VimKey::Char('d'), &buf, sel);
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(s(&buf), "first\r\nsecond\r\nthird");

        // x deletes single char
        let act = vim.handle_key(VimKey::Char('x'), &buf, (0, 0));
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(s(&buf), "irst\r\nsecond\r\nthird");

        // o opens line below in Insert mode
        let act = vim.handle_key(VimKey::Char('o'), &buf, (0, 0));
        assert_eq!(vim.mode(), Mode::Insert);
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(s(&buf), "irst\r\n\r\nsecond\r\nthird");
        assert_eq!(sel, (6, 6));
    }

    #[test]
    fn visual_selection_yank_and_delete() {
        let mut vim = VimState::default();
        let mut buf = u("hello world");
        let mut sel = (0, 0);

        let act = vim.handle_key(VimKey::Char('v'), &buf, sel);
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(vim.mode(), Mode::Visual);

        let act = vim.handle_key(VimKey::Char('w'), &buf, sel);
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(sel, (0, 6));

        let act = vim.handle_key(VimKey::Char('d'), &buf, sel);
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(vim.mode(), Mode::Normal);
        assert_eq!(s(&buf), "world");
        assert_eq!(s(vim.yank_text().0), "hello ");
    }

    #[test]
    fn undo_redo_find_and_edge_cases() {
        let mut vim = VimState::default();
        let empty = u("");
        assert_eq!(vim.handle_key(VimKey::Char('u'), &empty, (0, 0)), VimAction::Undo);
        assert_eq!(vim.handle_key(VimKey::CtrlR, &empty, (0, 0)), VimAction::Redo);
        assert_eq!(vim.handle_key(VimKey::Char('/'), &empty, (0, 0)), VimAction::OpenFind);
        assert_eq!(vim.handle_key(VimKey::Char('h'), &empty, (0, 0)), VimAction::SetSel(0, 0));
        assert_eq!(vim.handle_key(VimKey::Char('l'), &empty, (0, 0)), VimAction::SetSel(0, 0));
        assert_eq!(vim.handle_key(VimKey::Char('x'), &empty, (0, 0)), VimAction::Consumed);
        assert_eq!(vim.handle_key(VimKey::Char('d'), &empty, (0, 0)), VimAction::Consumed);
        assert_eq!(vim.handle_key(VimKey::Char('d'), &empty, (0, 0)), VimAction::Consumed);

        // Single line dd empties cleanly
        let mut single = u("only");
        let mut sel = (2, 2);
        assert_eq!(vim.handle_key(VimKey::Char('d'), &single, sel), VimAction::Consumed);
        let act = vim.handle_key(VimKey::Char('d'), &single, sel);
        apply_action(&mut single, &mut sel, act);
        assert_eq!(s(&single), "");
        assert_eq!(sel, (0, 0));
    }
}
