//! The vim editing model for a text area, as pure logic over a value and a cursor.
//!
//! Nothing here touches the document or a signal: [`Vim::key`] takes the text, the cursor and one key,
//! and answers with what the caller should do. All offsets are byte offsets on grapheme boundaries,
//! lines are split on `\n`, and the display column that `j` and `k` keep is measured with
//! `unicode-width`.

#[cfg(test)]
mod tests;

use std::ops::Range;

use tuidom::event::{KeyCode, KeyModifiers};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

const MAX_COUNT: usize = 1_000_000;
const MAX_HISTORY: usize = 1000;

/// The mode of a vim-style [`TextArea`](crate::TextArea).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum VimMode {
    /// Keys are commands; printable keys never type.
    #[default]
    Normal,
    /// Keys type, as in a plain text area.
    Insert,
    /// Motions extend a character-wise selection from where the mode began.
    Visual,
    /// Motions extend a selection of whole lines.
    VisualLine,
}

/// One key press as vim sees it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Key {
    pub code: KeyCode,
    pub mods: KeyModifiers,
    /// Whether the Input would edit its value on this key (`KeyEvent::edits_input`).
    pub edits_input: bool,
}

/// What the caller applies after a key or a mode change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Action {
    /// The new value, when it changed.
    pub text: Option<String>,
    pub cursor: usize,
    /// The visual range, `None` outside the visual modes.
    pub selection: Option<Range<usize>>,
    pub mode: VimMode,
    /// What the key yanked, deleted or changed, for the clipboard.
    pub copied: Option<String>,
}

/// How vim took a key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// Not vim's: leave it to the Input and the rest of the handler.
    Pass,
    /// Not bound, but must not reach the Input's default action.
    Swallow,
    Act(Action),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Delete,
    Change,
    Yank,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Motion {
    Left,
    Right,
    Down,
    Up,
    WordForward,
    WordBack,
    WordEnd,
    /// `e` for `cw`: stays put when already on the last character of a word.
    WordEndStop,
    LineStart,
    FirstNonBlank,
    LineEnd,
    Goto {
        last: bool,
    },
    NextLine,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Exclusive,
    Inclusive,
    Linewise,
}

#[derive(Debug, Clone, Copy)]
struct Target {
    to: usize,
    kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sym {
    Ch(char),
    Home,
    Enter,
    Esc,
}

#[derive(Debug, Default)]
struct Register {
    text: String,
    linewise: bool,
}

type Snapshot = (String, usize);

/// The state that outlives one key: pending command parts, the register and the history.
#[derive(Debug, Default)]
pub(crate) struct Vim {
    count: Option<usize>,
    op: Option<Op>,
    op_count: Option<usize>,
    g: bool,
    r: bool,
    anchor: usize,
    /// The display column `j` and `k` hold on to; `usize::MAX` after `$`.
    goal: Option<usize>,
    /// `goal` as it was before the current key, which only `j` and `k` keep.
    carried: Option<usize>,
    register: Register,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// The state when the current insert session began.
    session: Option<Snapshot>,
}

impl Vim {
    /// Takes one key in `mode`.
    pub(crate) fn key(&mut self, mode: VimMode, text: &str, cursor: usize, key: Key) -> Outcome {
        if matches!(key.code, KeyCode::Tab | KeyCode::BackTab) {
            return Outcome::Pass;
        }
        let cursor = sane(text, cursor);
        self.carried = self.goal.take();
        let out = self.dispatch(mode, text, cursor, key);
        if self.goal.is_none() && self.has_pending() {
            self.goal = self.carried;
        }
        out
    }

    /// The caller's mode signal moved from `from` to `to` without a key; brings vim's state along.
    pub(crate) fn enter(
        &mut self,
        from: VimMode,
        to: VimMode,
        text: &str,
        cursor: usize,
    ) -> Option<Action> {
        if from == to {
            return None;
        }
        let cursor = sane(text, cursor);
        self.clear();
        self.goal = None;
        let mut action = if from == VimMode::Insert {
            self.leave_insert(text, cursor)
        } else {
            plain(clamp_normal(text, cursor), VimMode::Normal)
        };
        match to {
            VimMode::Normal => {}
            VimMode::Insert => {
                // An app-written switch to insert leaves the cursor where it was.
                if from != VimMode::Insert {
                    action.cursor = cursor;
                }
                self.session = Some((text.to_owned(), action.cursor));
                action.mode = to;
            }
            VimMode::Visual | VimMode::VisualLine => {
                if !matches!(from, VimMode::Visual | VimMode::VisualLine) {
                    self.anchor = action.cursor;
                }
                action = self.visual_action(text, action.cursor, to);
            }
        }
        Some(action)
    }

