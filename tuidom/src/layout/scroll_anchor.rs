//! Scroll anchoring: a `scroll_anchor` container keeps the first child it showed at the same row
//! across a relayout, by moving its vertical offset by however far that child moved.

use crate::document::Document;
use crate::id::{NodeId, NodeMap};
use crate::node::{NodeLayout, ScrollOffset};
use crate::style::Position;

use super::VisibleTree;

/// A container's anchor child and where it was before the relayout.
#[derive(Debug, Clone, Copy)]
pub(super) struct ScrollAnchor {
    pub container: NodeId,
    child: NodeId,
    /// The child's top relative to the container's, in the layout being replaced.
    top: i32,
    offset: u16,
}

impl ScrollAnchor {
    /// The anchor of each container, from the layout `snapshot` still holds and the offsets as
    /// they are now, so a scroll since that layout counts.
    ///
    /// A container at offset zero, with a scroll request pending, or not in the snapshot (hidden
    /// at the last layout) gets none. Only children laid out in the snapshot can be picked, so a
    /// removed anchor gives way to the next child that was on screen.
    pub fn pick(
        doc: &Document,
        containers: &[NodeId],
        tree: &VisibleTree,
        offsets: &NodeMap<ScrollOffset>,
        snapshot: &NodeMap<NodeLayout>,
        requests: &NodeMap<ScrollOffset>,
    ) -> Vec<Self> {
        containers
            .iter()
            .filter_map(|&container| {
                let offset = offsets.get(&container).map_or(0, |offset| offset.y);
                if offset == 0 || requests.contains_key(&container) {
                    return None;
                }
                let rect = snapshot.get(&container)?.rect;
                let resolved = doc.resolved_style_unlocked(container).ok()?;
                let view_top = rect.padding_box(&resolved).y - rect.y + i32::from(offset);
                tree.children(container).iter().find_map(|&child| {
                    let child_rect = snapshot.get(&child)?.rect;
                    let in_flow = doc
                        .resolved_style_unlocked(child)
                        .is_ok_and(|style| style.position == Position::Flow);
                    let top = child_rect.y - rect.y;
                    (in_flow && top + i32::from(child_rect.height) > view_top).then_some(Self {
                        container,
                        child,
                        top,
                        offset,
                    })
                })
            })
            .collect()
    }

    /// The offset that draws the anchor at its old row in the new layout `snapshot`, clamped to
    /// the container's new range. `None` when either is no longer laid out.
    pub fn offset(&self, snapshot: &NodeMap<NodeLayout>) -> Option<u16> {
        let container = snapshot.get(&self.container)?;
        let child = snapshot.get(&self.child)?;
        let moved = child.rect.y - container.rect.y - self.top;
        let held = (i32::from(self.offset) + moved).clamp(0, i32::from(container.max_scroll_y));
        u16::try_from(held).ok()
    }
}
