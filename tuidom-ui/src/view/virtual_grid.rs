use std::fmt;
use std::sync::{Arc, Mutex};

use tuidom::style::{EdgeInsets, FlexDirection, Length, Overflow, Style};
use tuidom::virtualize::{Virtualizer, Window, WindowUpdate};
use tuidom::{Document, NodeId, Result};

use super::virtual_grid_ref::{Axis, VirtualGridRef, scroll_cells_into_view};
use super::{
    Children, ListenerReg, Root, Source, View, ViewKind, VisibleSlice, add_listeners, bind_node,
    boxed, clamp_cells, component, keyed, lock, mount_view, place, register_remove, spacer_style,
    visible_scrollport,
};
use crate::runtime::{Derived, Scope, Signal, batch, derived, effect, state, with_inline_flush};

type CellBuilder = Arc<dyn Fn(usize, usize) -> View + Send + Sync>;
type RowBuilder = Arc<dyn Fn(usize, Children) -> View + Send + Sync>;

/// A virtualized grid: rows of one height and columns of known widths, materializing only the
/// cells in view.
pub(super) struct VirtualGridView {
    /// The container's style, under the forced `flex_direction: Column` and scrolling overflow.
    style: Source<Style>,
    /// The caller's listeners on the container.
    listeners: Vec<ListenerReg>,
    row_height: u16,
    overscan: usize,
    count: Box<dyn Fn() -> usize + Send + Sync>,
    widths: Box<dyn Fn() -> Vec<u16> + Send + Sync>,
    cell: CellBuilder,
    row: Option<RowBuilder>,
    grid_ref: Option<VirtualGridRef>,
}

/// A virtual grid ready to place, from [`virtual_grid`].
///
/// [`style`](VirtualGrid::style) and the `on_*` methods apply to its scroll container, which is
/// the element their docs speak of.
#[must_use = "nothing shows until the grid is mounted"]
pub struct VirtualGrid(VirtualGridView);

impl fmt::Debug for VirtualGrid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VirtualGrid")
            .field("row_height", &self.0.row_height)
            .field("overscan", &self.0.overscan)
            .finish_non_exhaustive()
    }
}

impl VirtualGrid {
    /// Set a constant style on the scroll container.
    ///
    /// The grid forces `flex_direction: Column` and scrolling overflow on both axes over it. For
    /// the container to scroll on its own, the style must bound its size, as
    /// [`VirtualList::style`](crate::VirtualList::style) describes for a height.
    pub fn style(mut self, style: Style) -> Self {
        self.0.style = Source::Static(style);
        self
    }

    /// Bind the container's style reactively. A change restyles the container in place, so the
    /// scroll offsets and the mounted cells stay. What [`style`](VirtualGrid::style) says of the
    /// forced properties and of bounding the size holds here too.
    pub fn dyn_style<F>(mut self, f: F) -> Self
    where
        F: Fn() -> Style + Send + Sync + 'static,
    {
        self.0.style = Source::Reactive(Box::new(f));
        self
    }

    /// Set every row's height in cells, one unless set.
    pub fn row_height(mut self, row_height: u16) -> Self {
        self.0.row_height = row_height;
        self
    }

    /// Set how many extra rows and columns are kept past each edge of what is on screen, none
    /// unless set.
    pub fn overscan(mut self, overscan: usize) -> Self {
        self.0.overscan = overscan;
        self
    }

    pub(super) fn listeners_mut(&mut self) -> &mut Vec<ListenerReg> {
        &mut self.0.listeners
    }

    /// Build each row's box around its cells, so a row can be styled and listened to as a
    /// whole.
    ///
    /// `row` gets the row's index and its windowed cells, to place inside the box it returns.
    /// The box must be [`row_height`](VirtualGrid::row_height) cells tall, must not shrink, and
    /// must lay its children out as a row, or the cells stop lining up with the grid's scroll
    /// range. Without it, each row is a plain box of that height.
    pub fn row<F>(mut self, row: F) -> Self
    where
        F: Fn(usize, Children) -> View + Send + Sync + 'static,
    {
        self.0.row = Some(Arc::new(row));
        self
    }

    /// Bind `grid` to this grid while it is mounted, for scrolling a row or column into view
    /// and reading the column window.
    pub fn grid_ref(mut self, grid: VirtualGridRef) -> Self {
        self.0.grid_ref = Some(grid);
        self
    }
}

impl From<VirtualGrid> for View {
    fn from(grid: VirtualGrid) -> Self {
        View {
            kind: ViewKind::Grid(Box::new(grid.0)),
        }
    }
}