    fn dispatch(&mut self, mode: VimMode, text: &str, cursor: usize, key: Key) -> Outcome {
        if mode == VimMode::Insert {
            return if key.code == KeyCode::Esc {
                Outcome::Act(self.leave_insert(text, cursor))
            } else {
                Outcome::Pass
            };
        }
        if key.mods.contains(KeyModifiers::CONTROL) || key.mods.contains(KeyModifiers::ALT) {
            return self.chord(mode, text, cursor, key);
        }
        match mode {
            VimMode::Visual | VimMode::VisualLine => self.visual(mode, text, cursor, key),
            _ => self.normal(text, cursor, key),
        }
    }

    fn chord(&mut self, mode: VimMode, text: &str, cursor: usize, key: Key) -> Outcome {
        if mode == VimMode::Normal
            && key.code == KeyCode::Char('r')
            && key.mods == KeyModifiers::CONTROL
        {
            let (_, count) = self.take();
            return self.redo(text, cursor, count.unwrap_or(1));
        }
        other_key(key)
    }

    fn has_pending(&self) -> bool {
        self.count.is_some() || self.op.is_some() || self.op_count.is_some() || self.g || self.r
    }

    fn clear(&mut self) {
        self.count = None;
        self.op = None;
        self.op_count = None;
        self.g = false;
        self.r = false;
    }

    /// The pending operator and the product of its count and the motion's, clearing both.
    fn take(&mut self) -> (Option<Op>, Option<usize>) {
        let total = match (self.op_count, self.count) {
            (None, None) => None,
            (a, b) => Some(a.unwrap_or(1).saturating_mul(b.unwrap_or(1)).min(MAX_COUNT)),
        };
        let op = self.op;
        self.clear();
        (op, total)
    }

    fn push_digit(&mut self, c: char) -> bool {
        let Some(d) = c.to_digit(10) else {
            return false;
        };
        if d == 0 && self.count.is_none() {
            return false;
        }
        let n = self.count.unwrap_or(0).saturating_mul(10) + d as usize;
        self.count = Some(n.min(MAX_COUNT));
        true
    }

    // ---- normal mode ----

    fn normal(&mut self, text: &str, cursor: usize, key: Key) -> Outcome {
        let Some(sym) = sym(&key) else {
            return other_key(key);
        };
        if self.r {
            return self.replace(text, cursor, sym);
        }
        if self.g {
            self.g = false;
            if sym == Sym::Ch('g') {
                return self.run_motion(Motion::Goto { last: false }, text, cursor);
            }
            self.clear();
            return Outcome::Swallow;
        }
        if sym == Sym::Esc {
            return if self.has_pending() {
                self.clear();
                Outcome::Act(plain(clamp_normal(text, cursor), VimMode::Normal))
            } else {
                Outcome::Pass
            };
        }
        if let Sym::Ch(c) = sym
            && self.push_digit(c)
        {
            return Outcome::Swallow;
        }
        if let Some(m) = motion_for(sym) {
            return self.run_motion(m, text, cursor);
        }
        let Sym::Ch(c) = sym else {
            return Outcome::Swallow;
        };
        match c {
            'g' => {
                self.g = true;
                Outcome::Swallow
            }
            'd' | 'c' | 'y' => self.operator_key(op_for(c), text, cursor),
            _ if self.op.is_some() => {
                self.clear();
                Outcome::Swallow
            }
            'x' => self.run_operator(Op::Delete, Motion::Right, text, cursor),
            'D' => self.run_operator(Op::Delete, Motion::LineEnd, text, cursor),
            'C' => self.run_operator(Op::Change, Motion::LineEnd, text, cursor),
            'i' | 'a' | 'I' | 'A' | 'o' | 'O' => {
                self.clear();
                self.insert_command(c, text, cursor)
            }
            'r' => {
                self.r = true;
                Outcome::Swallow
            }
            'p' | 'P' => {
                let (_, count) = self.take();
                self.paste(text, cursor, count.unwrap_or(1), c == 'p')
            }
            'u' => {
                let (_, count) = self.take();
                self.undo(text, cursor, count.unwrap_or(1))
            }
            'v' | 'V' => {
                self.clear();
                self.anchor = cursor;
                let mode = if c == 'v' {
                    VimMode::Visual
                } else {
                    VimMode::VisualLine
                };
                Outcome::Act(self.visual_action(text, cursor, mode))
            }
            _ => {
                self.clear();
                Outcome::Swallow
            }
        }
    }

