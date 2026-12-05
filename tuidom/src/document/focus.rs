use crate::document::Document;
use crate::error::{Result, TuidomError};
use crate::event::{FocusKeys, KeyCode, KeyModifiers};
use crate::id::{NodeId, NodeSet};
use crate::inner::PseudoStyles;
use crate::lock;
use crate::node::LayoutRect;
use crate::paint_order::paint_order;
use crate::style::{Display, Overflow, Style};

impl Document {
    /// Set whether a node can receive focus.
    ///
    /// If focusability is removed from the currently focused node, focus is
    /// blurred and blur listeners are dispatched.
    pub fn set_focusable(&self, node: NodeId, focusable: bool) -> Result<()> {
        self.ensure_focus_node_exists(node)?;

        if focusable {
            lock::mutex(&self.inner.focusable_nodes).insert(node);
        } else {
            lock::mutex(&self.inner.focusable_nodes).remove(&node);
            if self.focused() == Some(node) {
                self.blur();
            }
        }

        // Nothing here changes how the node paints, so this schedules a frame that draws
        // the same cells. It is scheduled anyway so the change is *observable*: a document
        // that never renders never fires `on_post_frame`, and an inspector polling on that
        // would report stale focusability for as long as nothing else happened to move.
        // `set_attr` makes the same trade for the same reason.
        self.request_frame();
        Ok(())
    }

    /// Return whether a node can receive focus.
    ///
    /// # Errors
    ///
    /// Returns an error if `node` does not exist in this document.
    pub fn is_focusable(&self, node: NodeId) -> Result<bool> {
        self.ensure_focus_node_exists(node)?;
        Ok(lock::mutex(&self.inner.focusable_nodes).contains(&node))
    }

    /// Set whether Tab and Shift-Tab stop on a focusable node. Every node is a tab stop until
    /// this says otherwise.
    ///
    /// A node that is not one still takes focus from the pointer, from arrow navigation, and
    /// from [`focus`](Self::focus). That is how a composite control stays one stop in tab order
    /// while each of its items can be hovered: only the item that should receive Tab is a stop.
    ///
    /// # Errors
    ///
    /// Returns an error if `node` does not exist in this document.
    pub fn set_tab_stop(&self, node: NodeId, tab_stop: bool) -> Result<()> {
        self.ensure_focus_node_exists(node)?;
        let mut skipped = lock::mutex(&self.inner.skipped_by_tab);
        if tab_stop {
            skipped.remove(&node);
        } else {
            skipped.insert(node);
        }
        Ok(())
    }

    /// Return whether Tab and Shift-Tab stop on a node, focusable or not.
    ///
    /// # Errors
    ///
    /// Returns an error if `node` does not exist in this document.
    pub fn is_tab_stop(&self, node: NodeId) -> Result<bool> {
        self.ensure_focus_node_exists(node)?;
        Ok(!lock::mutex(&self.inner.skipped_by_tab).contains(&node))
    }

    /// Move focus to a focusable node.
    ///
    /// Dispatches blur listeners for the previously focused node, followed by
    /// focus listeners for `node`. Calling this for the already-focused node is
    /// a no-op.
    ///
    /// # Errors
    ///
    /// Returns an error if `node` does not exist in this document, is not focusable, or
    /// is effectively disabled.
    pub fn focus(&self, node: NodeId) -> Result<()> {
        self.ensure_focus_node_exists(node)?;
        if !self.can_focus(node) {
            return Err(TuidomError::NodeNotFocusable { id: node });
        }

        let hidden = self.hidden_focus_contexts();
        let previous = {
            let mut contexts = lock::mutex(&self.inner.focus_contexts);
            let active = contexts.active_mut(&hidden);
            if active.focused == Some(node) {
                return Ok(());
            }
            active.focused.replace(node)
        };

        self.transition_focus(previous, Some(node))
    }

