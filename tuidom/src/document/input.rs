use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::document::Document;
use crate::document::selection::{display_to_value_offset, value_to_display_offset};
use crate::error::{Result, TuidomError};
use crate::event::{InputEvent, KeyCode, KeyModifiers};
use crate::id::NodeId;
use crate::node::{InputState, NodeKind, ScrollOffset, input_display_content};
use crate::text::{Row, VisualLine, input_lines, row_at, rows};

impl Document {
    /// Return an input node's stored value.
    ///
    /// # Errors
    ///
    /// Returns an error if `node` does not exist or is not an input node.
    pub fn input_value(&self, node: NodeId) -> Result<String> {
        let data = self
            .inner
            .nodes
            .get(&node)
            .ok_or(TuidomError::NodeNotFound { id: node })?;
        let state = input_state(&data.kind, node)?;
        Ok(state.content.clone())
    }

    /// Replace an input node's stored value.
    ///
    /// The cursor moves to the end of the new value and any selection is dropped, as a browser
    /// does when a script sets an input's value.
    ///
    /// # Errors
    ///
    /// Returns an error if `node` does not exist or is not an input node.
    pub fn set_input_value(&self, node: NodeId, value: impl Into<String>) -> Result<()> {
        {
            let mut data = self
                .inner
                .nodes
                .get_mut(&node)
                .ok_or(TuidomError::NodeNotFound { id: node })?;
            let state = input_state_mut(&mut data.kind, node)?;
            state.content = value.into();
            state.cursor = state.content.len();
            state.selection = None;
            normalize_input_state(state);
        }
        self.refresh_input_node(node)
    }

    /// Return an input node's cursor byte offset.
    ///
    /// # Errors
    ///
    /// Returns an error if `node` does not exist or is not an input node.
    pub fn input_cursor(&self, node: NodeId) -> Result<usize> {
        let data = self
            .inner
            .nodes
            .get(&node)
            .ok_or(TuidomError::NodeNotFound { id: node })?;
        let state = input_state(&data.kind, node)?;
        Ok(state.cursor)
    }

    /// Set an input node's cursor byte offset.
    ///
    /// The stored cursor is clamped to the nearest previous grapheme boundary
    /// within the input value. Setting the cursor clears any active selection.
    ///
    /// # Errors
    ///
    /// Returns an error if `node` does not exist or is not an input node.
    pub fn set_input_cursor(&self, node: NodeId, cursor: usize) -> Result<()> {
        self.place_input_cursor(node, cursor, false)
    }

    /// As [`Self::set_input_cursor`], drawing a cursor where a wrapped row ends at the end of
    /// that row with `at_row_end`, as a click past the row's last glyph asks for.
    pub(crate) fn place_input_cursor(
        &self,
        node: NodeId,
        cursor: usize,
        at_row_end: bool,
    ) -> Result<()> {
        {
            let mut data = self
                .inner
                .nodes
                .get_mut(&node)
                .ok_or(TuidomError::NodeNotFound { id: node })?;
            let state = input_state_mut(&mut data.kind, node)?;
            state.cursor = clamp_to_grapheme_boundary(&state.content, cursor);
            state.selection = None;
            state.selection_anchor = None;
            state.goal_column = None;
            state.cursor_at_row_end = at_row_end;
        }
        self.refresh_input_node(node)
    }

    /// Return an input node's selected byte range, if any.
    ///
    /// # Errors
    ///
    /// Returns an error if `node` does not exist or is not an input node.
    pub fn input_selection(&self, node: NodeId) -> Result<Option<Range<usize>>> {
        let data = self
            .inner
            .nodes
            .get(&node)
            .ok_or(TuidomError::NodeNotFound { id: node })?;
        let state = input_state(&data.kind, node)?;
        Ok(state.selection.clone())
    }

    /// Set an input node's selected byte range.
    ///
    /// Range endpoints are clamped to grapheme boundaries and reordered if the
    /// range is reversed. Collapsed ranges clear the selection.
    ///
    /// # Errors
    ///
    /// Returns an error if `node` does not exist or is not an input node.
    pub fn set_input_selection(&self, node: NodeId, selection: Range<usize>) -> Result<()> {
        {
            let mut data = self
                .inner
                .nodes
                .get_mut(&node)
                .ok_or(TuidomError::NodeNotFound { id: node })?;
            let state = input_state_mut(&mut data.kind, node)?;
            state.selection = normalize_selection(&state.content, selection);
            // Anchored at the start, since a programmatic range says nothing about which
            // end a user was moving and the cursor was not touched.
            state.selection_anchor = state.selection.as_ref().map(|range| range.start);
        }
        self.refresh_input_node(node)
    }