    fn operator_key(&mut self, op: Op, text: &str, cursor: usize) -> Outcome {
        if self.op == Some(op) {
            let (_, count) = self.take();
            let n = count.unwrap_or(1);
            let a = line_index(text, cursor);
            let b = (a + n - 1).min(line_starts(text).len() - 1);
            return self.lines_op(op, text, cursor, a, b, cursor);
        }
        if self.op.is_some() {
            self.clear();
            return Outcome::Swallow;
        }
        self.op = Some(op);
        self.op_count = self.count.take();
        Outcome::Swallow
    }

    fn run_operator(&mut self, op: Op, m: Motion, text: &str, cursor: usize) -> Outcome {
        let (_, count) = self.take();
        self.motion_with(Some(op), m, count, text, cursor)
    }

    fn run_motion(&mut self, m: Motion, text: &str, cursor: usize) -> Outcome {
        let (op, count) = self.take();
        // `cw` on a non-blank changes to the end of the word, like `ce`.
        let m = if op == Some(Op::Change) && m == Motion::WordForward && class_at(text, cursor) != 0
        {
            Motion::WordEndStop
        } else {
            m
        };
        self.motion_with(op, m, count, text, cursor)
    }

    fn motion_with(
        &mut self,
        op: Option<Op>,
        m: Motion,
        count: Option<usize>,
        text: &str,
        cursor: usize,
    ) -> Outcome {
        let Some(t) = self.resolve(m, count, text, cursor, op.is_some()) else {
            return Outcome::Swallow;
        };
        match op {
            Some(op) => self.operate(op, text, cursor, t),
            None => Outcome::Act(plain(clamp_normal(text, t.to), VimMode::Normal)),
        }
    }

    fn insert_command(&mut self, c: char, text: &str, cursor: usize) -> Outcome {
        let ls = line_start(text, cursor);
        let le = line_end(text, cursor);
        let mut new = None;
        let at = match c {
            'i' => cursor,
            'a' if cursor < le => next_boundary(text, cursor),
            'a' => cursor,
            'I' => first_nonblank(text, ls),
            'A' => le,
            'o' => {
                new = Some(splice(text, le..le, "\n"));
                le + 1
            }
            _ => {
                new = Some(splice(text, ls..ls, "\n"));
                ls
            }
        };
        let after = new.unwrap_or_else(|| text.to_owned());
        self.apply_insert(text, cursor, after, at, None)
    }

    fn replace(&mut self, text: &str, cursor: usize, sym: Sym) -> Outcome {
        let n = self.count.unwrap_or(1);
        self.clear();
        let Sym::Ch(c) = sym else {
            return if sym == Sym::Esc {
                Outcome::Act(plain(clamp_normal(text, cursor), VimMode::Normal))
            } else {
                Outcome::Swallow
            };
        };
        let le = line_end(text, cursor);
        let mut end = cursor;
        for _ in 0..n {
            if end >= le {
                return Outcome::Swallow;
            }
            end = next_boundary(text, end);
        }
        let replacement = c.to_string().repeat(n);
        let new = splice(text, cursor..end, &replacement);
        let at = cursor + replacement.len() - c.len_utf8();
        self.apply_normal(text, cursor, new, at, None)
    }