    /// Clear the current focus, if any.
    ///
    /// Dispatches blur listeners for the previously focused node.
    pub fn blur(&self) {
        let hidden = self.hidden_focus_contexts();
        let previous = lock::mutex(&self.inner.focus_contexts)
            .active_mut(&hidden)
            .focused
            .take();
        if let Err(err) = self.transition_focus(previous, None) {
            tracing::error!("failed to refresh focus style after blur: {err}");
        }
    }

    /// Focus the first focusable node in the active focus context, in DOM order, and return it.
    ///
    /// Disabled and hidden subtrees and nodes that are not tab stops are skipped, as tab order
    /// skips them. This is where
    /// [`push_focus_context`](Self::push_focus_context) puts focus, for a context whose content
    /// was added after it opened. Returns `None`, leaving focus alone, if nothing in the context
    /// can take focus.
    ///
    /// # Errors
    ///
    /// Returns an error if focusing the node fails.
    pub fn focus_first(&self) -> Result<Option<NodeId>> {
        let Some(first) = self.focusable_in_dom_order().first().copied() else {
            return Ok(None);
        };
        self.focus(first)?;
        Ok(Some(first))
    }

    /// Return the currently focused node, if one exists.
    ///
    /// Focus is scoped to the active focus context, so this is the focused node *within* an
    /// open modal-like context, not a document-wide value.
    pub fn focused(&self) -> Option<NodeId> {
        let hidden = self.hidden_focus_contexts();
        lock::mutex(&self.inner.focus_contexts)
            .active(&hidden)
            .focused
    }

    /// Replace the document-level focus key bindings.
    pub fn set_focus_keys(&self, keys: FocusKeys) {
        *lock::mutex(&self.inner.focus_keys) = keys;
    }

    /// Return the document-level focus key bindings.
    pub fn focus_keys(&self) -> FocusKeys {
        lock::mutex(&self.inner.focus_keys).clone()
    }

    /// Set the style merged into a node's resolved style while it is focused.
    ///
    /// Unset properties do not override the node's base style. Inherited
    /// properties resolve from the focused node's parent, matching normal style
    /// inheritance semantics.
    pub fn set_focus_style(&self, node: NodeId, style: &Style) -> Result<()> {
        self.ensure_focus_node_exists(node)?;
        lock::mutex(&self.inner.pseudo_styles)
            .entry(node)
            .or_default()
            .focus = Some(style.clone());
        if self.focused() == Some(node) {
            self.refresh_focus_style_effect(node)?;
            self.request_frame();
        }
        Ok(())
    }

    /// Clear a node's focus style.
    ///
    /// # Errors
    ///
    /// Returns an error if `node` does not exist in this document.
    pub fn clear_focus_style(&self, node: NodeId) -> Result<()> {
        self.ensure_focus_node_exists(node)?;
        self.clear_pseudo_style(node, |pseudo| pseudo.focus = None);
        if self.focused() == Some(node) {
            self.refresh_focus_style_effect(node)?;
            self.request_frame();
        }
        Ok(())
    }

    pub(crate) fn apply_focus_default_action(&self, code: KeyCode, modifiers: KeyModifiers) {
        let Some(action) = self.focus_action_for_key(code, modifiers) else {
            return;
        };

        match action {
            FocusAction::Next => self.focus_next(),
            FocusAction::Previous => self.focus_previous(),
            FocusAction::Up => self.focus_spatial(Direction::Up),
            FocusAction::Down => self.focus_spatial(Direction::Down),
            FocusAction::Left => self.focus_spatial(Direction::Left),
            FocusAction::Right => self.focus_spatial(Direction::Right),
            FocusAction::Blur => self.blur(),
        }
    }

    pub(crate) fn focus_target_from_hit(&self, hit: NodeId) -> Option<NodeId> {
        // A disabled or inert node swallows the interaction instead of handing it to an
        // interactive ancestor, matching how those targets drop events.
        if self.blocks_interaction(hit) {
            return None;
        }

        let focusable = lock::mutex(&self.inner.focusable_nodes).clone();
        let mut current = Some(hit);
        while let Some(node) = current {
            if focusable.contains(&node) && self.inner.nodes.contains_key(&node) {
                return Some(node);
            }
            current = self.get_parent(node);
        }
        None
    }

