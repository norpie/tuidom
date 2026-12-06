//! Document-level text selection: model, runtime state, and screen-cell mapping.

use std::cmp::Ordering as CmpOrdering;
use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use unicode_segmentation::UnicodeSegmentation;

use crate::document::Document;
use crate::document::input::clamp_to_grapheme_boundary;
use crate::event::{KeyCode, KeyModifiers, SelectionChangeEvent};
use crate::id::NodeId;
use crate::lock;
use crate::node::{NodeKind, NodeKindView, ScrollOffset, input_display_content};
use crate::paint_order::{PaintEntry, entry_at, paint_order};
use crate::text::{Row, VisualLine, input_lines, lines, row_at, rows};

/// A position in a document selection: a Text node plus a byte offset into its content.
///
/// Offsets always lie on grapheme boundaries. A point is content-addressed rather than
/// screen-addressed, so scrolling never moves or invalidates it — rendering re-maps it
/// through the current layout each frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SelectionPoint {
    /// The Text node the point lies in.
    pub node: NodeId,
    /// Byte offset into the node's content, on a grapheme boundary.
    pub offset: usize,
}

/// The document's raw selection state: the drag geometry as the user made it.
///
/// `anchor` and `focus` are kept unordered so a drag can extend in either direction;
/// consumers see the pair normalized to document order with the end extended to cover
/// the glyph under it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SelectionState {
    /// The boundary container the selection is confined to.
    pub boundary: NodeId,
    /// Where the drag started.
    pub anchor: SelectionPoint,
    /// Where the drag currently ends.
    pub focus: SelectionPoint,
}

/// An armed selection drag: the boundary and anchor resolved at mouse down, waiting for
/// drag movement to produce a visible selection.
#[derive(Debug, Clone, Copy)]
pub(crate) enum PendingSelection {
    /// A drag over document text, confined to a boundary subtree.
    Document {
        /// The boundary the drag is confined to.
        boundary: NodeId,
        /// The snapped press position.
        anchor: SelectionPoint,
    },
    /// A drag inside an Input. The Input is an implicit boundary: the drag drives the
    /// input's own selection, and document selection never crosses its edge.
    Input {
        /// The Input node being dragged in.
        node: NodeId,
        /// The value byte offset the press landed on.
        anchor: usize,
    },
}

/// What a drag starting on a node is bounded by.
enum DragBoundary {
    /// A boundary subtree for document selection.
    Document(NodeId),
    /// An Input, selecting within its own value.
    Input(NodeId),
}

impl Document {
    /// The current selection as a document-ordered `(start, end)` pair.
    ///
    /// `start` is the earlier point in DOM order regardless of drag direction, and
    /// `end` is extended to the end of the grapheme under it, so both endpoint cells
    /// of a drag are included — the way terminals select. Returns `None` when nothing
    /// is selected.
    pub fn selection(&self) -> Option<(SelectionPoint, SelectionPoint)> {
        let _tree_guard = lock::rw_read(&self.inner.tree_mutation);
        self.selection_unlocked()
    }

    /// [`selection`](Self::selection) for callers already holding the tree guard.
    ///
    /// Ordering two points walks both their root paths, so the guard belongs around the
    /// whole comparison rather than around each step of it — which is what taking it per
    /// `get_parent` amounted to before.
    pub(crate) fn selection_unlocked(&self) -> Option<(SelectionPoint, SelectionPoint)> {
        let state = (*lock::mutex(&self.inner.selection))?;
        self.ordered_selection(&state)
    }

    /// Clear the document selection, if any.
    pub fn clear_selection(&self) {
        self.set_selection_state(None);
    }