/// A grid virtualized on both axes, over `count` rows of one height and a column for each of
/// `widths`.
///
/// Only the cells in view, plus the [`overscan`](VirtualGrid::overscan) in rows and columns past
/// each edge, exist in the DOM. Spacers stand in for the rest, so both scroll ranges and scrollbars cover the whole
/// grid. Rows are keyed by index, and the cells inside each row by column, over one column
/// window every row shares, so a sideways scroll adds and removes only the cells at its edges.
///
/// `cell` builds the cell at a row and column. It runs when the cell enters the window, so a
/// cell showing changing data should read it through a signal. Each cell sits in a box of its
/// column's width that does not shrink, whatever it holds. `count` and `widths` are read
/// reactively.
///
/// As with [`virtual_list`](crate::virtual_list), the grid windows over the part of it on screen,
/// and its [`style`](VirtualGrid::style) must bound its size for it to scroll on its own.
///
/// To scroll a row or column into view, or show the grid's columns elsewhere, bind a
/// [`VirtualGridRef`] with [`VirtualGrid::grid_ref`].
pub fn virtual_grid<C, W, R>(count: C, widths: W, cell: R) -> VirtualGrid
where
    C: Fn() -> usize + Send + Sync + 'static,
    W: Fn() -> Vec<u16> + Send + Sync + 'static,
    R: Fn(usize, usize) -> View + Send + Sync + 'static,
{
    VirtualGrid(VirtualGridView {
        style: Source::Static(Style::new()),
        listeners: Vec::new(),
        row_height: 1,
        overscan: 0,
        count: Box::new(count),
        widths: Box::new(widths),
        cell: Arc::new(cell),
        row: None,
        grid_ref: None,
    })
}

/// The window math for both axes.
pub(super) struct GridState {
    pub(super) rows: Virtualizer,
    pub(super) columns: Virtualizer,
    /// The part of the scrollport last on screen.
    pub(super) on_screen: Option<VisibleSlice>,
    /// A row a [`VirtualGridRef`] was asked to scroll to past the count, for the next count.
    pub(super) pending_row: Option<usize>,
}

/// A virtualizer over columns whose widths are all known, recorded up front so the estimate is
/// never used.
fn column_virtualizer(widths: &[u16], overscan: usize) -> Virtualizer {
    let mut columns = Virtualizer::measured(widths.len(), 1, overscan);
    if let Some(cache) = columns.cache_mut() {
        for (index, &width) in widths.iter().enumerate() {
            cache.record(index, width);
        }
    }
    columns
}