    /// Clear an input node's selection.
    ///
    /// # Errors
    ///
    /// Returns an error if `node` does not exist or is not an input node.
    pub fn clear_input_selection(&self, node: NodeId) -> Result<()> {
        {
            let mut data = self
                .inner
                .nodes
                .get_mut(&node)
                .ok_or(TuidomError::NodeNotFound { id: node })?;
            let state = input_state_mut(&mut data.kind, node)?;
            state.selection = None;
            state.selection_anchor = None;
        }
        self.refresh_input_node(node)
    }

    /// Return whether an input accepts newlines.
    ///
    /// # Errors
    ///
    /// Returns an error if `node` does not exist or is not an input node.
    pub fn input_multiline(&self, node: NodeId) -> Result<bool> {
        let data = self
            .inner
            .nodes
            .get(&node)
            .ok_or(TuidomError::NodeNotFound { id: node })?;
        let state = input_state(&data.kind, node)?;
        Ok(state.multiline)
    }

    /// Set whether an input accepts newlines.
    ///
    /// # Errors
    ///
    /// Returns an error if `node` does not exist or is not an input node.
    pub fn set_input_multiline(&self, node: NodeId, multiline: bool) -> Result<()> {
        {
            let mut data = self
                .inner
                .nodes
                .get_mut(&node)
                .ok_or(TuidomError::NodeNotFound { id: node })?;
            let state = input_state_mut(&mut data.kind, node)?;
            state.multiline = multiline;
        }
        self.refresh_input_node(node)
    }

    /// Return an input's display mask character.
    ///
    /// # Errors
    ///
    /// Returns an error if `node` does not exist or is not an input node.
    pub fn input_mask(&self, node: NodeId) -> Result<Option<char>> {
        let data = self
            .inner
            .nodes
            .get(&node)
            .ok_or(TuidomError::NodeNotFound { id: node })?;
        let state = input_state(&data.kind, node)?;
        Ok(state.mask)
    }

    /// Set an input's display mask character.
    ///
    /// This does not change the stored input value.
    ///
    /// # Errors
    ///
    /// Returns an error if `node` does not exist or is not an input node.
    pub fn set_input_mask(&self, node: NodeId, mask: Option<char>) -> Result<()> {
        {
            let mut data = self
                .inner
                .nodes
                .get_mut(&node)
                .ok_or(TuidomError::NodeNotFound { id: node })?;
            let state = input_state_mut(&mut data.kind, node)?;
            state.mask = mask;
        }
        self.refresh_input_node(node)
    }

    /// Drive an input's selection from a mouse drag between two value offsets.
    ///
    /// The endpoints are terminal-inclusive like document selection: the later one
    /// extends past the glyph under it, unless that glyph is a line break. The cursor
    /// follows the drag's focus end.
    pub(crate) fn drive_input_drag(
        &self,
        node: NodeId,
        anchor: usize,
        focus: usize,
        at_row_end: bool,
    ) -> Result<()> {
        {
            let mut data = self
                .inner
                .nodes
                .get_mut(&node)
                .ok_or(TuidomError::NodeNotFound { id: node })?;
            let state = input_state_mut(&mut data.kind, node)?;
            let low = anchor.min(focus).min(state.content.len());
            let high = anchor.max(focus).min(state.content.len());
            // A pointer past the end of a wrapped row is on no glyph, like one past a line's
            // end, so the first glyph of the next row is not taken.
            let past_row_end = at_row_end && high == focus;
            let high = match state
                .content
                .get(high..)
                .and_then(|s| s.graphemes(true).next())
            {
                Some(grapheme) if grapheme != "\n" && !past_row_end => high + grapheme.len(),
                _ => high,
            };
            state.selection = normalize_selection(&state.content, low..high);
            state.cursor = clamp_to_grapheme_boundary(&state.content, focus);
            // The drag's own anchor, recorded before the terminal-inclusive extension
            // above obscures it — this is the offset a later shift+arrow must grow from,
            // and the reason the anchor is stored rather than inferred.
            state.selection_anchor = Some(clamp_to_grapheme_boundary(&state.content, anchor));
            state.goal_column = None;
            state.cursor_at_row_end = at_row_end;
        }
        self.refresh_input_node(node)
    }