    /// Copy the document selection to the clipboard whenever a selection drag ends.
    ///
    /// Off by default. When on, the release of a drag over document text that left a
    /// selection copies it with [`copy_to_clipboard`](Self::copy_to_clipboard), after the
    /// [`on_selection_end`](Self::on_selection_end) listeners have run, so one that clears
    /// the selection copies nothing. A drag inside an Input, keyboard extension and
    /// programmatic selection copy nothing.
    pub fn set_copy_on_select(&self, enabled: bool) {
        self.inner.copy_on_select.store(enabled, Ordering::Relaxed);
    }

    /// Whether a finished selection drag copies the selection; see
    /// [`set_copy_on_select`](Self::set_copy_on_select).
    pub fn copy_on_select(&self) -> bool {
        self.inner.copy_on_select.load(Ordering::Relaxed)
    }

    /// Whether the cell at `(x, y)` shows a selected glyph.
    ///
    /// True on exactly the cells painted as selected: a glyph in a selected range of the
    /// topmost node drawn at the cell. A cell past the end of a selected line is not on the
    /// selection, and neither is selected text another node covers.
    pub fn selection_contains(&self, x: i32, y: i32) -> bool {
        let Some(entry) = entry_at(self, x, y) else {
            return false;
        };
        let NodeKindView::Text { content, .. } = &entry.kind else {
            return false;
        };
        if entry.scrollbar.is_some() {
            return false;
        }
        let Some((_, range)) = self
            .selection_ranges()
            .into_iter()
            .find(|(node, _)| *node == entry.id)
        else {
            return false;
        };
        glyph_at(&entry, content, x, y).is_some_and(|offset| range.contains(&offset))
    }

    /// The Text node and byte offset of the glyph drawn at `(x, y)`, for acting on a click in
    /// part of a text, such as a link in a span.
    ///
    /// Only a glyph of the topmost node drawn at the cell counts, as for
    /// [`selection_contains`](Self::selection_contains): a cell past the end of a line, or
    /// covered by another node, has no offset. A wide glyph answers on both its cells. The
    /// offset is the glyph's first byte, and it holds for the content as last laid out.
    pub fn text_offset_at(&self, x: i32, y: i32) -> Option<SelectionPoint> {
        let entry = entry_at(self, x, y)?;
        let NodeKindView::Text { content, .. } = &entry.kind else {
            return None;
        };
        if entry.scrollbar.is_some() {
            return None;
        }
        let offset = glyph_at(&entry, content, x, y)?;
        Some(SelectionPoint {
            node: entry.id,
            offset,
        })
    }

    /// The selected text in reading order, or `None` when nothing is selected.
    ///
    /// Reading order is document order: each selected Text node contributes its
    /// selected slice, and a newline separates two consecutive slices whose glyphs
    /// do not share a screen row. Slices on one row concatenate directly, so text
    /// split across sibling nodes on a line copies as one line.
    pub fn get_selection(&self) -> Option<String> {
        let ranges = self.selection_ranges();
        if ranges.is_empty() {
            return None;
        }

        let mut out = String::new();
        let mut previous_end_row: Option<i32> = None;
        for (node, range) in ranges {
            let Some((slice, start_line, end_line)) = self.selected_slice(node, &range) else {
                continue;
            };
            let base_row = self.content_base_row(node);
            let start_row = base_row.map(|base| base + start_line);
            let end_row = base_row.map(|base| base + end_line);

            // Without layout for either side, the row test is unanswerable; a newline
            // is the reading-order-safe separator.
            match (previous_end_row, start_row) {
                (Some(previous), Some(start)) if previous == start => {}
                (None, _) => {}
                _ => out.push('\n'),
            }
            out.push_str(&slice);
            previous_end_row = end_row;
        }
        Some(out)
    }

    /// A selected slice plus the row indices (within the node's content) of its
    /// first and last character.
    fn selected_slice(&self, node: NodeId, range: &Range<usize>) -> Option<(String, i32, i32)> {
        let content = match &self.inner.nodes.get(&node)?.kind {
            NodeKind::Text { content, .. } => content.clone(),
            _ => return None,
        };
        let slice = content.get(range.clone())?.to_owned();
        let wrap = self.text_wrap_width(node);
        let row_of = |offset| {
            row_at(rows(input_lines(&content), wrap), offset, false)
                .map_or(0, |(index, _)| index as i32)
        };
        Some((slice, row_of(range.start), row_of(range.end)))
    }

