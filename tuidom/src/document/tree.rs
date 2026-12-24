use std::collections::HashSet;

use crate::document::Document;
use crate::error::{Result, TuidomError};
use crate::id::NodeId;
use crate::lock;
use crate::node::NodeKind;

impl Document {
    /// Append a child to the end of `parent`'s children list.
    ///
    /// If `child` already has a parent, it is detached from that parent first.
    /// Only a Box takes children.
    ///
    /// # Errors
    ///
    /// Returns an error if `parent` or `child` does not exist, if the operation
    /// would create a cycle, or
    /// [`NodeCannotHaveChildren`](TuidomError::NodeCannotHaveChildren) if
    /// `parent` is not a Box.
    pub fn append_child(&self, parent: NodeId, child: NodeId) -> Result<()> {
        self.insert_child(parent, child, None)
    }

    /// Insert `child` into `parent`'s children list before `before_sibling`.
    ///
    /// If `child` already has a parent, it is detached from that parent first.
    /// Inserting a child of `parent` before itself leaves the order as it is.
    ///
    /// # Errors
    ///
    /// Returns an error if `parent`, `child` or `before_sibling` does not
    /// exist, if the operation would create a cycle,
    /// [`NodeCannotHaveChildren`](TuidomError::NodeCannotHaveChildren) if
    /// `parent` is not a Box, or [`NotAChild`](TuidomError::NotAChild) if
    /// `before_sibling` is not a child of `parent`. The tree is not changed
    /// then.
    pub fn insert_before(
        &self,
        parent: NodeId,
        child: NodeId,
        before_sibling: NodeId,
    ) -> Result<()> {
        self.insert_child(parent, child, Some(before_sibling))
    }

    /// Delete the node `id` and its entire subtree, whether or not it is attached to a
    /// parent. Their ids are dead afterwards, and everything the document kept for them,
    /// listeners and runtime state included, is freed.
    ///
    /// # Errors
    ///
    /// Returns [`NodeNotFound`](TuidomError::NodeNotFound) if `id` does not exist, or
    /// [`CannotRemoveRoot`](TuidomError::CannotRemoveRoot) if it is the root.
    pub fn remove_node(&self, id: NodeId) -> Result<()> {
        let tree_guard = lock::rw_write(&self.inner.tree_mutation);
        self.ensure_node_exists(id)?;
        if id == self.root() {
            return Err(TuidomError::CannotRemoveRoot { id });
        }

        let parent = self.detach_from_current_parent(id);
        self.remove_subtree(id);
        let parent = parent.filter(|parent| self.inner.nodes.contains_key(parent));
        drop(tree_guard);

        if let Some(parent) = parent {
            self.sync_layout_children(parent);
        }

        // Focus and selection handlers may touch the tree, so both settle only once the
        // tree lock is released, and after layout: a handler may remove the parent.
        self.settle_focus_contexts();
        self.settle_selection();
        self.request_frame();
        Ok(())
    }

    fn insert_child(
        &self,
        parent: NodeId,
        child: NodeId,
        before_sibling: Option<NodeId>,
    ) -> Result<()> {
        let tree_guard = lock::rw_write(&self.inner.tree_mutation);
        self.validate_reparent(parent, child)?;
        if let Some(before_sibling) = before_sibling {
            self.ensure_child_of(parent, before_sibling)?;
            if before_sibling == child {
                return Ok(());
            }
        }

        let old_parent = self.detach_from_current_parent(child);
        self.insert_child_reference(parent, child, before_sibling)?;
        self.set_parent(child, parent)?;

        drop(tree_guard);

        if let Some(old_parent) = old_parent {
            self.sync_layout_children(old_parent);
        }
        self.sync_layout_children(parent);
        self.invalidate_resolved_style(child);
        self.sync_layout_subtree_styles(child)?;
        // A subtree moved under a hidden parent hides with it.
        self.settle_focus_if_hidden(child);
        self.request_frame();
        Ok(())
    }

    fn validate_reparent(&self, parent: NodeId, child: NodeId) -> Result<()> {
        self.ensure_node_exists(parent)?;
        self.ensure_node_exists(child)?;

        if child == self.root() {
            return Err(TuidomError::CannotReparentRoot { id: child });
        }

        if parent == child || self.is_descendant_of_unlocked(parent, child) {
            return Err(TuidomError::TreeCycle { parent, child });
        }

        // Every other kind is sized through taffy's measure function, which taffy only calls
        // for nodes without children.
        let takes_children = self
            .inner
            .nodes
            .get(&parent)
            .is_none_or(|data| match data.kind {
                NodeKind::Box => true,
                NodeKind::Text { .. }
                | NodeKind::Input { .. }
                | NodeKind::Frames { .. }
                | NodeKind::Canvas { .. }
                | NodeKind::Image { .. } => false,
            });
        if !takes_children {
            return Err(TuidomError::NodeCannotHaveChildren { id: parent });
        }

        Ok(())
    }

    fn ensure_node_exists(&self, id: NodeId) -> Result<()> {
        if self.inner.nodes.contains_key(&id) {
            Ok(())
        } else {
            Err(TuidomError::NodeNotFound { id })
        }
    }