    pub(crate) fn apply_input_default_action(
        &self,
        code: KeyCode,
        modifiers: KeyModifiers,
    ) -> bool {
        let Some(node) = self.focused() else {
            return false;
        };

        match self.apply_input_default_action_to(node, code, modifiers) {
            Ok(handled) => handled,
            Err(err) => {
                tracing::error!("input default action failed: {err}");
                false
            }
        }
    }

    /// Whether the focused input would claim this key, judged on a copy of its state.
    pub(crate) fn input_takes_key(&self, code: KeyCode, modifiers: KeyModifiers) -> bool {
        let Some(node) = self.focused() else {
            return false;
        };
        let page_rows = self.page_rows_for_key(node, code, modifiers);
        let wrap = self.input_wrap_width(node);
        let Some(mut state) = self
            .inner
            .nodes
            .get(&node)
            .and_then(|data| input_state(&data.kind, node).ok().cloned())
        else {
            return false;
        };
        edit_input(&mut state, code, modifiers, page_rows, wrap).handled
    }

    fn apply_input_default_action_to(
        &self,
        node: NodeId,
        code: KeyCode,
        modifiers: KeyModifiers,
    ) -> Result<bool> {
        let page_rows = self.page_rows_for_key(node, code, modifiers);
        let wrap = self.input_wrap_width(node);

        let (handled, value) = {
            let Some(mut data) = self.inner.nodes.get_mut(&node) else {
                return Ok(false);
            };
            let Ok(state) = input_state_mut(&mut data.kind, node) else {
                return Ok(false);
            };
            let edit = edit_input(state, code, modifiers, page_rows, wrap);

            // Cloned inside the borrow, dispatched outside it: a handler is downstream
            // code and may touch this very node, which would deadlock against the guard.
            (
                edit.handled,
                edit.value_changed.then(|| state.content.clone()),
            )
        };

        if handled {
            self.end_cursor_blink();
            self.update_input_scroll(node)?;
            if value.is_some() {
                self.register_layout_node(node)?;
            }
            self.request_frame();
        }

        if let Some(value) = value {
            self.dispatch_input_to(node, &mut InputEvent::new(value));
        }

        Ok(handled)
    }

    /// Page motion sizes itself on the visible box, so it needs layout and a resolved style.
    /// Both are read here, before any node borrow: resolving a style takes locks of its own,
    /// and doing that under a `get_mut` guard is the deadlock this repo's rule exists for.
    fn page_rows_for_key(
        &self,
        node: NodeId,
        code: KeyCode,
        modifiers: KeyModifiers,
    ) -> Option<usize> {
        matches!(
            motion_for_key(code, modifiers),
            Some(Motion::PageUp | Motion::PageDown)
        )
        .then(|| self.input_page_rows(node))
        .flatten()
    }

    /// How many content rows one page motion covers in an input, per the last layout.
    ///
    /// One row of overlap is kept, so a page leaves a shared line to read against rather
    /// than replacing the whole view. Returns `None` before the input has been laid out,
    /// which makes page motion a no-op rather than a guess.
    fn input_page_rows(&self, node: NodeId) -> Option<usize> {
        let layout = self.get_node(node).and_then(|view| view.layout)?;
        let content = layout.rect.content_rect(&self.resolved_style(node).ok()?);
        Some(usize::from(content.height.saturating_sub(1)).max(1))
    }

    /// The width an input's lines wrap at, per the last layout, or `None` when its style does
    /// not wrap or it has not been laid out. Read before any node borrow, as page rows are.
    pub(crate) fn input_wrap_width(&self, node: NodeId) -> Option<u16> {
        let layout = self.get_node(node).and_then(|view| view.layout)?;
        let resolved = self.resolved_style(node).ok()?;
        resolved.wrap_width(layout.rect.content_rect(&resolved).width)
    }

    fn refresh_input_node(&self, node: NodeId) -> Result<()> {
        self.update_input_scroll(node)?;
        self.register_layout_node(node)?;
        self.request_frame();
        Ok(())
    }