    /// The screen row of a node's first content line, per the layout snapshot.
    fn content_base_row(&self, node: NodeId) -> Option<i32> {
        let rect = lock::rw_read(&self.inner.layout_snapshot)
            .get(&node)
            .map(|layout| layout.rect)?;
        let resolved = self.resolved_style(node).ok()?;
        Some(rect.content_rect(&resolved).y)
    }

    /// The width a node's text wraps at, per the layout snapshot, or `None` when it does not
    /// wrap or has not been laid out.
    fn text_wrap_width(&self, node: NodeId) -> Option<u16> {
        let rect = lock::rw_read(&self.inner.layout_snapshot)
            .get(&node)
            .map(|layout| layout.rect)?;
        let resolved = self.resolved_style(node).ok()?;
        resolved.wrap_width(rect.content_rect(&resolved).width)
    }

    /// Arm a selection drag from a left mouse down.
    ///
    /// Resolves the boundary from the hit node and snaps the press position to the
    /// nearest character within it. A press inside an Input arms an input drag
    /// instead and positions the input cursor — click-to-position — since the press
    /// is the collapsed start of that drag. Returns `None` when the boundary contains
    /// no selectable text, in which case the drag selects nothing.
    pub(crate) fn begin_selection_drag(
        &self,
        x: i32,
        y: i32,
        hit: NodeId,
    ) -> Option<PendingSelection> {
        match self.drag_boundary_of(hit) {
            DragBoundary::Input(node) => {
                let (anchor, at_row_end) = self.input_offset_at(node, x, y)?;
                if let Err(err) = self.place_input_cursor(node, anchor, at_row_end) {
                    tracing::error!("input click positioning failed: {err}");
                }
                Some(PendingSelection::Input { node, anchor })
            }
            DragBoundary::Document(_) if self.unselectable(hit) => None,
            DragBoundary::Document(boundary) => {
                let anchor = self.selection_point_at(x, y, boundary)?;
                Some(PendingSelection::Document { boundary, anchor })
            }
        }
    }

    /// Extend an armed selection drag to the current pointer position.
    pub(crate) fn update_selection_drag(&self, pending: &PendingSelection, x: i32, y: i32) {
        match pending {
            PendingSelection::Document { boundary, anchor } => {
                let Some(focus) = self.selection_point_at(x, y, *boundary) else {
                    return;
                };
                self.set_selection_state(Some(SelectionState {
                    boundary: *boundary,
                    anchor: *anchor,
                    focus,
                }));
            }
            PendingSelection::Input { node, anchor } => {
                let Some((focus, at_row_end)) = self.input_offset_at(*node, x, y) else {
                    return;
                };
                if let Err(err) = self.drive_input_drag(*node, *anchor, focus, at_row_end) {
                    tracing::error!("input drag selection failed: {err}");
                }
            }
        }
    }

    pub(crate) fn set_selection_state(&self, state: Option<SelectionState>) {
        let changed = {
            let mut selection = lock::mutex(&self.inner.selection);
            let changed = *selection != state;
            *selection = state;
            changed
        };
        if changed {
            self.request_frame();
            let selection = state.and_then(|state| self.ordered_selection(&state));
            self.dispatch_selection_change(SelectionChangeEvent { selection });
        }
    }

