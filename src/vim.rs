//! Optional modal editing state machine supporting Vim (Normal / Insert / Visual)
//! and Helix (selection-first Normal / Insert / Select) presets.
//! Pure UTF-16 buffer logic with zero Win32 dependencies so all motions,
//! operators, and edge cases are directly unit-testable.

/// Active modal editing keybinding preset.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Preset {
    #[default]
    Vim,
    Helix,
}

/// Active modal editing mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Normal,
    Insert,
    Visual,
    Select,
}

impl Mode {
    pub fn label(self) -> &'static str {
        let tr = crate::i18n::tr();
        match self {
            Mode::Normal => tr.mode_vim_normal,
            Mode::Insert => tr.mode_vim_insert,
            Mode::Visual => tr.mode_vim_visual,
            Mode::Select => tr.mode_vim_select,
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

/// Self-contained modal editing state machine (Vim and Helix presets).
#[derive(Clone, Debug, Default)]
pub struct VimState {
    preset: Preset,
    mode: Mode,
    pending: Option<PendingKey>,
    visual_anchor: Option<usize>,
    helix_anchor: Option<usize>,
    helix_head: Option<usize>,
    yank_buffer: Vec<u16>,
    yank_linewise: bool,
}

impl VimState {
    pub fn with_preset(preset: Preset) -> Self {
        Self { preset, ..Self::default() }
    }

    #[cfg(test)]
    pub fn preset(&self) -> Preset {
        self.preset
    }

    pub fn set_preset(&mut self, preset: Preset) {
        self.preset = preset;
        self.reset_to_normal();
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn mode_label(&self) -> &'static str {
        match self.preset {
            Preset::Vim => self.mode.label(),
            Preset::Helix => {
                let tr = crate::i18n::tr();
                match self.mode {
                    Mode::Normal => tr.mode_helix_normal,
                    Mode::Insert => tr.mode_helix_insert,
                    Mode::Select | Mode::Visual => tr.mode_helix_select,
                }
            }
        }
    }

    pub fn reset_to_normal(&mut self) {
        self.mode = Mode::Normal;
        self.pending = None;
        self.visual_anchor = None;
        self.helix_anchor = None;
        self.helix_head = None;
    }

    /// Drop any in-progress multi-key sequence (pending g/d/y) without
    /// leaving Normal mode or touching anchors. Called when the caret leaves
    /// the keyboard: a mouse click, or focus moving to another control or
    /// split pane. Without this, g <click> g would jump to the document
    /// start long after the first g was meant to be abandoned.
    pub fn clear_pending(&mut self) {
        self.pending = None;
    }

    /// Current Helix selection as an ordered `(lo, hi)` range, if one is
    /// tracked. The app layer uses it after a `Replace` (whose caret is a
    /// single position) so a Helix paste stays visibly selected.
    pub fn helix_selection(&self) -> Option<(usize, usize)> {
        match (self.helix_anchor, self.helix_head) {
            (Some(a), Some(h)) => Some((a.min(h), a.max(h))),
            _ => None,
        }
    }

    #[cfg(test)]
    pub fn yank_text(&self) -> (&[u16], bool) {
        (&self.yank_buffer, self.yank_linewise)
    }

    pub fn handle_key(&mut self, key: VimKey, text: &[u16], sel: (usize, usize)) -> VimAction {
        if self.preset == Preset::Helix {
            return self.handle_helix_key(key, text, sel);
        }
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
            Mode::Visual | Mode::Select => self.handle_visual(key, text, (s, e)),
        }
    }

    fn sync_helix_sel(&mut self, sel: (usize, usize), len: usize) -> (usize, usize) {
        // EM_GETSEL reports only an unordered range, so the anchor/head
        // direction of a selection set from outside (mouse drag, EM_SETSEL)
        // is not observable. Adopt it forward (anchor = lo, head = hi); a
        // selection set by this machine keeps its stored direction below,
        // which is what backward motions (b, extending Select mode) rely on.
        let lo = sel.0.min(sel.1).min(len);
        let hi = sel.0.max(sel.1).min(len);
        if let (Some(a), Some(h)) = (self.helix_anchor, self.helix_head) {
            if a.min(h) == lo && a.max(h) == hi {
                return (a, h);
            }
        }
        self.helix_anchor = Some(lo);
        self.helix_head = Some(hi);
        (lo, hi)
    }

    fn set_helix_sel(&mut self, anchor: usize, head: usize) -> VimAction {
        self.helix_anchor = Some(anchor);
        self.helix_head = Some(head);
        let (lo, hi) = if anchor <= head { (anchor, head) } else { (head, anchor) };
        VimAction::SetSel(lo, hi)
    }

    fn handle_helix_key(&mut self, key: VimKey, text: &[u16], sel: (usize, usize)) -> VimAction {
        let len = text.len();
        let s = sel.0.min(len);
        let e = sel.1.min(len);
        let caret = if s <= e { e } else { s };

        if self.mode == Mode::Insert {
            return match key {
                VimKey::Esc => {
                    self.mode = Mode::Normal;
                    self.pending = None;
                    self.set_helix_sel(caret, caret)
                }
                _ => VimAction::PassThrough,
            };
        }

        let (anchor, head) = self.sync_helix_sel((s, e), len);
        let (lo, hi) = (anchor.min(head), anchor.max(head));
        let extending = self.mode == Mode::Select;

        if key == VimKey::Esc {
            self.mode = Mode::Normal;
            self.pending = None;
            return self.set_helix_sel(head, head);
        }
        if key == VimKey::CtrlR {
            self.mode = Mode::Normal;
            self.pending = None;
            self.helix_anchor = None;
            self.helix_head = None;
            return VimAction::Redo;
        }
        let VimKey::Char(ch) = key else {
            return VimAction::Consumed;
        };

        if let Some(PendingKey::G) = self.pending.take() {
            let target = match ch {
                'h' => line_bounds(text, head).0,
                'l' => line_bounds(text, head).1,
                'g' => 0,
                'e' => len,
                _ => return VimAction::Consumed,
            };
            return if extending {
                self.set_helix_sel(anchor, target)
            } else {
                self.set_helix_sel(target, target)
            };
        }

        match ch {
            'g' => {
                self.pending = Some(PendingKey::G);
                VimAction::Consumed
            }
            'v' => {
                if self.mode == Mode::Select {
                    self.mode = Mode::Normal;
                    VimAction::Consumed
                } else {
                    self.mode = Mode::Select;
                    self.set_helix_sel(anchor, head)
                }
            }
            'h' | 'j' | 'k' | 'l' => {
                let next = apply_motion(ch, text, head);
                if extending {
                    self.set_helix_sel(anchor, next)
                } else {
                    self.set_helix_sel(next, next)
                }
            }
            'w' => {
                let next = next_word_start(text, head);
                if extending {
                    self.set_helix_sel(anchor, next)
                } else {
                    self.set_helix_sel(head, next)
                }
            }
            'e' => {
                let next = helix_word_end(text, head);
                if extending {
                    self.set_helix_sel(anchor, next)
                } else {
                    self.set_helix_sel(head, next)
                }
            }
            'b' => {
                let prev = prev_word_start(text, head);
                if extending {
                    self.set_helix_sel(anchor, prev)
                } else {
                    self.set_helix_sel(head, prev)
                }
            }
            'x' => {
                if text.is_empty() {
                    return self.set_helix_sel(0, 0);
                }
                let (ls, le) = line_bounds(text, lo);
                let first_line_end = le + eol_len_at(text, le);
                if lo == ls && hi >= first_line_end && hi > lo {
                    if hi < len {
                        let (_, next_le) = line_bounds(text, hi);
                        let next_end = next_le + eol_len_at(text, next_le);
                        self.set_helix_sel(lo, next_end)
                    } else {
                        self.set_helix_sel(lo, hi)
                    }
                } else {
                    let start = if extending { anchor.min(ls) } else { ls };
                    let end_probe = if hi > lo && hi > 0 && is_newline(text[hi - 1]) { hi - 1 } else { hi.max(ls) };
                    let (_, end_le) = line_bounds(text, end_probe);
                    let end = end_le + eol_len_at(text, end_le);
                    self.set_helix_sel(start, end)
                }
            }
            'd' => {
                let (del_lo, del_hi) = if lo < hi {
                    (lo, hi)
                } else {
                    helix_empty_target(text, lo)
                };
                self.mode = Mode::Normal;
                self.helix_anchor = Some(del_lo);
                self.helix_head = Some(del_lo);
                if del_lo < del_hi {
                    self.yank_buffer = text[del_lo..del_hi].to_vec();
                    self.yank_linewise = false;
                    VimAction::Replace { start: del_lo, end: del_hi, text: Vec::new(), caret: del_lo }
                } else {
                    VimAction::Consumed
                }
            }
            'c' => {
                let (del_lo, del_hi) = if lo < hi {
                    (lo, hi)
                } else {
                    helix_empty_target(text, lo)
                };
                self.mode = Mode::Insert;
                self.helix_anchor = None;
                self.helix_head = None;
                if del_lo < del_hi {
                    self.yank_buffer = text[del_lo..del_hi].to_vec();
                    self.yank_linewise = false;
                    VimAction::Replace { start: del_lo, end: del_hi, text: Vec::new(), caret: del_lo }
                } else {
                    VimAction::SetSel(del_lo, del_lo)
                }
            }
            'y' => {
                let (y_lo, y_hi) = if lo < hi {
                    (lo, hi)
                } else {
                    helix_empty_target(text, lo)
                };
                if y_lo < y_hi {
                    self.yank_buffer = text[y_lo..y_hi].to_vec();
                    self.yank_linewise = false;
                }
                self.mode = Mode::Normal;
                VimAction::Consumed
            }
            'p' => {
                if self.yank_buffer.is_empty() {
                    return VimAction::Consumed;
                }
                let pos = if lo < hi {
                    hi
                } else {
                    let (_, le) = line_bounds(text, lo);
                    if lo < le { lo + 1 } else { lo }
                };
                // Helix pastes select the pasted text (head at its end) so a
                // following d/c/y acts on it; collapsed-caret is Vim's p.
                let paste_end = pos + self.yank_buffer.len();
                self.mode = Mode::Normal;
                self.helix_anchor = Some(pos);
                self.helix_head = Some(paste_end);
                VimAction::Replace {
                    start: pos,
                    end: pos,
                    text: self.yank_buffer.clone(),
                    caret: paste_end,
                }
            }
            'P' => {
                if self.yank_buffer.is_empty() {
                    return VimAction::Consumed;
                }
                let pos = lo;
                // Same Helix rule as p: select the pasted text, head at end.
                let paste_end = pos + self.yank_buffer.len();
                self.mode = Mode::Normal;
                self.helix_anchor = Some(pos);
                self.helix_head = Some(paste_end);
                VimAction::Replace {
                    start: pos,
                    end: pos,
                    text: self.yank_buffer.clone(),
                    caret: paste_end,
                }
            }
            'u' => {
                self.mode = Mode::Normal;
                self.helix_anchor = None;
                self.helix_head = None;
                VimAction::Undo
            }
            'U' => {
                self.mode = Mode::Normal;
                self.helix_anchor = None;
                self.helix_head = None;
                VimAction::Redo
            }
            'i' => {
                self.mode = Mode::Insert;
                self.helix_anchor = None;
                self.helix_head = None;
                VimAction::SetSel(lo, lo)
            }
            'a' => {
                self.mode = Mode::Insert;
                self.helix_anchor = None;
                self.helix_head = None;
                let pos = if lo < hi {
                    hi
                } else {
                    let (_, le) = line_bounds(text, lo);
                    if lo < le { lo + 1 } else { lo }
                };
                VimAction::SetSel(pos, pos)
            }
            'I' => {
                self.mode = Mode::Insert;
                self.helix_anchor = None;
                self.helix_head = None;
                let (ls, le) = line_bounds(text, lo);
                let mut pos = ls;
                while pos < le && is_space(text[pos]) {
                    pos += 1;
                }
                VimAction::SetSel(pos, pos)
            }
            'A' => {
                self.mode = Mode::Insert;
                self.helix_anchor = None;
                self.helix_head = None;
                let probe = if lo < hi && hi > 0 && is_newline(text[hi - 1]) { hi - 1 } else { hi };
                let (_, le) = line_bounds(text, probe);
                VimAction::SetSel(le, le)
            }
            'o' => {
                self.mode = Mode::Insert;
                self.helix_anchor = None;
                self.helix_head = None;
                let probe = if lo < hi && hi > 0 && is_newline(text[hi - 1]) { hi - 1 } else { hi };
                let (_, le) = line_bounds(text, probe);
                let eol = detect_eol(text);
                let new_caret = le + eol.len();
                VimAction::Replace { start: le, end: le, text: eol, caret: new_caret }
            }
            'O' => {
                self.mode = Mode::Insert;
                self.helix_anchor = None;
                self.helix_head = None;
                let (ls, _) = line_bounds(text, lo);
                let eol = detect_eol(text);
                VimAction::Replace { start: ls, end: ls, text: eol, caret: ls }
            }
            '/' => VimAction::OpenFind,
            _ => VimAction::Consumed,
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

/// Empty-selection target for Helix `d`/`c`/`y`: the code unit at `lo`,
/// widened to the whole CRLF pair when `lo` sits on one so a delete or
/// yank can never split a CRLF (mirrors the Vim `x` guard, which refuses
/// to touch an EOL at all). Returns `(lo, hi)` with `hi == lo` at EOF.
fn helix_empty_target(text: &[u16], lo: usize) -> (usize, usize) {
    if lo >= text.len() {
        return (lo, lo);
    }
    let hi = if text[lo] == b'\r' as u16 && text.get(lo + 1) == Some(&(b'\n' as u16)) {
        lo + 2
    } else {
        lo + 1
    };
    (lo, hi)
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

fn helix_word_end(text: &[u16], pos: usize) -> usize {
    let len = text.len();
    if pos >= len {
        return len;
    }
    let mut i = pos;
    while i < len && (is_space(text[i]) || is_newline(text[i])) {
        i += 1;
    }
    if i >= len {
        return len;
    }
    if is_word_char(text[i]) {
        while i < len && is_word_char(text[i]) {
            i += 1;
        }
    } else {
        while i < len && !is_word_char(text[i]) && !is_space(text[i]) && !is_newline(text[i]) {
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

    #[test]
    fn helix_mode_labels_and_select_escape() {
        let mut hx = VimState::with_preset(Preset::Helix);
        let buf = u("hello world");
        assert_eq!(hx.preset(), Preset::Helix);
        assert_eq!(hx.mode(), Mode::Normal);
        assert_eq!(hx.mode_label(), "HELIX NOR");

        // Enter Insert via i and exit via Esc
        assert_eq!(hx.handle_key(VimKey::Char('i'), &buf, (2, 2)), VimAction::SetSel(2, 2));
        assert_eq!(hx.mode(), Mode::Insert);
        assert_eq!(hx.mode_label(), "HELIX INS");
        assert_eq!(hx.handle_key(VimKey::Char('z'), &buf, (2, 2)), VimAction::PassThrough);
        assert_eq!(hx.handle_key(VimKey::Esc, &buf, (5, 5)), VimAction::SetSel(5, 5));
        assert_eq!(hx.mode(), Mode::Normal);

        // Toggle Select mode via v, extend with l, collapse via Esc
        let mut sel = (0, 0);
        let mut tmp = buf.clone();
        let act = hx.handle_key(VimKey::Char('v'), &tmp, sel);
        apply_action(&mut tmp, &mut sel, act);
        assert_eq!(hx.mode(), Mode::Select);
        assert_eq!(hx.mode_label(), "HELIX SEL");

        for _ in 0..3 {
            let act = hx.handle_key(VimKey::Char('l'), &tmp, sel);
            apply_action(&mut tmp, &mut sel, act);
        }
        assert_eq!(sel, (0, 3));

        // Toggling v off returns to Normal while keeping selection
        assert_eq!(hx.handle_key(VimKey::Char('v'), &tmp, sel), VimAction::Consumed);
        assert_eq!(hx.mode(), Mode::Normal);
        assert_eq!(sel, (0, 3));

        // Esc collapses selection
        let act = hx.handle_key(VimKey::Esc, &tmp, sel);
        apply_action(&mut tmp, &mut sel, act);
        assert_eq!(sel, (3, 3));
    }

    #[test]
    fn helix_selection_first_word_motions_and_actions() {
        let mut hx = VimState::with_preset(Preset::Helix);
        let mut buf = u("alpha beta gamma");
        let mut sel = (0, 0);

        // w selects "alpha " then d deletes it directly
        let act = hx.handle_key(VimKey::Char('w'), &buf, sel);
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(sel, (0, 6));
        let act = hx.handle_key(VimKey::Char('d'), &buf, sel);
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(s(&buf), "beta gamma");
        assert_eq!(s(hx.yank_text().0), "alpha ");

        // e selects "beta" then c deletes it and enters INSERT
        let act = hx.handle_key(VimKey::Char('e'), &buf, sel);
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(sel, (0, 4));
        let act = hx.handle_key(VimKey::Char('c'), &buf, sel);
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(hx.mode(), Mode::Insert);
        assert_eq!(s(&buf), " gamma");

        // Return to Normal, go to doc end (ge), b selects "gamma" backward
        let act = hx.handle_key(VimKey::Esc, &buf, sel);
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(hx.handle_key(VimKey::Char('g'), &buf, sel), VimAction::Consumed);
        let act = hx.handle_key(VimKey::Char('e'), &buf, sel);
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(sel, (6, 6));

        let act = hx.handle_key(VimKey::Char('b'), &buf, sel);
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(sel, (1, 6));

        // y yanks "gamma", P pastes before selection, p pastes after selection
        assert_eq!(hx.handle_key(VimKey::Char('y'), &buf, sel), VimAction::Consumed);
        assert_eq!(s(hx.yank_text().0), "gamma");
        let act = hx.handle_key(VimKey::Char('P'), &buf, sel);
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(s(&buf), " gammagamma");
    }

    #[test]
    fn helix_line_select_extend_goto_and_paste_after() {
        let mut hx = VimState::with_preset(Preset::Helix);
        let mut buf = u("first\r\nsecond\r\nthird");
        let mut sel = (2, 2);

        // x selects first line including CRLF; second x extends to include second line
        let act = hx.handle_key(VimKey::Char('x'), &buf, sel);
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(sel, (0, 7));
        assert_eq!(s(&buf[sel.0..sel.1]), "first\r\n");

        let act = hx.handle_key(VimKey::Char('x'), &buf, sel);
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(sel, (0, 15));
        assert_eq!(s(&buf[sel.0..sel.1]), "first\r\nsecond\r\n");

        // y then p pastes immediately after the selection
        assert_eq!(hx.handle_key(VimKey::Char('y'), &buf, sel), VimAction::Consumed);
        let act = hx.handle_key(VimKey::Char('p'), &buf, sel);
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(s(&buf), "first\r\nsecond\r\nfirst\r\nsecond\r\nthird");

        // gg -> doc start, gl -> line end, gh -> line start, ge -> doc end
        assert_eq!(hx.handle_key(VimKey::Char('g'), &buf, sel), VimAction::Consumed);
        let act = hx.handle_key(VimKey::Char('g'), &buf, sel);
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(sel, (0, 0));

        assert_eq!(hx.handle_key(VimKey::Char('g'), &buf, sel), VimAction::Consumed);
        let act = hx.handle_key(VimKey::Char('l'), &buf, sel);
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(sel, (5, 5));

        assert_eq!(hx.handle_key(VimKey::Char('g'), &buf, sel), VimAction::Consumed);
        let act = hx.handle_key(VimKey::Char('h'), &buf, sel);
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(sel, (0, 0));

        // u / U / /
        assert_eq!(hx.handle_key(VimKey::Char('u'), &buf, sel), VimAction::Undo);
        assert_eq!(hx.handle_key(VimKey::Char('U'), &buf, sel), VimAction::Redo);
        assert_eq!(hx.handle_key(VimKey::Char('/'), &buf, sel), VimAction::OpenFind);
    }

    #[test]
    fn helix_select_mode_extends_word_and_goto_and_open_lines() {
        let mut hx = VimState::with_preset(Preset::Helix);
        let mut buf = u("one two three\r\nfour");
        let mut sel = (0, 0);

        // v -> w -> w extends selection across two words
        let act = hx.handle_key(VimKey::Char('v'), &buf, sel);
        apply_action(&mut buf, &mut sel, act);
        let act = hx.handle_key(VimKey::Char('w'), &buf, sel);
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(sel, (0, 4));
        let act = hx.handle_key(VimKey::Char('w'), &buf, sel);
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(sel, (0, 8));

        // d deletes "one two " and returns to Normal
        let act = hx.handle_key(VimKey::Char('d'), &buf, sel);
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(hx.mode(), Mode::Normal);
        assert_eq!(s(&buf), "three\r\nfour");

        // o opens line below current line in Insert mode; O opens above
        let act = hx.handle_key(VimKey::Char('o'), &buf, (0, 0));
        assert_eq!(hx.mode(), Mode::Insert);
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(s(&buf), "three\r\n\r\nfour");
        assert_eq!(sel, (7, 7));

        let act = hx.handle_key(VimKey::Esc, &buf, sel);
        apply_action(&mut buf, &mut sel, act);
        let act = hx.handle_key(VimKey::Char('O'), &buf, (0, 0));
        assert_eq!(hx.mode(), Mode::Insert);
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(s(&buf), "\r\nthree\r\n\r\nfour");
        assert_eq!(sel, (0, 0));
    }

    #[test]
    fn helix_empty_selection_at_crlf_never_splits_the_pair() {
        // Bug #62-1: d/c/y on an empty selection at EOL used to take a single
        // code unit and could split CRLF. They now take the whole pair.
        let mut hx = VimState::with_preset(Preset::Helix);
        let mut buf = u("ab\r\ncd");
        let mut sel = (2, 2); // on the CR of the first CRLF

        let act = hx.handle_key(VimKey::Char('d'), &buf, sel);
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(s(&buf), "abcd");
        assert_eq!(s(hx.yank_text().0), "\r\n");
        assert_eq!(sel, (2, 2));

        // c at EOL deletes the pair and enters Insert.
        let mut hx = VimState::with_preset(Preset::Helix);
        let mut buf = u("ab\r\ncd");
        let mut sel = (2, 2);
        let act = hx.handle_key(VimKey::Char('c'), &buf, sel);
        assert_eq!(hx.mode(), Mode::Insert);
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(s(&buf), "abcd");
        assert_eq!(s(hx.yank_text().0), "\r\n");

        // y at EOL yanks the whole pair and leaves the buffer untouched.
        let mut hx = VimState::with_preset(Preset::Helix);
        let buf = u("ab\r\ncd");
        let act = hx.handle_key(VimKey::Char('y'), &buf, (2, 2));
        assert_eq!(act, VimAction::Consumed);
        assert_eq!(s(hx.yank_text().0), "\r\n");

        // A lone CR (no LF after it) is still deleted as one unit, and a
        // caret on the LF of a CRLF deletes that LF only (never a pair
        // backwards): the invariant is only that d/c/y never leave a
        // dangling CR or LF half behind when starting on the CR.
        let mut hx = VimState::with_preset(Preset::Helix);
        let mut buf = u("ab\rcd");
        let mut sel = (2, 2);
        let act = hx.handle_key(VimKey::Char('d'), &buf, sel);
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(s(&buf), "abcd");
        assert_eq!(s(hx.yank_text().0), "\r");
    }

    #[test]
    fn helix_pending_g_does_not_survive_clear_pending() {
        // Bug #62-2: g <click> g jumped to the document start. The app calls
        // clear_pending() on mouse click and focus change; the pending g
        // must be gone, so the next g only starts a fresh sequence.
        let mut hx = VimState::with_preset(Preset::Helix);
        let buf = u("alpha\r\nbeta");
        let sel = (7, 7);
        assert_eq!(hx.handle_key(VimKey::Char('g'), &buf, sel), VimAction::Consumed);
        hx.clear_pending();
        assert_eq!(hx.handle_key(VimKey::Char('g'), &buf, sel), VimAction::Consumed);
        // ...and a second g straight after still completes gg normally.
        assert_eq!(hx.handle_key(VimKey::Char('g'), &buf, sel), VimAction::SetSel(0, 0));

        // Same for Vim's pending operators (dd would delete the line).
        let mut vim = VimState::default();
        let buf = u("alpha\r\nbeta");
        assert_eq!(vim.handle_key(VimKey::Char('d'), &buf, (0, 0)), VimAction::Consumed);
        vim.clear_pending();
        assert_eq!(vim.handle_key(VimKey::Char('d'), &buf, (0, 0)), VimAction::Consumed);
        assert_eq!(vim.mode(), Mode::Normal);
    }

    #[test]
    fn helix_paste_selects_the_pasted_text() {
        // Bug #62-3: Helix p/P collapsed to a caret. They must select the
        // pasted text (anchor at its start, head at its end) so that a
        // following d acts on it, exactly like a Helix word motion.
        let mut hx = VimState::with_preset(Preset::Helix);
        let mut buf = u("hello world");
        let mut sel = (0, 6); // "hello "
        assert_eq!(hx.handle_key(VimKey::Char('y'), &buf, sel), VimAction::Consumed);

        // P pastes before the selection and selects the pasted copy.
        let act = hx.handle_key(VimKey::Char('P'), &buf, sel);
        assert_eq!(hx.helix_selection(), Some((0, 6)));
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(s(&buf), "hello hello world");
        // The app layer re-applies helix_selection() after the Replace, so
        // the visible selection is the pasted text, not the final caret.
        assert_eq!(hx.helix_selection(), Some((0, 6)));

        // d now deletes exactly the pasted text.
        let act = hx.handle_key(VimKey::Char('d'), &buf, (0, 6));
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(s(&buf), "hello world");

        // p pastes after a collapsed caret and selects the pasted text too.
        // Caret 5 is not at line end, so p inserts at 6 (after the char).
        let act = hx.handle_key(VimKey::Char('p'), &buf, (5, 5));
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(s(&buf), "hello hello world");
        assert_eq!(hx.helix_selection(), Some((6, 12)));
    }

    #[test]
    fn helix_backward_selection_direction_is_preserved_internally() {
        // sync_helix_sel cannot see direction through EM_GETSEL, but a
        // backward selection made by the machine itself (b) must keep its
        // anchor at the far end while extending further back.
        let mut hx = VimState::with_preset(Preset::Helix);
        let mut buf = u("alpha beta gamma");
        let mut sel = (16, 16);
        let act = hx.handle_key(VimKey::Char('b'), &buf, sel);
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(sel, (11, 16)); // "gamma", anchor 16 head 11
        // Non-extending b re-anchors at the old head, so it walks the
        // selection word by word; the invariant is that sync_helix_sel
        // keeps the stored direction while it matches the control range,
        // which the second b exercises from the new (head, prev) pair.
        let act = hx.handle_key(VimKey::Char('b'), &buf, sel);
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(sel, (6, 11));
        assert_eq!(hx.helix_selection(), Some((6, 11)));

        // Extending Select mode (v) keeps the anchor fixed while the head
        // walks backward: enter Select at the doc end, then b extends the
        // selection backward from the same anchor.
        let mut hx = VimState::with_preset(Preset::Helix);
        let mut buf = u("alpha beta gamma");
        let mut sel = (16, 16);
        let act = hx.handle_key(VimKey::Char('v'), &buf, sel);
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(hx.mode(), Mode::Select);
        let act = hx.handle_key(VimKey::Char('b'), &buf, sel);
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(sel, (11, 16)); // anchor 16, head 11
        let act = hx.handle_key(VimKey::Char('b'), &buf, sel);
        apply_action(&mut buf, &mut sel, act);
        assert_eq!(sel, (6, 16)); // head walked to 6, anchor still 16
        assert_eq!(hx.helix_selection(), Some((6, 16)));
    }
}