    fn update_input_scroll(&self, node: NodeId) -> Result<()> {
        if self.focused() != Some(node) {
            return Ok(());
        }
        let Some(layout) = self.get_node(node).and_then(|view| view.layout) else {
            return Ok(());
        };
        // Scroll against the rect the glyphs are actually written into, so a padded input
        // does not believe it has more room than it paints.
        let resolved = self.resolved_style(node)?;
        let content = layout.rect.content_rect(&resolved);
        if content.width == 0 || content.height == 0 {
            return Ok(());
        }
        let wrap = resolved.wrap_width(content.width);

        let current = self.scroll_offset(node);
        let target = {
            let data = self
                .inner
                .nodes
                .get(&node)
                .ok_or(TuidomError::NodeNotFound { id: node })?;
            let state = input_state(&data.kind, node)?;
            cursor_scroll(state, current, content.width, content.height, wrap)
        };
        // Not clamped to the last layout's range: an edit can grow the content before the
        // next layout publishes it, and the new row has to come into view now.
        self.store_scroll_offset(node, target, &resolved);
        Ok(())
    }
}

/// A cursor movement an input binding asks for, independent of the key that asked.
///
/// Separating the request from the key is what keeps the binding table from having to
/// spell out every motion twice once shift-extension arrives — the motion is the same
/// either way, only what happens to the selection differs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Motion {
    /// One grapheme back.
    Left,
    /// One grapheme forward.
    Right,
    /// Start of the current line, or of its row when it wraps.
    LineStart,
    /// End of the current line, or of its row when it wraps.
    LineEnd,
    /// One display row up, holding the goal column. Multiline only.
    LineUp,
    /// One display row down, holding the goal column. Multiline only.
    LineDown,
    /// A visible page up, holding the goal column. Multiline only.
    PageUp,
    /// A visible page down, holding the goal column. Multiline only.
    PageDown,
    /// Start of the whole value.
    ValueStart,
    /// End of the whole value.
    ValueEnd,
    /// Start of the previous word.
    WordLeft,
    /// Start of the next word.
    WordRight,
}

impl Motion {
    /// Whether this motion moves between display rows, and so maintains the goal column.
    fn is_vertical(self) -> bool {
        matches!(
            self,
            Motion::LineUp | Motion::LineDown | Motion::PageUp | Motion::PageDown
        )
    }
}

/// The motion a key press asks an input for, if any.
///
/// Shift is masked off rather than matched: a terminal reports a capital as its uppercase
/// char plus shift, and until shift means "extend the selection" it must not change which
/// motion a key names. Control chords are matched exactly, so ctrl+up stays unbound and
/// reaches focus navigation instead of silently acting like a plain up.
fn motion_for_key(code: KeyCode, modifiers: KeyModifiers) -> Option<Motion> {
    let control = modifiers.contains(KeyModifiers::CONTROL);
    if modifiers.contains(KeyModifiers::ALT) {
        return None;
    }

    match (code, control) {
        (KeyCode::Left, false) => Some(Motion::Left),
        (KeyCode::Right, false) => Some(Motion::Right),
        (KeyCode::Home, false) => Some(Motion::LineStart),
        (KeyCode::End, false) => Some(Motion::LineEnd),
        (KeyCode::Up, false) => Some(Motion::LineUp),
        (KeyCode::Down, false) => Some(Motion::LineDown),
        (KeyCode::PageUp, false) => Some(Motion::PageUp),
        (KeyCode::PageDown, false) => Some(Motion::PageDown),
        (KeyCode::Left, true) => Some(Motion::WordLeft),
        (KeyCode::Right, true) => Some(Motion::WordRight),
        (KeyCode::Home, true) => Some(Motion::ValueStart),
        (KeyCode::End, true) => Some(Motion::ValueEnd),
        _ => None,
    }
}