    /// Clear the selection if any part of it no longer exists in the tree.
    ///
    /// Called after a tree mutation has released the tree lock — like focus settling —
    /// so the change event dispatches with no internal lock held and handlers may
    /// touch the tree freely.
    pub(crate) fn settle_selection(&self) {
        let dead = lock::mutex(&self.inner.selection).is_some_and(|state| {
            !self.inner.nodes.contains_key(&state.boundary)
                || !self.inner.nodes.contains_key(&state.anchor.node)
                || !self.inner.nodes.contains_key(&state.focus.node)
        });
        if dead {
            self.set_selection_state(None);
        }
    }

    /// Re-clamp selection offsets into `node` after its text content changed.
    ///
    /// Offsets snap to grapheme boundaries of the new content. A selection whose
    /// visible range collapses to nothing is cleared rather than kept as an invisible
    /// pair of equal points.
    pub(crate) fn clamp_selection_to_text(&self, node: NodeId) {
        let Some(mut state) = *lock::mutex(&self.inner.selection) else {
            return;
        };
        if state.anchor.node != node && state.focus.node != node {
            return;
        }

        let Some(content) = self.text_content_of(node) else {
            self.set_selection_state(None);
            return;
        };
        if state.anchor.node == node {
            state.anchor.offset = clamp_to_grapheme_boundary(&content, state.anchor.offset);
        }
        if state.focus.node == node {
            state.focus.offset = clamp_to_grapheme_boundary(&content, state.focus.offset);
        }

        let collapsed = self
            .ordered_selection(&state)
            .is_none_or(|(start, end)| start == end);
        self.set_selection_state((!collapsed).then_some(state));
    }

    fn text_content_of(&self, node: NodeId) -> Option<Arc<str>> {
        let data = self.inner.nodes.get(&node)?;
        match &data.kind {
            NodeKind::Text { content, .. } => Some(content.clone()),
            _ => None,
        }
    }

    /// The boundary a drag starting on `hit` is confined to: the nearest
    /// ancestor-or-self that is an Input or is marked `selection_boundary`, or the root.
    fn drag_boundary_of(&self, hit: NodeId) -> DragBoundary {
        let mut current = Some(hit);
        while let Some(node) = current {
            if self
                .inner
                .nodes
                .get(&node)
                .is_some_and(|data| matches!(data.kind, NodeKind::Input { .. }))
            {
                return DragBoundary::Input(node);
            }
            if self
                .resolved_style(node)
                .is_ok_and(|style| style.selection_boundary)
            {
                return DragBoundary::Document(node);
            }
            current = self.get_parent(node);
        }
        DragBoundary::Document(self.root())
    }

    /// Extend an existing document selection from the keyboard.
    ///
    /// Extend-only by design: with nothing selected there is no anchor to grow from, and
    /// seeding one would need a document caret — a collapsed selection is unrepresentable
    /// here, since [`Document::selection`] runs every pair through the same end-extension
    /// that makes a drag's last cell inclusive.
    ///
    /// Returns whether the key was claimed, so an unclaimed one still reaches focus
    /// navigation and scrolling.
    pub(crate) fn apply_selection_default_action(
        &self,
        code: KeyCode,
        modifiers: KeyModifiers,
    ) -> bool {
        // Shift is what distinguishes extension from navigation. Control and alt chords
        // are unbound rather than widened to their plain form.
        if !modifiers.contains(KeyModifiers::SHIFT)
            || modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            return false;
        }
        // Copied out, so no selection lock is held while the change below dispatches to
        // handlers that may read or clear the selection themselves.
        let Some(state) = *lock::mutex(&self.inner.selection) else {
            return false;
        };

        let focus = match code {
            KeyCode::Left => self.horizontal_focus(&state, false),
            KeyCode::Right => self.horizontal_focus(&state, true),
            KeyCode::Up => self.vertical_focus(&state, -1),
            KeyCode::Down => self.vertical_focus(&state, 1),
            KeyCode::PageUp => self.vertical_focus(&state, -self.selection_page_rows()),
            KeyCode::PageDown => self.vertical_focus(&state, self.selection_page_rows()),
            _ => return false,
        };