    /// Whether a node is allowed to take focus right now.
    pub(super) fn can_focus(&self, node: NodeId) -> bool {
        if !self.inner.nodes.contains_key(&node) {
            return false;
        }
        // Scoped rather than chained: resolving styles below would otherwise hold this
        // lock across the whole ancestor walk.
        if !lock::mutex(&self.inner.focusable_nodes).contains(&node) {
            return false;
        }
        !self.blocks_interaction(node) && !self.is_effectively_hidden(node)
    }

    /// Whether a node is hidden, either by its own `display` or by an ancestor's.
    ///
    /// Hiding prunes a subtree at the ancestor, so a descendant of a hidden node still
    /// resolves `Display::Flex` itself — this has to walk up rather than read one style,
    /// the same way [`Document::is_effectively_disabled`] does.
    pub(super) fn is_effectively_hidden(&self, node: NodeId) -> bool {
        let _tree_guard = lock::rw_read(&self.inner.tree_mutation);
        self.is_effectively_hidden_unlocked(node)
    }

    pub(super) fn is_effectively_hidden_unlocked(&self, node: NodeId) -> bool {
        let mut current = Some(node);
        while let Some(id) = current {
            if self
                .resolved_style_unlocked(id)
                .is_ok_and(|resolved| resolved.display == Display::None)
            {
                return true;
            }
            current = self.get_parent_unlocked(id);
        }
        false
    }

    /// Settle focus after a change that may have hidden or shown part of the tree: move it if
    /// the change hid or showed a focus context's node, then blur the focused node if the
    /// change hid it.
    ///
    /// Without this, hiding the screen a user is typing in strands focus on an invisible node
    /// and keys keep routing to it. A change at `changed` can only hide nodes in its own
    /// subtree, so the parent walk dismisses the common case before any style is resolved.
    pub(super) fn settle_focus_if_hidden(&self, changed: NodeId) {
        self.settle_active_focus_context();
        let Some(focused) = self.focused() else {
            return;
        };
        if !self.is_self_or_descendant(changed, focused) {
            return;
        }
        if self.is_effectively_hidden(focused) {
            self.blur();
        }
    }

    /// Move focus from `previous` to `next`, refreshing both styles and dispatching blur
    /// before focus.
    ///
    /// Callers update the focus context stack first; this settles the side effects, so
    /// context pushes and pops share one focus-change path with plain `focus`/`blur`.
    pub(super) fn transition_focus(
        &self,
        previous: Option<NodeId>,
        next: Option<NodeId>,
    ) -> Result<()> {
        if previous == next {
            return Ok(());
        }

        self.restart_cursor_blink(next);
        if let Some(previous) = previous {
            self.refresh_focus_style_effect(previous)?;
            self.dispatch_blur_to(previous);
        }
        if let Some(next) = next {
            self.refresh_focus_style_effect(next)?;
            self.dispatch_focus_to(next);
        }

        self.request_frame();
        Ok(())
    }

    /// Drop one pseudo-style, discarding the entry once no pseudo-style remains.
    pub(super) fn clear_pseudo_style(&self, node: NodeId, clear: impl FnOnce(&mut PseudoStyles)) {
        let mut pseudo_styles = lock::mutex(&self.inner.pseudo_styles);
        let Some(pseudo) = pseudo_styles.get_mut(&node) else {
            return;
        };
        clear(pseudo);
        if pseudo.is_empty() {
            pseudo_styles.remove(&node);
        }
    }

    pub(super) fn remove_focus_side_state(&self, node: NodeId) {
        lock::mutex(&self.inner.focusable_nodes).remove(&node);
        lock::mutex(&self.inner.skipped_by_tab).remove(&node);
        lock::mutex(&self.inner.pseudo_styles).remove(&node);

        let removed_active = {
            let mut active = lock::mutex(&self.inner.active_node);
            if *active == Some(node) {
                *active = None;
                true
            } else {
                false
            }
        };

        let hidden = self.hidden_focus_contexts();
        let removed_focus = {
            let mut contexts = lock::mutex(&self.inner.focus_contexts);
            let was_focused = contexts.active(&hidden).focused == Some(node);
            // An outer context may still remember this node as its focus, so clear every
            // level rather than only the active one.
            for context in contexts.iter_mut() {
                if context.focused == Some(node) {
                    context.focused = None;
                }
            }
            was_focused
        };

        if removed_focus {
            self.end_cursor_blink();
        }
        if removed_focus || removed_active {
            self.request_frame();
        }
    }