/// Move an input's cursor, reporting whether the motion applied.
///
/// An unapplied motion is not handled, so the key falls through to the document's own
/// default actions — which is how a single-line input lets up and down reach focus
/// navigation instead of eating them.
///
/// With `extend`, the motion drags the selection's free end and leaves its anchor where
/// it is; without, it collapses the selection and forgets the anchor entirely.
fn apply_motion(
    state: &mut InputState,
    motion: Motion,
    extend: bool,
    page_rows: Option<usize>,
    wrap: Option<u16>,
) -> bool {
    // A collapsed motion out of a selection lands on the selection's edge rather than
    // moving from the cursor, matching how every editor leaves a selection.
    if !extend
        && !motion.is_vertical()
        && let Some(selection) = state.selection.clone()
    {
        let edge = match motion {
            Motion::Left => Some(selection.start),
            Motion::Right => Some(selection.end),
            _ => None,
        };
        if let Some(edge) = edge {
            state.selection = None;
            state.selection_anchor = None;
            state.goal_column = None;
            state.cursor = edge;
            state.cursor_at_row_end = false;
            return true;
        }
    }

    // Read before the move: with no anchor yet, the cursor the motion is leaving *is* the
    // fixed end, which is what makes shift+Left from a bare cursor select leftward.
    let anchor = state.selection_anchor.unwrap_or(state.cursor);

    let Some((target, at_row_end)) = motion_target(state, motion, page_rows, wrap) else {
        return false;
    };

    if extend {
        // A collapsed range clears the highlight but keeps the anchor, so shifting back
        // past the starting point grows the other way instead of starting over.
        state.selection = normalize_selection(&state.content, anchor..target);
        state.selection_anchor = Some(anchor);
    } else {
        state.selection = None;
        state.selection_anchor = None;
    }
    state.cursor = target;
    state.cursor_at_row_end = at_row_end;
    if !motion.is_vertical() {
        state.goal_column = None;
    }
    true
}

/// Select the whole value, anchored at its start so shift-extension shrinks from the end.
fn select_all(state: &mut InputState) {
    state.selection = normalize_selection(&state.content, 0..state.content.len());
    state.selection_anchor = state.selection.is_some().then_some(0);
    state.cursor = state.content.len();
    state.goal_column = None;
    state.cursor_at_row_end = false;
}

/// The byte offset a motion lands on, and whether it lands there at the end of a wrapped row,
/// or `None` when it does not apply.
///
/// Vertical motions update the goal column as a side effect, since the column a run of
/// them holds is established by the first one and has to outlive it.
fn motion_target(
    state: &mut InputState,
    motion: Motion,
    page_rows: Option<usize>,
    wrap: Option<u16>,
) -> Option<(usize, bool)> {
    // A motion that has run out of room lands where it is rather than declining, so the
    // key stays handled and an arrow at the end of the value cannot fall through to focus
    // navigation. Declining is reserved for motions that do not apply at all.
    //
    // An unmeasured input pages by a single row: the same degradation an editor makes
    // before it knows its own height, and better than leaving the key unhandled.
    let rows = page_rows
        .and_then(|rows| i64::try_from(rows).ok())
        .unwrap_or(1);

    let wrap = wrap.filter(|_| state.multiline);
    let target = match motion {
        Motion::Left => previous_grapheme_boundary(&state.content, state.cursor).unwrap_or(0),
        Motion::Right => {
            next_grapheme_boundary(&state.content, state.cursor).unwrap_or(state.content.len())
        }
        Motion::LineStart if wrap.is_some() => return Some((cursor_row(state, wrap).0, false)),
        Motion::LineEnd if wrap.is_some() => {
            let (_, end, soft) = cursor_row(state, wrap);
            return Some((end, soft));
        }
        Motion::LineStart => line_start(&state.content, state.cursor),
        Motion::LineEnd => line_end(&state.content, state.cursor),
        Motion::ValueStart => 0,
        Motion::ValueEnd => state.content.len(),
        Motion::WordLeft => previous_word_boundary(&state.content, state.cursor),
        Motion::WordRight => next_word_boundary(&state.content, state.cursor),
        Motion::LineUp => return vertical_target(state, -1, wrap),
        Motion::LineDown => return vertical_target(state, 1, wrap),
        Motion::PageUp => return vertical_target(state, -rows, wrap),
        Motion::PageDown => return vertical_target(state, rows, wrap),
    };
    Some((target, false))
}

/// The value offsets where the row holding the cursor starts and ends, and whether it wraps.
fn cursor_row(state: &InputState, wrap: Option<u16>) -> (usize, usize, bool) {
    let display = input_display_content(&state.content, true, state.mask);
    let offset = value_to_display_offset(&state.content, &display, state.cursor);
    let Some((_, row)) = row_at(
        rows(input_lines(&display), wrap),
        offset,
        state.cursor_at_row_end,
    ) else {
        return (state.cursor, state.cursor, false);
    };
    let value_offset = |offset| display_to_value_offset(&state.content, &display, offset);
    (
        value_offset(row.start),
        value_offset(row.start + row.text.len()),
        row.soft,
    )
}