        // Claimed but with nowhere to go: the selection is at the edge of its boundary.
        // Still handled, so the key does not fall through to moving focus instead.
        if let Some(focus) = focus {
            self.set_selection_state(Some(SelectionState { focus, ..state }));
        }
        true
    }

    /// The focus point one grapheme along, crossing Text nodes at their edges.
    fn horizontal_focus(&self, state: &SelectionState, forward: bool) -> Option<SelectionPoint> {
        let content = self.text_content_of(state.focus.node)?;
        let offset = clamp_to_grapheme_boundary(&content, state.focus.offset);

        // `None` here means the offset is already at the node's edge, which is what sends
        // the walk into the neighbouring node below.
        let within = if forward {
            content[offset..]
                .graphemes(true)
                .next()
                .map(|grapheme| offset + grapheme.len())
        } else {
            content[..offset]
                .grapheme_indices(true)
                .next_back()
                .map(|(index, _)| index)
        };
        if let Some(offset) = within {
            return Some(SelectionPoint {
                node: state.focus.node,
                offset,
            });
        }

        // At the node's edge, so the next position lives in the neighbouring Text node —
        // a selection is a range in the document, not in one node.
        let nodes = self.selectable_text_nodes(state.boundary);
        let index = nodes.iter().position(|node| *node == state.focus.node)?;
        let neighbour = if forward {
            *nodes.get(index + 1)?
        } else {
            *nodes.get(index.checked_sub(1)?)?
        };
        let neighbour_content = self.text_content_of(neighbour)?;
        Some(SelectionPoint {
            node: neighbour,
            offset: if forward { 0 } else { neighbour_content.len() },
        })
    }

    /// The focus point `rows` screen rows away, re-snapped through the same mapping a
    /// drag uses.
    ///
    /// Screen-based, so it reaches only text that is currently painted: a row beyond the
    /// last visible one snaps back to the nearest painted line rather than scrolling to
    /// reveal more.
    fn vertical_focus(&self, state: &SelectionState, rows: i32) -> Option<SelectionPoint> {
        let (x, y) = self.selection_point_cell(state.focus)?;
        self.selection_point_at(x, y.saturating_add(rows), state.boundary)
    }

    /// How many rows one page of selection extension covers.
    ///
    /// The document's own height, less a row of overlap — a selection spans the screen
    /// rather than any one container, so no container's scrollport is the right measure.
    fn selection_page_rows(&self) -> i32 {
        self.get_node(self.root())
            .and_then(|view| view.layout)
            .map(|layout| i32::from(layout.rect.height.saturating_sub(1)).max(1))
            .unwrap_or(1)
    }

    /// The screen cell a selection point sits on, per the current layout.
    ///
    /// The inverse of [`Self::selection_point_at`], and the reason vertical extension can
    /// reuse that snapping instead of needing its own geometry.
    fn selection_point_cell(&self, point: SelectionPoint) -> Option<(i32, i32)> {
        let entries = paint_order(self);
        let entry = entries
            .iter()
            .find(|entry| entry.id == point.node && entry.scrollbar.is_none())?;
        let NodeKindView::Text { content, .. } = &entry.kind else {
            return None;
        };

        let rect = entry.layout.content_rect(&entry.resolved);
        let offset = point.offset.min(content.len());
        let wrap = entry.resolved.wrap_width(rect.width);
        let (index, row) = row_at(rows(input_lines(content), wrap), offset, false)?;
        let column = VisualLine::new(row.text).column_of(offset - row.start);
        Some((rect.x + column, rect.y + index as i32))
    }

    /// Text nodes in `boundary`'s subtree in document order, skipping the ones a drag
    /// would also skip: empty content, and anything inert or disabled.
    fn selectable_text_nodes(&self, boundary: NodeId) -> Vec<NodeId> {
        let mut nodes = Vec::new();
        let mut stack = vec![boundary];
        while let Some(node) = stack.pop() {
            if self
                .text_content_of(node)
                .is_some_and(|content| !content.is_empty())
                && !self.blocks_interaction(node)
                && !self.unselectable(node)
            {
                nodes.push(node);
            }
            let children = self.get_children(node);
            stack.extend(children.iter().rev());
        }
        nodes
    }

    /// Map a screen cell to the nearest character position within `boundary`.
    ///
    /// Direct glyph hits win outright. Anything else snaps: nearest painted line by row
    /// distance, then nearest column on it, with cells past a line's last glyph mapping
    /// to the line's end offset. Topmost paint order wins ties, so the position the
    /// user can actually see is the one selected.
    fn selection_point_at(&self, x: i32, y: i32, boundary: NodeId) -> Option<SelectionPoint> {
        let subtree = self.subtree_of(boundary);
        let mut best: Option<(u32, u32, SelectionPoint)> = None;

        for entry in paint_order(self).iter().rev() {
            if entry.scrollbar.is_some() {
                continue;
            }
            let NodeKindView::Text { content, .. } = &entry.kind else {
                continue;
            };
            if content.is_empty() || !subtree.contains(&entry.id) {
                continue;
            }
            // Inert and disabled subtrees swallow interaction, selection included.
            if self.blocks_interaction(entry.id) || self.unselectable(entry.id) {
                continue;
            }
            let Some((distance, offset)) = text_candidate(entry, content, x, y) else {
                continue;
            };
            let point = SelectionPoint {
                node: entry.id,
                offset,
            };
            if best.is_none_or(|(dy, dx, _)| distance < (dy, dx)) {
                best = Some((distance.0, distance.1, point));
            }
        }

        best.map(|(_, _, point)| point)
    }

    /// Map a screen cell to a byte offset in an Input's value.
    ///
    /// Works in display space — masked glyphs, single-line newline flattening, and the
    /// input's own scroll offsets — then converts back to a value offset through the
    /// 1:1 grapheme correspondence between value and display content. Positions
    /// outside the input clamp to its nearest visible line and column. Also says whether the
    /// offset is at the end of a wrapped row, which a cell past that row's last glyph is.
    fn input_offset_at(&self, node: NodeId, x: i32, y: i32) -> Option<(usize, bool)> {
        let (value, multiline, mask) = {
            let data = self.inner.nodes.get(&node)?;
            let NodeKind::Input { state } = &data.kind else {
                return None;
            };
            (state.content.clone(), state.multiline, state.mask)
        };
        let ScrollOffset {
            x: scroll_x,
            y: scroll_y,
        } = self.scroll_offset(node);

        let resolved = self.resolved_style(node).ok()?;
        let rect = lock::rw_read(&self.inner.layout_snapshot)
            .get(&node)
            .map(|layout| layout.rect)?
            .content_rect(&resolved);
        let wrap = resolved.wrap_width(rect.width).filter(|_| multiline);

        let display = input_display_content(&value, multiline, mask);
        let rows: Vec<Row<'_>> = rows(input_lines(&display), wrap).collect();
        let row_index =
            ((y - rect.y).max(0) as usize + scroll_y as usize).min(rows.len().saturating_sub(1));
        let row = *rows.get(row_index)?;

        let target_col = i32::from(scroll_x) + (x - rect.x).max(0);
        let offset_in_row = VisualLine::new(row.text).offset_at(target_col).offset;

        Some((
            display_to_value_offset(&value, &display, row.start + offset_in_row),
            row.soft && offset_in_row == row.text.len(),
        ))
    }

    /// Whether `node` or an ancestor sets `selectable: false`.
    fn unselectable(&self, node: NodeId) -> bool {
        let mut current = Some(node);
        while let Some(node) = current {
            if self
                .resolved_style(node)
                .is_ok_and(|style| !style.selectable)
            {
                return true;
            }
            current = self.get_parent(node);
        }
        false
    }

    /// All nodes in `boundary`'s subtree, boundary included.
    fn subtree_of(&self, boundary: NodeId) -> HashSet<NodeId> {
        let mut subtree = HashSet::new();
        let mut stack = vec![boundary];
        while let Some(node) = stack.pop() {
            if subtree.insert(node) {
                stack.extend(self.get_children(node));
            }
        }
        subtree
    }

    /// The selected byte range of every Text node in the selection, in document order.
    ///
    /// A preorder walk of the boundary subtree from the start point to the end point:
    /// the endpoints contribute partial ranges, everything between contributes its full
    /// content — including text the pointer never crossed, since a selection is a range
    /// in the document, not a screen region. Empty when nothing is selected.
    pub(crate) fn selection_ranges(&self) -> Vec<(NodeId, Range<usize>)> {
        let Some(state) = *lock::mutex(&self.inner.selection) else {
            return Vec::new();
        };
        let Some((start, end)) = self.ordered_selection(&state) else {
            return Vec::new();
        };

        let mut ranges = Vec::new();
        let mut in_range = false;
        let mut stack = vec![state.boundary];
        while let Some(node) = stack.pop() {
            if node == start.node {
                in_range = true;
            }
            if in_range && let Some(len) = self.text_content_len(node) {
                let from = if node == start.node { start.offset } else { 0 };
                let to = if node == end.node {
                    end.offset.min(len)
                } else {
                    len
                };
                if from < to && !self.unselectable(node) {
                    ranges.push((node, from..to));
                }
            }
            if node == end.node {
                break;
            }
            let children = self.get_children(node);
            stack.extend(children.iter().rev());
        }
        ranges
    }

    fn text_content_len(&self, node: NodeId) -> Option<usize> {
        let data = self.inner.nodes.get(&node)?;
        match &data.kind {
            NodeKind::Text { content, .. } => Some(content.len()),
            _ => None,
        }
    }

    /// Normalize raw drag geometry to a document-ordered, end-extended pair.
    fn ordered_selection(
        &self,
        state: &SelectionState,
    ) -> Option<(SelectionPoint, SelectionPoint)> {
        let (start, end) = match self.compare_points(state.anchor, state.focus)? {
            CmpOrdering::Greater => (state.focus, state.anchor),
            _ => (state.anchor, state.focus),
        };
        Some((start, self.extend_to_grapheme_end(end)))
    }

    /// Compare two selection points in document order.
    ///
    /// Returns `None` when either node no longer exists in the tree.
    fn compare_points(&self, a: SelectionPoint, b: SelectionPoint) -> Option<CmpOrdering> {
        if a.node == b.node {
            if !self.inner.nodes.contains_key(&a.node) {
                return None;
            }
            return Some(a.offset.cmp(&b.offset));
        }

        let path_a = self.path_from_root(a.node)?;
        let path_b = self.path_from_root(b.node)?;

        // Walk the two root paths to the first divergence; sibling order there decides.
        // Two Text nodes cannot be ancestor and descendant, so a divergence always exists.
        for (step_a, step_b) in path_a.iter().zip(path_b.iter()) {
            if step_a == step_b {
                continue;
            }
            let parent = self.get_parent_unlocked(*step_a)?;
            let children = self.get_children_unlocked(parent);
            let index_a = children.iter().position(|child| child == step_a)?;
            let index_b = children.iter().position(|child| child == step_b)?;
            return Some(index_a.cmp(&index_b));
        }
        None
    }

    fn path_from_root(&self, node: NodeId) -> Option<Vec<NodeId>> {
        if !self.inner.nodes.contains_key(&node) {
            return None;
        }
        let mut path = vec![node];
        let mut current = node;
        while let Some(parent) = self.get_parent_unlocked(current) {
            path.push(parent);
            current = parent;
        }
        path.reverse();
        Some(path)
    }

    /// Extend a document-order end point past the glyph under it, so the endpoint cell
    /// is included in the range. A point at content end or on a line break is left
    /// unchanged — it already means "up to here".
    fn extend_to_grapheme_end(&self, end: SelectionPoint) -> SelectionPoint {
        let Some(node) = self.inner.nodes.get(&end.node) else {
            return end;
        };
        let NodeKind::Text { content, .. } = &node.kind else {
            return end;
        };
        let Some(grapheme) = content[end.offset.min(content.len())..]
            .graphemes(true)
            .next()
        else {
            return end;
        };
        if grapheme == "\n" || grapheme == "\r\n" {
            return end;
        }
        SelectionPoint {
            node: end.node,
            offset: end.offset + grapheme.len(),
        }
    }
}