/// Mount a virtual grid.
///
/// The scroll container holds a content box as wide as every column, with a spacer above and
/// below the row window. The rows sit in one band, offset by the width of the columns before
/// the column window and as wide as the window, so no row carries spacers of its own.
pub(super) fn mount_virtual_grid(
    doc: &Document,
    parent: NodeId,
    before: Option<NodeId>,
    view: VirtualGridView,
    scope: &Scope,
) -> Result<Vec<Root>> {
    let container = doc.create_box();
    place(doc, parent, container, before)?;
    register_remove(doc, parent, container, scope);
    bind_node(
        doc,
        container,
        "style",
        Some(view.style),
        |d, n, mut s: Style| {
            s.flex_direction(FlexDirection::Column);
            s.overflow_x(Overflow::Scroll);
            s.overflow_y(Overflow::Scroll);
            d.set_style(n, &s)
        },
    );

    let content = doc.create_box();
    doc.set_style(content, &column())?;
    doc.append_child(container, content)?;

    let top = doc.create_box();
    doc.set_style(top, &spacer_style(0))?;
    doc.append_child(content, top)?;

    let band = doc.create_box();
    doc.set_style(band, &column())?;
    doc.append_child(content, band)?;

    let bottom = doc.create_box();
    doc.set_style(bottom, &spacer_style(0))?;
    doc.append_child(content, bottom)?;

    let rows = state(0..0usize);
    let columns = state(Window::default());
    let widths = derived(view.widths);
    let row_height = view.row_height;
    let cell = view.cell;
    let row = view.row;
    let items = keyed(move || {
        let cell = cell.clone();
        let row = row.clone();
        rows.get()
            .map(move |index| {
                let cell = cell.clone();
                let row = row.clone();
                (index, move || {
                    grid_row(index, row_height, columns, widths, cell, row)
                })
            })
            .collect::<Vec<_>>()
    });
    mount_view(doc, band, None, items, scope)?;

    let overscan = view.overscan;
    let state = Arc::new(Mutex::new(GridState {
        rows: Virtualizer::uniform(0, row_height, overscan),
        columns: column_virtualizer(&[], overscan),
        on_screen: None,
        pending_row: None,
    }));
    if let Some(grid) = view.grid_ref {
        grid.fill(doc, container, state.clone(), columns);
        scope.on_cleanup(move || grid.release(container));
    }

    let recompute = {
        let doc = doc.clone();
        let state = state.clone();
        Arc::new(move || {
            let layout = doc.node(container).and_then(|node| node.layout);
            let visible = layout.and_then(|layout| visible_scrollport(&doc, container, &layout));
            let offset = doc.scroll_offset(container);
            let (row_update, column_update, total_width) = {
                let mut st = lock(&state);
                // As in a virtual list, a hidden or off-screen grid keeps windowing over the part
                // last on screen, and a laid-out grid never on screen windows nothing.
                if visible.is_some() {
                    st.on_screen = visible;
                }
                let Some(seen) = st.on_screen.or(layout.map(|_| VisibleSlice::default())) else {
                    return;
                };
                (
                    st.rows.update(offset.y.saturating_add(seen.y), seen.height),
                    st.columns
                        .update(offset.x.saturating_add(seen.x), seen.width),
                    st.columns.total_extent(),
                )
            };
            if let Some(WindowUpdate { window, .. }) = &row_update {
                let _ =
                    doc.update_style(top, |s| s.height(Length::Cells(clamp_cells(window.lead))));
                let _ = doc.update_style(bottom, |s| {
                    s.height(Length::Cells(clamp_cells(window.trail)));
                });
            }
            if let Some(WindowUpdate { window, .. }) = &column_update {
                let lead = clamp_cells(window.lead);
                let extent = total_width.saturating_sub(window.lead + window.trail);
                let _ = doc.update_style(content, |s| {
                    s.width(Length::Cells(clamp_cells(total_width)));
                });
                let _ = doc.update_style(band, |s| {
                    s.width(Length::Cells(clamp_cells(extent)));
                    s.margin(EdgeInsets {
                        top: 0,
                        right: 0,
                        bottom: 0,
                        left: lead,
                    });
                });
            }
            batch(|| {
                if let Some(update) = row_update {
                    rows.set(update.window.items);
                }
                if let Some(update) = column_update {
                    columns.set(update.window);
                }
            });
        })
    };

    {
        let state = state.clone();
        let count = view.count;
        let recompute = recompute.clone();
        let doc = doc.clone();
        effect(move || {
            let n = count();
            let pending = {
                let mut st = lock(&state);
                st.rows.set_count(n);
                st.pending_row.take()
            };
            recompute();
            if let Some(index) = pending {
                scroll_cells_into_view(&doc, container, &state, Axis::Rows, index, false);
            }
        });
    }
    {
        let state = state.clone();
        let recompute = recompute.clone();
        effect(move || {
            let columns = widths.with(|widths| column_virtualizer(widths, overscan));
            lock(&state).columns = columns;
            recompute();
        });
    }

    // As in a virtual list, the scroll listener recomputes before the frame paints, so a scroll
    // and the cells it reveals land in the same frame.
    {
        let recompute = recompute.clone();
        let handle = doc.on_scroll(container, move |_| with_inline_flush(|| recompute()))?;
        let doc = doc.clone();
        scope.on_cleanup(move || {
            doc.remove_listener(handle);
        });
    }
    {
        let handle = doc.on_post_frame(move |_| with_inline_flush(|| recompute()));
        let doc = doc.clone();
        scope.on_cleanup(move || {
            doc.remove_listener(handle);
        });
    }
    // After the driver's, so a caller's scroll listener sees the cells the scroll revealed.
    add_listeners(doc, container, view.listeners, scope)?;

    Ok(vec![Root::Node(container)])
}

/// Row `index`, holding the cells of the column window keyed by column.
fn grid_row(
    index: usize,
    row_height: u16,
    columns: Signal<Window>,
    widths: Derived<Vec<u16>>,
    cell: CellBuilder,
    row: Option<RowBuilder>,
) -> View {
    let cells = move || {
        let cell = cell.clone();
        keyed(move || {
            let cell = cell.clone();
            columns
                .try_with(|window| window.items.clone())
                .unwrap_or_default()
                .map(move |column| {
                    let cell = cell.clone();
                    (column, move || grid_cell(index, column, widths, &cell))
                })
                .collect::<Vec<_>>()
        })
    };
    match row {
        // A component, so the `Children` signal belongs to the row and is freed with it.
        Some(row) => component(move || row(index, Children::new(cells))),
        None => boxed().style(row_style(row_height)).child(cells()).into(),
    }
}

fn grid_cell(row: usize, column: usize, widths: Derived<Vec<u16>>, cell: &CellBuilder) -> View {
    boxed()
        .dyn_style(move || {
            let width = widths.with(|widths| widths.get(column).copied().unwrap_or(0));
            let mut style = Style::new();
            style.width(Length::Cells(width));
            style.flex_shrink(0.0);
            style
        })
        .child(cell(row, column))
        .into()
}

/// A column that does not shrink. The driver sets its width.
fn column() -> Style {
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.flex_shrink(0.0);
    style
}

fn row_style(height: u16) -> Style {
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Row);
    style.height(Length::Cells(height));
    style.flex_shrink(0.0);
    style
}