    pub(super) fn ensure_focus_node_exists(&self, node: NodeId) -> Result<()> {
        if self.inner.nodes.contains_key(&node) {
            Ok(())
        } else {
            Err(TuidomError::NodeNotFound { id: node })
        }
    }

    fn refresh_focus_style_effect(&self, node: NodeId) -> Result<()> {
        if !self.inner.nodes.contains_key(&node) {
            return Ok(());
        }
        // The cache still holds the pre-change merged style; capturing it before
        // invalidating lets the animation driver diff the focus change like any
        // other style change.
        let old_resolved = self.resolved_base_style(node)?;
        self.invalidate_resolved_style(node);
        self.sync_layout_subtree_styles(node)?;
        self.signal_animation(node, &old_resolved)
    }

    fn focus_action_for_key(&self, code: KeyCode, modifiers: KeyModifiers) -> Option<FocusAction> {
        // Modifiers must match exactly, so a binding on Tab does not also fire for
        // Ctrl+Tab and shadow whatever downstream meant that chord to do.
        let binding = (code, modifiers);
        let keys = self.focus_keys();
        if keys.next.contains(&binding) {
            Some(FocusAction::Next)
        } else if keys.previous.contains(&binding) {
            Some(FocusAction::Previous)
        } else if keys.up.contains(&binding) {
            Some(FocusAction::Up)
        } else if keys.down.contains(&binding) {
            Some(FocusAction::Down)
        } else if keys.left.contains(&binding) {
            Some(FocusAction::Left)
        } else if keys.right.contains(&binding) {
            Some(FocusAction::Right)
        } else if keys.blur.contains(&binding) {
            Some(FocusAction::Blur)
        } else {
            None
        }
    }

    fn focus_next(&self) {
        let current = self.focused();
        let focusable = self.tab_order(current);
        let Some(next) = next_focus_target(current, &focusable) else {
            return;
        };
        self.focus_and_reveal(next);
    }

    fn focus_previous(&self) {
        let current = self.focused();
        let focusable = self.tab_order(current);
        let Some(previous) = previous_focus_target(current, &focusable) else {
            return;
        };
        self.focus_and_reveal(previous);
    }

    /// Tab stops in DOM order, scoped to the active focus context.
    ///
    /// Walking from the context node rather than the document root is what keeps tab order
    /// inside an open modal-like context — no filtering pass is needed.
    pub(super) fn focusable_in_dom_order(&self) -> Vec<NodeId> {
        self.tab_order(None)
    }

    /// Tab stops in DOM order, plus `from` when it is focusable, so Tab leaving a node that is
    /// not a stop moves on from where that node sits.
    fn tab_order(&self, from: Option<NodeId>) -> Vec<NodeId> {
        let mut focusable = lock::mutex(&self.inner.focusable_nodes).clone();
        for skipped in lock::mutex(&self.inner.skipped_by_tab).iter() {
            if Some(*skipped) != from {
                focusable.remove(skipped);
            }
        }
        let mut nodes = Vec::new();
        self.collect_focusable_in_dom_order(self.active_focus_context(), &focusable, &mut nodes);
        // A scroll container with a stop inside is passed over: its content scrolls into view as
        // Tab reaches it, so the container's own stop would only add a press. In DOM order, a
        // stop inside it is the next one.
        nodes
            .iter()
            .enumerate()
            .filter(|&(index, &node)| {
                Some(node) == from
                    || !self.scrolls_on_either_axis(node)
                    || !nodes
                        .get(index + 1)
                        .is_some_and(|&next| self.is_descendant_of(next, node))
            })
            .map(|(_, &node)| node)
            .collect()
    }