/// Convert an Input display-content byte offset to a value byte offset.
///
/// Display content is grapheme-for-grapheme with the value — masking replaces each
/// grapheme with one mask character, single-line mode replaces newlines with spaces —
/// so the offset converts through the grapheme index.
pub(crate) fn display_to_value_offset(value: &str, display: &str, offset: usize) -> usize {
    let index = display
        .get(..offset.min(display.len()))
        .map_or(0, |prefix| prefix.graphemes(true).count());
    value
        .grapheme_indices(true)
        .nth(index)
        .map_or(value.len(), |(offset, _)| offset)
}

/// Convert an Input value byte offset to a display-content byte offset.
pub(crate) fn value_to_display_offset(value: &str, display: &str, offset: usize) -> usize {
    let index = value
        .get(..offset.min(value.len()))
        .map_or(0, |prefix| prefix.graphemes(true).count());
    display
        .grapheme_indices(true)
        .nth(index)
        .map_or(display.len(), |(offset, _)| offset)
}

/// The best character position this text node offers for a pointer cell, with its
/// `(row, column)` cell distance. A direct glyph hit has distance `(0, 0)`.
/// The byte offset of the glyph `entry` draws at `(x, y)`, if it draws one there.
fn glyph_at(entry: &PaintEntry, content: &str, x: i32, y: i32) -> Option<usize> {
    let rect = entry.layout.content_rect(&entry.resolved);
    if x >= rect.x.saturating_add(i32::from(rect.width)) {
        return None;
    }
    let row = usize::try_from(y - rect.y).ok()?;
    let wrap = entry.resolved.wrap_width(rect.width);
    let row = rows(lines(content), wrap)
        .take(usize::from(rect.height))
        .nth(row)?;
    let hit = VisualLine::new(row.text).offset_at(x - rect.x);
    (hit.distance == 0).then_some(row.start + hit.offset)
}

fn text_candidate(
    entry: &PaintEntry,
    content: &str,
    x: i32,
    y: i32,
) -> Option<((u32, u32), usize)> {
    let rect = entry.layout.content_rect(&entry.resolved);
    if rect.width == 0 || rect.height == 0 {
        return None;
    }

    let mut best: Option<((u32, u32), usize)> = None;
    // Mirror painting: the rows it draws, truncated to the content rect's height.
    let wrap = entry.resolved.wrap_width(rect.width);
    for (index, row) in rows(lines(content), wrap)
        .take(rect.height as usize)
        .enumerate()
    {
        let dy = y.abs_diff(rect.y + index as i32);
        let hit = VisualLine::new(row.text).offset_at(x - rect.x);
        let mut offset = hit.offset;
        // Past a wrapped row's end stands for its last glyph, as past a line's end stands for
        // its break: the row's end offset is where the next row starts, and the end extension
        // would take that row's first glyph.
        if row.soft && offset == row.text.len() {
            offset = row
                .text
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(index, _)| index);
        }
        let candidate = ((dy, hit.distance), row.start + offset);
        if best.is_none_or(|(distance, _)| candidate.0 < distance) {
            best = Some(candidate);
        }
    }
    best
}