    fn ensure_child_of(&self, parent: NodeId, child: NodeId) -> Result<()> {
        self.ensure_node_exists(child)?;
        if self.parent_unlocked(child) == Some(parent) {
            Ok(())
        } else {
            Err(TuidomError::NotAChild { parent, child })
        }
    }

    fn detach_from_current_parent(&self, child: NodeId) -> Option<NodeId> {
        let old_parent = self.parent_unlocked(child);
        if let Some(old_parent) = old_parent
            && let Some(mut old_parent_data) = self.inner.nodes.get_mut(&old_parent)
        {
            old_parent_data.children.retain(|&c| c != child);
        }
        old_parent
    }

    fn insert_child_reference(
        &self,
        parent: NodeId,
        child: NodeId,
        before_sibling: Option<NodeId>,
    ) -> Result<()> {
        let Some(mut parent_data) = self.inner.nodes.get_mut(&parent) else {
            return Err(TuidomError::NodeNotFound { id: parent });
        };

        parent_data.children.retain(|&c| c != child);

        if let Some(before_sibling) = before_sibling
            && let Some(pos) = parent_data
                .children
                .iter()
                .position(|&c| c == before_sibling)
        {
            parent_data.children.insert(pos, child);
        } else {
            parent_data.children.push(child);
        }

        Ok(())
    }

    fn set_parent(&self, child: NodeId, parent: NodeId) -> Result<()> {
        let Some(mut child_data) = self.inner.nodes.get_mut(&child) else {
            return Err(TuidomError::NodeNotFound { id: child });
        };

        child_data.parent = Some(parent);
        Ok(())
    }

    // ------------------------------------------------------------------
    // Tree queries
    // ------------------------------------------------------------------

    /// Get the parent of a node, if any.
    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        let _tree_guard = lock::rw_read(&self.inner.tree_mutation);
        self.parent_unlocked(id)
    }

    pub(super) fn parent_unlocked(&self, id: NodeId) -> Option<NodeId> {
        self.inner.nodes.get(&id).and_then(|r| r.parent)
    }

    /// Get the children of a node.
    ///
    /// Returns an empty vector if the node does not exist.
    pub fn children(&self, id: NodeId) -> Vec<NodeId> {
        let _tree_guard = lock::rw_read(&self.inner.tree_mutation);
        self.children_unlocked(id)
    }

    /// Replace `out` with the children of a node, reusing its capacity.
    pub(crate) fn children_into(&self, id: NodeId, out: &mut Vec<NodeId>) {
        let _tree_guard = lock::rw_read(&self.inner.tree_mutation);
        self.children_into_unlocked(id, out);
    }

    pub(crate) fn children_into_unlocked(&self, id: NodeId, out: &mut Vec<NodeId>) {
        out.clear();
        if let Some(node) = self.inner.nodes.get(&id) {
            out.extend_from_slice(&node.children);
        }
    }

    pub(crate) fn children_unlocked(&self, id: NodeId) -> Vec<NodeId> {
        self.inner
            .nodes
            .get(&id)
            .map(|r| r.children.clone())
            .unwrap_or_default()
    }

    /// Number of nodes alive in this document.
    ///
    /// Counts every node in the arena — the permanent root, everything attached under it,
    /// and any node created but not yet appended to a parent. A node created and never
    /// attached is still allocated and still costs memory, so it counts.
    ///
    /// This is a *live* count, unlike the `nodes_allocated` figure in the document's
    /// `Debug` output: [`remove_node`](Self::remove_node) destroys its subtree, so this falls,
    /// while the allocation counter is monotonic and never does.
    ///
    /// Reading it takes a read lock on each arena shard, so — like anything touching the
    /// arena — it must not be called from inside a held node guard. Ordinary code is
    /// nowhere near that; the constraint matters to engine internals, which is why
    /// `Debug` reports allocations instead of calling this.
    pub fn node_count(&self) -> usize {
        self.inner.nodes.len()
    }

    /// Check whether `id` is a descendant of `ancestor`.
    pub fn is_descendant_of(&self, id: NodeId, ancestor: NodeId) -> bool {
        let _tree_guard = lock::rw_read(&self.inner.tree_mutation);
        self.is_descendant_of_unlocked(id, ancestor)
    }

    fn is_descendant_of_unlocked(&self, id: NodeId, ancestor: NodeId) -> bool {
        if id == ancestor {
            return false;
        }

        let mut seen = HashSet::new();
        let mut current = id;
        while let Some(parent) = self.parent_unlocked(current) {
            if parent == ancestor {
                return true;
            }
            if !seen.insert(parent) {
                return false;
            }
            current = parent;
        }

        false
    }

    /// Remove a node and its entire subtree from the arena.
    fn remove_subtree(&self, id: NodeId) {
        if id == self.root() {
            return;
        }

        let children = self.children_unlocked(id);
        for child in children {
            self.remove_subtree(child);
        }

        self.remove_node_side_state(id);
        self.inner.nodes.remove(&id);
    }
}