/// The offset `count` display rows away, holding the goal column, and whether it lands at the
/// end of a wrapped row.
///
/// Single-line inputs have one row and so no vertical motion at all; they return `None`
/// rather than clamping to the same offset, so the key stays unhandled.
fn vertical_target(state: &mut InputState, count: i64, wrap: Option<u16>) -> Option<(usize, bool)> {
    if !state.multiline {
        return None;
    }

    let display = input_display_content(&state.content, true, state.mask);
    let all: Vec<Row<'_>> = rows(input_lines(&display), wrap).collect();
    let position =
        input_cursor_position(&state.content, state.cursor, CursorLayout::of(state, wrap));

    let target_row = i64::from(position.y).saturating_add(count);
    let target_row = target_row.clamp(0, (all.len() as i64).saturating_sub(1)) as usize;
    if target_row == usize::from(position.y) {
        // Already on the edge row. Handled, but unmoved: a key does not chain to the
        // container behind it the way a wheel does.
        return Some((state.cursor, state.cursor_at_row_end));
    }

    let column = state.goal_column.unwrap_or(position.x);
    state.goal_column = Some(column);

    let row = all.get(target_row)?;
    let offset = VisualLine::new(row.text)
        .offset_at(i32::from(column))
        .offset;
    let target = display_to_value_offset(&state.content, &display, row.start + offset);
    Some((target, row.soft && offset == row.text.len()))
}

struct InputEdit {
    /// The input claimed the key, so no other default action sees it.
    handled: bool,
    /// An input measures on its content, so a value change is exactly what needs relayout,
    /// and exactly what `on_input` reports.
    value_changed: bool,
}

fn edit_input(
    state: &mut InputState,
    code: KeyCode,
    modifiers: KeyModifiers,
    page_rows: Option<usize>,
    wrap: Option<u16>,
) -> InputEdit {
    // Shift is excluded deliberately: terminals report a capital as its uppercase
    // char *plus* shift, so treating any modifier as a chord would stop capital
    // letters from typing. Control and alt are what make a chord.
    let chorded = modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);

    let mut value_changed = false;
    let handled = if let Some(motion) = motion_for_key(code, modifiers) {
        // Shift only reaches here having already been masked out of the binding
        // lookup, so it names the same motion either way and decides one thing:
        // whether the selection follows the cursor or is discarded by it.
        let extend = modifiers.contains(KeyModifiers::SHIFT);
        apply_motion(state, motion, extend, page_rows, wrap)
    } else {
        match code {
            // Ctrl+A arrives as a plain letter like every control chord, so it has
            // to be matched above the insert arm rather than beside it.
            KeyCode::Char('a') | KeyCode::Char('A')
                if modifiers.contains(KeyModifiers::CONTROL)
                    && !modifiers.contains(KeyModifiers::ALT) =>
            {
                select_all(state);
                true
            }
            // A control chord arrives as its plain letter — ctrl+a is `Char('a')`
            // with control held, not a control character — so without this guard
            // every ctrl and alt chord would type its letter into the input.
            KeyCode::Char(ch) if !ch.is_control() && !chorded => {
                replace_selection_or_insert(state, &ch.to_string());
                value_changed = true;
                true
            }
            KeyCode::Backspace => {
                value_changed = delete_selection_or_previous_grapheme(state);
                true
            }
            KeyCode::Delete => {
                value_changed = delete_selection_or_next_grapheme(state);
                true
            }
            KeyCode::Enter if state.multiline => {
                replace_selection_or_insert(state, "\n");
                value_changed = true;
                true
            }
            _ => false,
        }
    };
    InputEdit {
        handled,
        value_changed,
    }
}

fn input_state(kind: &NodeKind, node: NodeId) -> Result<&InputState> {
    match kind {
        NodeKind::Input { state } => Ok(state),
        _ => Err(TuidomError::NodeNotInput { id: node }),
    }
}

fn input_state_mut(kind: &mut NodeKind, node: NodeId) -> Result<&mut InputState> {
    match kind {
        NodeKind::Input { state } => Ok(state),
        _ => Err(TuidomError::NodeNotInput { id: node }),
    }
}

fn replace_selection_or_insert(state: &mut InputState, text: &str) {
    let range = state.selection.take().unwrap_or(state.cursor..state.cursor);
    state.content.replace_range(range.clone(), text);
    state.cursor = range.start + text.len();
    normalize_input_state(state);
}