    fn paste(&mut self, text: &str, cursor: usize, count: usize, after: bool) -> Outcome {
        if self.register.text.is_empty() {
            return Outcome::Swallow;
        }
        let reg = self.register.text.clone();
        let (new, at) = if self.register.linewise {
            let block = reg.strip_suffix('\n').unwrap_or(&reg);
            let (new, first) = if after {
                let le = line_end(text, cursor);
                let ins = format!("\n{block}").repeat(count);
                (splice(text, le..le, &ins), le + 1)
            } else {
                let ls = line_start(text, cursor);
                let ins = format!("{block}\n").repeat(count);
                (splice(text, ls..ls, &ins), ls)
            };
            let at = first_nonblank(&new, first);
            (new, at)
        } else {
            let at = if after && cursor < line_end(text, cursor) {
                next_boundary(text, cursor)
            } else {
                cursor
            };
            let ins = reg.repeat(count);
            let new = splice(text, at..at, &ins);
            let last = prev_boundary(&new, at + ins.len());
            (new, last)
        };
        self.apply_normal(text, cursor, new, at, None)
    }

    // ---- operators ----

    fn operate(&mut self, op: Op, text: &str, cursor: usize, t: Target) -> Outcome {
        if t.kind == Kind::Linewise {
            let a = line_index(text, cursor.min(t.to));
            let b = line_index(text, cursor.max(t.to));
            return self.lines_op(op, text, cursor, a, b, cursor.min(t.to));
        }
        let start = cursor.min(t.to);
        let mut end = cursor.max(t.to);
        if t.kind == Kind::Inclusive {
            end = inclusive_end(text, end);
        }
        self.range_op(op, text, cursor, start, end)
    }

    /// `op` over the characters `start..end`. An empty range changes nothing, except that `c`
    /// still starts inserting.
    fn range_op(&mut self, op: Op, text: &str, cursor: usize, start: usize, end: usize) -> Outcome {
        let removed = &text[start..end];
        match op {
            Op::Yank | Op::Delete if start == end => {
                Outcome::Act(plain(clamp_normal(text, cursor), VimMode::Normal))
            }
            Op::Yank => {
                let copied = self.store(removed, false);
                self.apply_normal(text, cursor, text.to_owned(), start, Some(copied))
            }
            Op::Delete => {
                let copied = self.store(removed, false);
                let new = splice(text, start..end, "");
                self.apply_normal(text, cursor, new, start, Some(copied))
            }
            Op::Change => {
                let copied = (start < end).then(|| self.store(removed, false));
                let new = splice(text, start..end, "");
                self.apply_insert(text, cursor, new, start, copied)
            }
        }
    }

    /// `op` over whole lines `a..=b`; `yank_cursor` is where a yank leaves the cursor.
    fn lines_op(
        &mut self,
        op: Op,
        text: &str,
        cursor: usize,
        a: usize,
        b: usize,
        yank_cursor: usize,
    ) -> Outcome {
        let starts = line_starts(text);
        let last = starts.len() - 1;
        let first_off = starts[a];
        let last_end = line_end(text, starts[b]);
        let copied = self.store(&format!("{}\n", &text[first_off..last_end]), true);
        match op {
            Op::Yank => self.apply_normal(text, cursor, text.to_owned(), yank_cursor, Some(copied)),
            Op::Change => {
                let new = splice(text, first_off..last_end, "");
                self.apply_insert(text, cursor, new, first_off, Some(copied))
            }
            Op::Delete => {
                let (rs, re, line) = if b == last && a > 0 {
                    (first_off - 1, text.len(), a - 1)
                } else if b < last {
                    (first_off, starts[b + 1], a)
                } else {
                    (0, text.len(), 0)
                };
                let new = splice(text, rs..re, "");
                let at = first_nonblank(&new, line_starts(&new)[line]);
                self.apply_normal(text, cursor, new, at, Some(copied))
            }
        }
    }

    fn store(&mut self, text: &str, linewise: bool) -> String {
        self.register = Register {
            text: text.to_owned(),
            linewise,
        };
        text.to_owned()
    }

    // ---- results, history ----

    fn apply_normal(
        &mut self,
        before: &str,
        before_cursor: usize,
        new: String,
        cursor: usize,
        copied: Option<String>,
    ) -> Outcome {
        let changed = new != before;
        if changed {
            self.push_undo(before.to_owned(), before_cursor);
        }
        let cursor = clamp_normal(&new, cursor);
        Outcome::Act(Action {
            text: changed.then_some(new),
            cursor,
            selection: None,
            mode: VimMode::Normal,
            copied,
        })
    }

