use std::sync::{Arc, Mutex};

use tuidom::virtualize::Window;
use tuidom::{Document, NodeId};

use super::lock;
use super::virtual_grid::GridState;
use super::virtual_ref::into_view;
use crate::runtime::{Signal, state, untracked};

/// A handle to a mounted [`virtual_grid`](crate::virtual_grid), for scrolling a row or column
/// into view and reading which columns it holds.
///
/// Create one with [`virtual_grid_ref`] and bind it with
/// [`VirtualGrid::grid_ref`](crate::VirtualGrid::grid_ref). It holds the grid while the grid is
/// mounted and is empty otherwise; on an empty ref the scrolls do nothing and the reads return
/// `None`.
#[derive(Clone, Copy)]
pub struct VirtualGridRef {
    slot: Signal<Option<Bound>>,
}

/// A fresh, empty ref, for an optional prop the caller may leave out.
impl Default for VirtualGridRef {
    fn default() -> Self {
        virtual_grid_ref()
    }
}

#[derive(Clone)]
struct Bound {
    doc: Document,
    container: NodeId,
    state: Arc<Mutex<GridState>>,
    columns: Signal<Window>,
}

// A `NodeId` already names its document, so the container alone decides equality.
impl PartialEq for Bound {
    fn eq(&self, other: &Self) -> bool {
        self.container == other.container
    }
}

/// Which axis a scroll into view moves.
enum Axis {
    Rows,
    Columns,
}

/// Create an empty [`VirtualGridRef`], owned by the current scope.
pub fn virtual_grid_ref() -> VirtualGridRef {
    VirtualGridRef { slot: state(None) }
}

impl VirtualGridRef {
    /// The grid's scroll container, or `None` while no grid holding this ref is mounted.
    pub fn node(&self) -> Option<NodeId> {
        self.bound().map(|bound| bound.container)
    }

    /// The columns the grid holds, with the width of those before and after them, or `None`
    /// while no grid is mounted. Read in a binding, it reruns the binding when the window moves,
    /// so content outside the grid, such as a header, can show the same columns.
    pub fn column_window(&self) -> Option<Window> {
        self.bound()?.columns.try_get()
    }

    /// Scroll the grid the least distance that shows row `index` whole, or its top when it is
    /// taller than the viewport, keeping the sideways offset. Nothing moves when it is already
    /// in view.
    ///
    /// Returns `false` when the ref is empty, the grid has not been laid out yet, or `index` is
    /// past the last row.
    pub fn scroll_row_into_view(&self, index: usize) -> bool {
        self.scroll_into_view(Axis::Rows, index)
    }

    /// Scroll the grid the least distance that shows column `index` whole, or its left edge
    /// when it is wider than the viewport, keeping the vertical offset. Nothing moves when it is
    /// already in view.
    ///
    /// Returns `false` when the ref is empty, the grid has not been laid out yet, or `index` is
    /// past the last column.
    pub fn scroll_column_into_view(&self, index: usize) -> bool {
        self.scroll_into_view(Axis::Columns, index)
    }

    fn scroll_into_view(&self, axis: Axis, index: usize) -> bool {
        let Some(Bound {
            doc,
            container,
            state,
            ..
        }) = untracked(|| self.bound())
        else {
            return false;
        };
        let Some(scrollport) = doc
            .get_node(container)
            .and_then(|node| node.layout)
            .map(|layout| layout.scrollport)
        else {
            return false;
        };
        let span = {
            let st = lock(&state);
            let virt = match axis {
                Axis::Rows => &st.rows,
                Axis::Columns => &st.columns,
            };
            if index >= virt.count() {
                return false;
            }
            virt.offset_of(index)..virt.offset_of(index + 1)
        };
        let offset = doc.scroll_offset(container);
        let target = match axis {
            Axis::Rows => into_view(span, offset.y, scrollport.height).map(|y| (offset.x, y)),
            Axis::Columns => into_view(span, offset.x, scrollport.width).map(|x| (x, offset.y)),
        };
        if let Some((x, y)) = target
            && let Err(err) = doc.scroll_to(container, x, y)
        {
            tracing::warn!(?container, "scroll into view failed: {err}");
        }
        true
    }

    pub(super) fn fill(
        &self,
        doc: &Document,
        container: NodeId,
        state: Arc<Mutex<GridState>>,
        columns: Signal<Window>,
    ) {
        self.slot.set(Some(Bound {
            doc: doc.clone(),
            container,
            state,
            columns,
        }));
    }

    pub(super) fn release(&self, container: NodeId) {
        if untracked(|| self.node()) == Some(container) {
            self.slot.set(None);
        }
    }

    fn bound(&self) -> Option<Bound> {
        self.slot.try_with(Option::clone).flatten()
    }
}