fn delete_selection_or_previous_grapheme(state: &mut InputState) -> bool {
    if let Some(selection) = state.selection.take() {
        state.content.replace_range(selection.clone(), "");
        state.cursor = selection.start;
        normalize_input_state(state);
        return true;
    }

    let Some(previous) = previous_grapheme_boundary(&state.content, state.cursor) else {
        return false;
    };
    state.content.replace_range(previous..state.cursor, "");
    state.cursor = previous;
    normalize_input_state(state);
    true
}

fn delete_selection_or_next_grapheme(state: &mut InputState) -> bool {
    if let Some(selection) = state.selection.take() {
        state.content.replace_range(selection.clone(), "");
        state.cursor = selection.start;
        normalize_input_state(state);
        return true;
    }

    let Some(next) = next_grapheme_boundary(&state.content, state.cursor) else {
        return false;
    };
    state.content.replace_range(state.cursor..next, "");
    normalize_input_state(state);
    true
}

/// The scroll offset nearest `current` that shows the cursor in a content box `width` by
/// `height`.
fn cursor_scroll(
    state: &InputState,
    current: ScrollOffset,
    width: u16,
    height: u16,
    wrap: Option<u16>,
) -> ScrollOffset {
    let wrap = wrap.filter(|_| state.multiline);
    let position =
        input_cursor_position(&state.content, state.cursor, CursorLayout::of(state, wrap));
    let cursor_right = position.x.saturating_add(u16::from(position.width));
    let x = if wrap.is_some() {
        0
    } else if position.x < current.x {
        position.x
    } else if cursor_right > current.x.saturating_add(width) {
        cursor_right.saturating_sub(width)
    } else {
        current.x
    };
    let y = if !state.multiline {
        0
    } else if position.y < current.y {
        position.y
    } else if position.y >= current.y.saturating_add(height) {
        position.y.saturating_add(1).saturating_sub(height)
    } else {
        current.y
    };
    ScrollOffset { x, y }
}

/// How far an Input's display `content` can scroll in a content box `width` by `height`,
/// wrapping at `wrap`. The horizontal range has room for the cursor past a line's end.
pub(crate) fn input_scroll_range(
    content: &str,
    single_line: bool,
    wrap: Option<u16>,
    width: u16,
    height: u16,
) -> (u16, u16) {
    let (widest, count) = rows(input_lines(content), wrap).fold((0, 0), |(widest, count), row| {
        let line = VisualLine::new(row.text);
        (widest.max(line.column_of(row.text.len())), count + 1)
    });
    let x = if wrap.is_some() {
        0
    } else {
        u16::try_from(widest.saturating_add(1))
            .unwrap_or(u16::MAX)
            .saturating_sub(width)
    };
    let y = if single_line {
        0
    } else {
        u16::try_from(count)
            .unwrap_or(u16::MAX)
            .saturating_sub(height)
    };
    (x, y)
}

/// Where an Input's cursor is drawn in its display content, before the input scrolls: the
/// display row and column, and how many cells the glyph under it takes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct InputCursorPosition {
    pub(crate) x: u16,
    pub(crate) y: u16,
    pub(crate) width: u8,
}

/// How an input lays out the value its cursor sits in.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CursorLayout {
    pub(crate) multiline: bool,
    pub(crate) mask: Option<char>,
    /// The width lines wrap at. Ignored on a single-line input.
    pub(crate) wrap: Option<u16>,
    pub(crate) at_row_end: bool,
}

impl CursorLayout {
    fn of(state: &InputState, wrap: Option<u16>) -> Self {
        Self {
            multiline: state.multiline,
            mask: state.mask,
            wrap,
            at_row_end: state.cursor_at_row_end,
        }
    }
}

pub(crate) fn input_cursor_position(
    value: &str,
    cursor: usize,
    layout: CursorLayout,
) -> InputCursorPosition {
    let CursorLayout {
        multiline, mask, ..
    } = layout;
    let wrap = layout.wrap.filter(|_| multiline);
    let cursor = clamp_to_grapheme_boundary(value, cursor);
    let display = input_display_content(value, multiline, mask);
    let offset = value_to_display_offset(value, &display, cursor);
    let (y, row) = row_at(rows(input_lines(&display), wrap), offset, layout.at_row_end)
        .unwrap_or((0, Row::default()));
    let mut x = VisualLine::new(row.text).column_of(offset - row.start);
    // Whitespace left at the end of a wrapped row may run past the edge; the cursor stays on
    // the last column rather than leaving the box.
    if let Some(wrap) = wrap {
        x = x.min(i32::from(wrap) - 1);
    }
    let width = cursor_grapheme_width(&value[cursor..], multiline, mask);
    InputCursorPosition {
        x: u16::try_from(x.max(0)).unwrap_or(u16::MAX),
        y: u16::try_from(y).unwrap_or(u16::MAX),
        width,
    }
}