    fn apply_insert(
        &mut self,
        before: &str,
        before_cursor: usize,
        new: String,
        cursor: usize,
        copied: Option<String>,
    ) -> Outcome {
        self.session = Some((before.to_owned(), before_cursor));
        let changed = new != before;
        let cursor = sane(&new, cursor);
        Outcome::Act(Action {
            text: changed.then_some(new),
            cursor,
            selection: None,
            mode: VimMode::Insert,
            copied,
        })
    }

    fn push_undo(&mut self, text: String, cursor: usize) {
        self.undo.push((text, cursor));
        if self.undo.len() > MAX_HISTORY {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn leave_insert(&mut self, text: &str, cursor: usize) -> Action {
        if let Some((before, before_cursor)) = self.session.take()
            && before != text
        {
            self.push_undo(before, before_cursor);
        }
        let back = if cursor > line_start(text, cursor) {
            prev_boundary(text, cursor)
        } else {
            cursor
        };
        plain(clamp_normal(text, back), VimMode::Normal)
    }

    fn undo(&mut self, text: &str, cursor: usize, count: usize) -> Outcome {
        self.step_history(text, cursor, count, true)
    }

    fn redo(&mut self, text: &str, cursor: usize, count: usize) -> Outcome {
        self.step_history(text, cursor, count, false)
    }

    fn step_history(&mut self, text: &str, cursor: usize, count: usize, undo: bool) -> Outcome {
        let mut current = (text.to_owned(), cursor);
        let mut moved = false;
        for _ in 0..count {
            let (from, to) = if undo {
                (&mut self.undo, &mut self.redo)
            } else {
                (&mut self.redo, &mut self.undo)
            };
            let Some(state) = from.pop() else {
                break;
            };
            to.push(std::mem::replace(&mut current, state));
            moved = true;
        }
        if !moved {
            return Outcome::Swallow;
        }
        let cursor = clamp_normal(&current.0, current.1);
        Outcome::Act(Action {
            text: Some(current.0),
            cursor,
            selection: None,
            mode: VimMode::Normal,
            copied: None,
        })
    }

    // ---- motions ----

    fn resolve(
        &mut self,
        m: Motion,
        count: Option<usize>,
        text: &str,
        cursor: usize,
        op: bool,
    ) -> Option<Target> {
        let n = count.unwrap_or(1).max(1);
        let ls = line_start(text, cursor);
        let le = line_end(text, cursor);
        let exclusive = |to| {
            Some(Target {
                to,
                kind: Kind::Exclusive,
            })
        };
        match m {
            Motion::Left => {
                let mut p = cursor;
                for _ in 0..n {
                    if p <= ls {
                        break;
                    }
                    p = prev_boundary(text, p);
                }
                exclusive(p)
            }
            Motion::Right => {
                let limit = if op { le } else { snap(text, ls, le, le) };
                let mut p = cursor;
                for _ in 0..n {
                    if p >= limit {
                        break;
                    }
                    p = next_boundary(text, p);
                }
                exclusive(p.min(limit))
            }
            Motion::Down | Motion::Up => {
                let col = self
                    .carried
                    .unwrap_or_else(|| display_col(text, ls, cursor));
                let to = vertical(text, cursor, n, m == Motion::Down, col)?;
                self.goal = Some(col);
                Some(Target {
                    to,
                    kind: Kind::Linewise,
                })
            }
            Motion::WordForward => exclusive(word_forward(text, cursor, n, op)),
            Motion::WordBack => exclusive(word_back(text, cursor, n)),
            Motion::WordEnd | Motion::WordEndStop => {
                let to = word_end(text, cursor, n, m == Motion::WordEndStop);
                Some(Target {
                    to,
                    kind: Kind::Inclusive,
                })
            }
            Motion::LineStart => exclusive(ls),
            Motion::FirstNonBlank => exclusive(first_nonblank(text, ls)),
            Motion::LineEnd => {
                let starts = line_starts(text);
                let li = line_index(text, cursor);
                if n > 1 && li + 1 >= starts.len() {
                    return None;
                }
                let tls = starts[(li + n - 1).min(starts.len() - 1)];
                let tle = line_end(text, tls);
                self.goal = Some(usize::MAX);
                Some(Target {
                    to: snap(text, tls, tle, tle),
                    kind: Kind::Inclusive,
                })
            }
            Motion::Goto { last } => {
                let starts = line_starts(text);
                let line = match count {
                    Some(c) => (c - 1).min(starts.len() - 1),
                    None if last => starts.len() - 1,
                    None => 0,
                };
                Some(Target {
                    to: first_nonblank(text, starts[line]),
                    kind: Kind::Linewise,
                })
            }
            Motion::NextLine => {
                let starts = line_starts(text);
                let li = line_index(text, cursor);
                if li + 1 >= starts.len() {
                    return None;
                }
                let line = (li + n).min(starts.len() - 1);
                Some(Target {
                    to: first_nonblank(text, starts[line]),
                    kind: Kind::Linewise,
                })
            }
        }
    }

    // ---- visual modes ----

    fn visual(&mut self, mode: VimMode, text: &str, cursor: usize, key: Key) -> Outcome {
        let Some(sym) = sym(&key) else {
            return other_key(key);
        };
        if self.g {
            self.g = false;
            if sym == Sym::Ch('g') {
                return self.visual_motion(mode, Motion::Goto { last: false }, text, cursor);
            }
            self.clear();
            return Outcome::Swallow;
        }
        if let Sym::Ch(c) = sym
            && self.push_digit(c)
        {
            return Outcome::Swallow;
        }
        if let Some(m) = motion_for(sym) {
            return self.visual_motion(mode, m, text, cursor);
        }
        if sym == Sym::Ch('g') {
            self.g = true;
            return Outcome::Swallow;
        }
        self.clear();
        let leave = |at: usize| Outcome::Act(plain(clamp_normal(text, at), VimMode::Normal));
        match sym {
            Sym::Esc => leave(cursor),
            Sym::Ch('v') if mode == VimMode::Visual => leave(cursor),
            Sym::Ch('V') if mode == VimMode::VisualLine => leave(cursor),
            Sym::Ch(c @ ('v' | 'V')) => {
                let to = if c == 'v' {
                    VimMode::Visual
                } else {
                    VimMode::VisualLine
                };
                Outcome::Act(self.visual_action(text, cursor, to))
            }
            Sym::Ch('d' | 'x') => self.visual_op(Op::Delete, mode, text, cursor),
            Sym::Ch('y') => self.visual_op(Op::Yank, mode, text, cursor),
            Sym::Ch('c') => self.visual_op(Op::Change, mode, text, cursor),
            _ => Outcome::Swallow,
        }
    }

    fn visual_motion(&mut self, mode: VimMode, m: Motion, text: &str, cursor: usize) -> Outcome {
        let (_, count) = self.take();
        let Some(t) = self.resolve(m, count, text, cursor, false) else {
            return Outcome::Swallow;
        };
        let at = clamp_normal(text, t.to);
        Outcome::Act(self.visual_action(text, at, mode))
    }

    fn visual_action(&self, text: &str, cursor: usize, mode: VimMode) -> Action {
        Action {
            text: None,
            cursor,
            selection: Some(visual_range(text, self.anchor, cursor, mode)),
            mode,
            copied: None,
        }
    }

    fn visual_op(&mut self, op: Op, mode: VimMode, text: &str, cursor: usize) -> Outcome {
        let anchor = sane(text, self.anchor);
        let first = anchor.min(cursor);
        if mode == VimMode::VisualLine {
            let a = line_index(text, first);
            let b = line_index(text, anchor.max(cursor));
            return self.lines_op(op, text, cursor, a, b, first);
        }
        let range = visual_range(text, anchor, cursor, mode);
        self.range_op(op, text, cursor, range.start, range.end)
    }
}

fn plain(cursor: usize, mode: VimMode) -> Action {
    Action {
        text: None,
        cursor,
        selection: None,
        mode,
        copied: None,
    }
}

/// A key vim has no binding for: swallowed if it would edit, otherwise left alone.
fn other_key(key: Key) -> Outcome {
    if key.edits_input {
        Outcome::Swallow
    } else {
        Outcome::Pass
    }
}

fn sym(key: &Key) -> Option<Sym> {
    let printable = key.mods.is_empty() || key.mods == KeyModifiers::SHIFT;
    Some(match key.code {
        KeyCode::Esc => Sym::Esc,
        KeyCode::Char(c) if printable => Sym::Ch(c),
        KeyCode::Enter => Sym::Enter,
        KeyCode::Home => Sym::Home,
        KeyCode::Left | KeyCode::Backspace => Sym::Ch('h'),
        KeyCode::Right => Sym::Ch('l'),
        KeyCode::Up => Sym::Ch('k'),
        KeyCode::Down => Sym::Ch('j'),
        KeyCode::End => Sym::Ch('$'),
        KeyCode::Delete => Sym::Ch('x'),
        _ => return None,
    })
}

fn motion_for(sym: Sym) -> Option<Motion> {
    Some(match sym {
        Sym::Ch('h') => Motion::Left,
        Sym::Ch('l') => Motion::Right,
        Sym::Ch('j') => Motion::Down,
        Sym::Ch('k') => Motion::Up,
        Sym::Ch('w') => Motion::WordForward,
        Sym::Ch('b') => Motion::WordBack,
        Sym::Ch('e') => Motion::WordEnd,
        Sym::Ch('0') | Sym::Home => Motion::LineStart,
        Sym::Ch('^') => Motion::FirstNonBlank,
        Sym::Ch('$') => Motion::LineEnd,
        Sym::Ch('G') => Motion::Goto { last: true },
        Sym::Ch('+') | Sym::Enter => Motion::NextLine,
        _ => return None,
    })
}

fn op_for(c: char) -> Op {
    match c {
        'd' => Op::Delete,
        'c' => Op::Change,
        _ => Op::Yank,
    }
}

// ---- text helpers ----

fn splice(text: &str, range: Range<usize>, with: &str) -> String {
    let mut out = String::with_capacity(text.len() + with.len());
    out.push_str(&text[..range.start]);
    out.push_str(with);
    out.push_str(&text[range.end..]);
    out
}

/// `off` limited to the text and moved back onto a character boundary.
fn sane(text: &str, off: usize) -> usize {
    let mut o = off.min(text.len());
    while !text.is_char_boundary(o) {
        o -= 1;
    }
    o
}

fn line_start(text: &str, off: usize) -> usize {
    text[..off].rfind('\n').map_or(0, |i| i + 1)
}

fn line_end(text: &str, off: usize) -> usize {
    text[off..].find('\n').map_or(text.len(), |i| off + i)
}

fn line_starts(text: &str) -> Vec<usize> {
    let mut starts = vec![0];
    starts.extend(text.match_indices('\n').map(|(i, _)| i + 1));
    starts
}

fn line_index(text: &str, off: usize) -> usize {
    text[..off].matches('\n').count()
}

fn next_boundary(text: &str, off: usize) -> usize {
    text[off..]
        .graphemes(true)
        .next()
        .map_or(off, |g| off + g.len())
}

fn prev_boundary(text: &str, off: usize) -> usize {
    text[..off]
        .graphemes(true)
        .next_back()
        .map_or(off, |g| off - g.len())
}

/// The start of the grapheme of line `ls..le` holding `off`; the last one when `off` is past them.
fn snap(text: &str, ls: usize, le: usize, off: usize) -> usize {
    let mut best = ls;
    for (i, _) in text[ls..le].grapheme_indices(true) {
        if ls + i > off {
            break;
        }
        best = ls + i;
    }
    best
}

/// The cursor vim leaves in normal mode: on a character, never on the line break or past the end
/// unless the line is empty.
fn clamp_normal(text: &str, off: usize) -> usize {
    let o = sane(text, off);
    let ls = line_start(text, o);
    snap(text, ls, line_end(text, o), o)
}

fn first_nonblank(text: &str, ls: usize) -> usize {
    let le = line_end(text, ls);
    ls + text[ls..le]
        .find(|c| c != ' ' && c != '\t')
        .unwrap_or(le - ls)
}

fn display_col(text: &str, ls: usize, off: usize) -> usize {
    text[ls..off].width()
}

/// The end of the character at `off` for an inclusive motion; a line break is not included.
fn inclusive_end(text: &str, off: usize) -> usize {
    if text[off..].starts_with('\n') {
        off
    } else {
        next_boundary(text, off)
    }
}

/// Word class: 0 blank (a line break too), 1 keyword, 2 other.
fn class_at(text: &str, off: usize) -> u8 {
    match text[off..].chars().next() {
        None | Some('\n') => 0,
        Some(c) if c.is_whitespace() => 0,
        Some(c) if c.is_alphanumeric() || c == '_' => 1,
        Some(_) => 2,
    }
}

fn empty_line_at(text: &str, off: usize) -> bool {
    text[off..].starts_with('\n') && (off == 0 || text[..off].ends_with('\n'))
}

/// Where `count` `w` motions from `start` end. For an operator, the last one stops at the end of
/// its line instead of taking the line break.
fn word_forward(text: &str, start: usize, count: usize, op: bool) -> usize {
    let len = text.len();
    let mut p = start;
    for i in 0..count {
        if p >= len {
            break;
        }
        let last = op && i + 1 == count;
        if last && text[p..].starts_with('\n') {
            return p;
        }
        let class = class_at(text, p);
        p = next_boundary(text, p);
        if class != 0 {
            while p < len && class_at(text, p) == class {
                p = next_boundary(text, p);
            }
        }
        while p < len {
            if last && text[p..].starts_with('\n') {
                return p;
            }
            if class_at(text, p) != 0 || empty_line_at(text, p) {
                break;
            }
            p = next_boundary(text, p);
        }
    }
    p
}

fn word_back(text: &str, start: usize, count: usize) -> usize {
    let mut p = start;
    for _ in 0..count {
        if p == 0 {
            break;
        }
        p = prev_boundary(text, p);
        while p > 0 && class_at(text, p) == 0 && !empty_line_at(text, p) {
            p = prev_boundary(text, p);
        }
        let class = class_at(text, p);
        if class != 0 {
            while p > 0 {
                let q = prev_boundary(text, p);
                if class_at(text, q) != class {
                    break;
                }
                p = q;
            }
        }
    }
    p
}

/// Where `count` `e` motions from `start` end. With `stop`, the first one stays put when already
/// on the last character of a word.
fn word_end(text: &str, start: usize, count: usize, mut stop: bool) -> usize {
    let len = text.len();
    let mut p = start;
    for _ in 0..count {
        if p >= len {
            break;
        }
        let class = class_at(text, p);
        let next = next_boundary(text, p);
        if stop && class != 0 && (next >= len || class_at(text, next) != class) {
            stop = false;
            continue;
        }
        stop = false;
        p = next;
        while p < len && class_at(text, p) == 0 {
            p = next_boundary(text, p);
        }
        if p >= len {
            return len;
        }
        let class = class_at(text, p);
        loop {
            let q = next_boundary(text, p);
            if q < len && class_at(text, q) == class {
                p = q;
            } else {
                break;
            }
        }
    }
    p
}

/// The offset `n` logical lines down or up from `cursor`, at display column `col` or the line's end.
fn vertical(text: &str, cursor: usize, n: usize, down: bool, col: usize) -> Option<usize> {
    let starts = line_starts(text);
    let li = line_index(text, cursor);
    let target = if down {
        if li + 1 >= starts.len() {
            return None;
        }
        (li + n).min(starts.len() - 1)
    } else {
        if li == 0 {
            return None;
        }
        li.saturating_sub(n)
    };
    let ls = starts[target];
    let le = line_end(text, ls);
    let mut acc = 0;
    let mut at = ls;
    for (i, g) in text[ls..le].grapheme_indices(true) {
        let w = g.width();
        if acc + w > col {
            return Some(ls + i);
        }
        acc += w;
        at = ls + i;
    }
    Some(at)
}

fn visual_range(text: &str, anchor: usize, cursor: usize, mode: VimMode) -> Range<usize> {
    let lo = anchor.min(cursor);
    let hi = anchor.max(cursor);
    if mode == VimMode::VisualLine {
        let end = line_end(text, hi);
        return line_start(text, lo)..(end + 1).min(text.len());
    }
    let end = if text[hi..].starts_with('\n') {
        hi + 1
    } else {
        next_boundary(text, hi)
    };
    lo..end
}