    fn scrolls_on_either_axis(&self, node: NodeId) -> bool {
        self.resolved_style(node).is_ok_and(|resolved| {
            resolved.overflow_x == Overflow::Scroll || resolved.overflow_y == Overflow::Scroll
        })
    }

    fn collect_focusable_in_dom_order(
        &self,
        node: NodeId,
        focusable: &NodeSet,
        nodes: &mut Vec<NodeId>,
    ) {
        // A disabled node disables its whole subtree, so prune instead of descending.
        if lock::mutex(&self.inner.disabled_nodes).contains(&node) {
            return;
        }

        // A hidden node hides its whole subtree too. Spatial navigation already skips these
        // because they have no layout rect; without this, tab would disagree and walk into
        // controls that are not on screen.
        if self
            .resolved_style(node)
            .is_ok_and(|resolved| resolved.display == Display::None)
        {
            return;
        }

        if focusable.contains(&node) && self.inner.nodes.contains_key(&node) {
            nodes.push(node);
        }

        for child in self.get_children(node) {
            self.collect_focusable_in_dom_order(child, focusable, nodes);
        }
    }

    fn focus_spatial(&self, direction: Direction) {
        let Some(current) = self.focused() else {
            return;
        };
        let Some(next) = self.spatial_focus_target(current, direction) else {
            return;
        };
        self.focus_and_reveal(next);
    }

    /// Focus `node` for a keyboard default action and scroll it into view.
    fn focus_and_reveal(&self, node: NodeId) {
        if let Err(err) = self.focus(node) {
            tracing::error!("focus default action failed: {err}");
            return;
        }
        if let Err(err) = self.scroll_into_view(node) {
            tracing::error!("scrolling the focused node into view failed: {err}");
        }
    }

    /// The nearest focusable node from `current` in `direction`, among the nodes painted and
    /// those only scrolled out of a scroll container, which focusing it scrolls back into view.
    fn spatial_focus_target(&self, current: NodeId, direction: Direction) -> Option<NodeId> {
        let focusable = lock::mutex(&self.inner.focusable_nodes).clone();
        let entries = paint_order(self);
        let painted: NodeSet = entries.iter().map(|entry| entry.id).collect();
        let scrolled_out = focusable
            .iter()
            .filter(|node| !painted.contains(node))
            .filter_map(|&node| Some((node, self.scrolled_out_rect(node, &painted)?)));
        // Painted nodes rank by paint order; one scrolled out ranks below them all.
        let candidates: Vec<(NodeId, LayoutRect, usize)> = entries
            .iter()
            .enumerate()
            .map(|(rank, entry)| (entry.id, entry.layout, rank + 1))
            .chain(scrolled_out.map(|(node, rect)| (node, rect, 0)))
            .collect();
        let current_layout = candidates
            .iter()
            .find(|(node, _, _)| *node == current)
            .map(|(_, rect, _)| *rect)?;

        candidates
            .into_iter()
            .filter(|(node, rect, _)| {
                *node != current
                    && focusable.contains(node)
                    && rect.width > 0
                    && rect.height > 0
                    && !self.blocks_interaction(*node)
            })
            .filter_map(|(node, rect, paint_rank)| {
                let distance = directional_distance(current_layout, rect, direction)?;
                Some(FocusCandidate {
                    node,
                    distance,
                    paint_rank,
                })
            })
            .min_by(|left, right| left.cmp_for_focus(right))
            .map(|candidate| candidate.node)
    }