fn cursor_grapheme_width(suffix: &str, multiline: bool, mask: Option<char>) -> u8 {
    let Some(grapheme) = suffix.graphemes(true).next() else {
        return 1;
    };
    if multiline && grapheme == "\n" {
        return 1;
    }

    let display = if let Some(mask) = mask {
        mask.to_string()
    } else if !multiline && grapheme == "\n" {
        " ".to_owned()
    } else {
        grapheme.to_owned()
    };
    UnicodeWidthStr::width(display.as_str()).clamp(1, 2) as u8
}

fn normalize_input_state(state: &mut InputState) {
    // Every edit and every programmatic write funnels through here, and all of them end
    // both a run of vertical motion and a run of shift-extension — the column and the
    // anchor each describe content that no longer exists as it did.
    state.goal_column = None;
    state.selection_anchor = None;
    state.cursor_at_row_end = false;
    state.cursor = clamp_to_grapheme_boundary(&state.content, state.cursor);
    if let Some(selection) = state.selection.take() {
        state.selection = normalize_selection(&state.content, selection);
    }
}

fn normalize_selection(content: &str, selection: Range<usize>) -> Option<Range<usize>> {
    let a = clamp_to_grapheme_boundary(content, selection.start);
    let b = clamp_to_grapheme_boundary(content, selection.end);
    let start = a.min(b);
    let end = a.max(b);
    (start != end).then_some(start..end)
}

pub(crate) fn clamp_to_grapheme_boundary(content: &str, offset: usize) -> usize {
    if offset >= content.len() {
        return content.len();
    }

    content
        .grapheme_indices(true)
        .map(|(index, _)| index)
        .take_while(|index| *index <= offset)
        .last()
        .unwrap_or(0)
}

fn previous_grapheme_boundary(content: &str, cursor: usize) -> Option<usize> {
    if cursor == 0 {
        return None;
    }

    let cursor = clamp_to_grapheme_boundary(content, cursor);
    content
        .grapheme_indices(true)
        .map(|(index, _)| index)
        .take_while(|index| *index < cursor)
        .last()
        .or(Some(0))
}

fn next_grapheme_boundary(content: &str, cursor: usize) -> Option<usize> {
    let cursor = clamp_to_grapheme_boundary(content, cursor);
    if cursor >= content.len() {
        return None;
    }

    content
        .grapheme_indices(true)
        .map(|(index, _)| index)
        .find(|index| *index > cursor)
        .or(Some(content.len()))
}

/// The start of the word before `cursor`, or 0.
///
/// Whitespace-only runs are skipped rather than treated as words, so a run of spaces
/// between two words costs one press rather than two.
fn previous_word_boundary(content: &str, cursor: usize) -> usize {
    let cursor = clamp_to_grapheme_boundary(content, cursor);
    content
        .split_word_bound_indices()
        .rfind(|(index, word)| *index < cursor && is_word_like(word))
        .map(|(index, _)| index)
        .unwrap_or(0)
}

/// The start of the word after `cursor`, or the end of the content.
fn next_word_boundary(content: &str, cursor: usize) -> usize {
    let cursor = clamp_to_grapheme_boundary(content, cursor);
    content
        .split_word_bound_indices()
        .find(|(index, word)| *index > cursor && is_word_like(word))
        .map(|(index, _)| index)
        .unwrap_or(content.len())
}

fn is_word_like(word: &str) -> bool {
    !word.chars().all(char::is_whitespace)
}

fn line_start(content: &str, cursor: usize) -> usize {
    let cursor = clamp_to_grapheme_boundary(content, cursor);
    content[..cursor]
        .rfind('\n')
        .map(|index| index + '\n'.len_utf8())
        .unwrap_or(0)
}

fn line_end(content: &str, cursor: usize) -> usize {
    let cursor = clamp_to_grapheme_boundary(content, cursor);
    content[cursor..]
        .find('\n')
        .map(|index| cursor + index)
        .unwrap_or(content.len())
}
