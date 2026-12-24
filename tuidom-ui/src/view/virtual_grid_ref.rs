use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};

use tuidom::virtualize::Window;
use tuidom::{Document, NodeId};

use super::virtual_grid::GridState;
use super::virtual_ref::into_view;
use super::{fmt_by_signal, lock};
use crate::runtime::{Signal, state, untracked};

/// A handle to a mounted [`virtual_grid`](crate::virtual_grid), for scrolling a row or column
/// into view and reading which columns it holds.
///
/// Create one with [`virtual_grid_ref`] and bind it with
/// [`VirtualGrid::grid_ref`](crate::VirtualGrid::grid_ref). It holds the grid while the grid is
/// mounted and is empty otherwise; on an empty ref the scrolls do nothing and the reads return
/// `None`.
///
/// Two refs are equal when they are the same ref, whatever grid it holds, so a prop holding one,
/// such as an `Option<VirtualGridRef>`, can be kept in sync like any other.
#[derive(Clone, Copy)]
pub struct VirtualGridRef {
    slot: Signal<Option<Bound>>,
}

impl fmt::Debug for VirtualGridRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt_by_signal(f, "VirtualGridRef", &self.slot)
    }
}

impl PartialEq for VirtualGridRef {
    fn eq(&self, other: &Self) -> bool {
        self.slot == other.slot
    }
}

impl Eq for VirtualGridRef {}

impl Hash for VirtualGridRef {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.slot.hash(state);
    }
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
pub(super) enum Axis {
    Rows,
    Columns,
}

/// Create an empty [`VirtualGridRef`], owned by the current scope.
#[must_use = "a ref does nothing until a grid binds it"]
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
    /// past the last row. A row past the last is kept for the grid's next row count change, as
    /// [`VirtualListRef::scroll_into_view`](crate::VirtualListRef::scroll_into_view) keeps an
    /// item.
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
        scroll_cells_into_view(&doc, container, &state, axis, index, true)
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

/// Scroll a grid's `container` to show row or column `index`, as
/// [`VirtualGridRef::scroll_row_into_view`] describes, keeping a row past the last for the next
/// row count change while `keep`.
pub(super) fn scroll_cells_into_view(
    doc: &Document,
    container: NodeId,
    state: &Mutex<GridState>,
    axis: Axis,
    index: usize,
    keep: bool,
) -> bool {
    let Some(scrollport) = doc
        .node(container)
        .and_then(|node| node.layout)
        .map(|layout| layout.scrollport)
    else {
        return false;
    };
    let span = {
        let mut st = lock(state);
        let virt = match axis {
            Axis::Rows => &st.rows,
            Axis::Columns => &st.columns,
        };
        if index >= virt.count() {
            if keep && matches!(axis, Axis::Rows) {
                st.pending_row = Some(index);
            }
            return false;
        }
        let span = virt.offset_of(index)..virt.offset_of(index + 1);
        if matches!(axis, Axis::Rows) {
            st.pending_row = None;
        }
        span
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