    /// Where `node` sits on screen, by its layout and every ancestor's scroll offset, when it
    /// is not painted only because a scroll container scrolled it out: its nearest painted
    /// ancestor scrolls, and nothing between them hides it or clips without scrolling.
    fn scrolled_out_rect(&self, node: NodeId, painted: &NodeSet) -> Option<LayoutRect> {
        let rect = self.get_node(node)?.layout?.rect;
        let (mut dx, mut dy) = (0i64, 0i64);
        let mut below_painted = true;
        let mut ancestor = self.get_parent(node);
        while let Some(current) = ancestor {
            ancestor = self.get_parent(current);
            let offset = self.scroll_offset(current);
            dx += i64::from(offset.x);
            dy += i64::from(offset.y);
            if !below_painted {
                continue;
            }
            let resolved = self.resolved_style(current).ok()?;
            if resolved.display == Display::None || resolved.opacity <= 0.0 {
                return None;
            }
            let scrolls =
                resolved.overflow_x == Overflow::Scroll || resolved.overflow_y == Overflow::Scroll;
            if painted.contains(&current) {
                if !scrolls {
                    return None;
                }
                below_painted = false;
            } else if !scrolls
                && (resolved.overflow_x == Overflow::Clip || resolved.overflow_y == Overflow::Clip)
            {
                return None;
            }
        }
        if below_painted {
            return None;
        }
        let shift = |position: i32, by: i64| {
            (i64::from(position) - by).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
        };
        Some(LayoutRect {
            x: shift(rect.x, dx),
            y: shift(rect.y, dy),
            ..rect
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FocusAction {
    Next,
    Previous,
    Up,
    Down,
    Left,
    Right,
    Blur,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Direction {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FocusCandidate {
    node: NodeId,
    distance: (i64, i64),
    paint_rank: usize,
}

impl FocusCandidate {
    fn cmp_for_focus(&self, other: &Self) -> std::cmp::Ordering {
        self.distance
            .cmp(&other.distance)
            .then_with(|| other.paint_rank.cmp(&self.paint_rank))
    }
}

fn next_focus_target(current: Option<NodeId>, focusable: &[NodeId]) -> Option<NodeId> {
    match current {
        None => focusable.first().copied(),
        Some(current) => {
            let index = focusable.iter().position(|node| *node == current)?;
            focusable.get(index + 1).copied()
        }
    }
}

fn previous_focus_target(current: Option<NodeId>, focusable: &[NodeId]) -> Option<NodeId> {
    match current {
        None => focusable.last().copied(),
        Some(current) => {
            let index = focusable.iter().position(|node| *node == current)?;
            index
                .checked_sub(1)
                .and_then(|index| focusable.get(index).copied())
        }
    }
}

fn directional_distance(
    current: LayoutRect,
    candidate: LayoutRect,
    direction: Direction,
) -> Option<(i64, i64)> {
    let current_edges = RectEdges::from_layout(current);
    let candidate_edges = RectEdges::from_layout(candidate);

    match direction {
        Direction::Up => {
            if candidate_edges.bottom > current_edges.top {
                return None;
            }
            Some((
                current_edges.top - candidate_edges.bottom,
                center_distance(current_edges.center_x, candidate_edges.center_x),
            ))
        }
        Direction::Down => {
            if candidate_edges.top < current_edges.bottom {
                return None;
            }
            Some((
                candidate_edges.top - current_edges.bottom,
                center_distance(current_edges.center_x, candidate_edges.center_x),
            ))
        }
        Direction::Left => {
            if candidate_edges.right > current_edges.left {
                return None;
            }
            Some((
                current_edges.left - candidate_edges.right,
                center_distance(current_edges.center_y, candidate_edges.center_y),
            ))
        }
        Direction::Right => {
            if candidate_edges.left < current_edges.right {
                return None;
            }
            Some((
                candidate_edges.left - current_edges.right,
                center_distance(current_edges.center_y, candidate_edges.center_y),
            ))
        }
    }
}

fn center_distance(left: i64, right: i64) -> i64 {
    (left - right).abs()
}

#[derive(Debug, Clone, Copy)]
struct RectEdges {
    left: i64,
    right: i64,
    top: i64,
    bottom: i64,
    center_x: i64,
    center_y: i64,
}

impl RectEdges {
    fn from_layout(layout: LayoutRect) -> Self {
        let left = i64::from(layout.x);
        let top = i64::from(layout.y);
        let right = left + i64::from(layout.width);
        let bottom = top + i64::from(layout.height);
        Self {
            left,
            right,
            top,
            bottom,
            center_x: left + i64::from(layout.width) / 2,
            center_y: top + i64::from(layout.height) / 2,
        }
    }
}
