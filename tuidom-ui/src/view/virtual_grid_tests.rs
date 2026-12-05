use tuidom::headless::HeadlessRuntime;
use tuidom::style::{Color, FlexDirection, Length, Style};
use tuidom::{Document, NodeId};

use super::{View, VirtualGridRef, boxed, dyn_text, mount, text, virtual_grid, virtual_grid_ref};
use crate::testing::Harness;
use crate::{Signal, state};

/// A 12×5 grid of 100 rows and 50 columns three cells wide, each cell reading its column's
/// letter and its row: `a0`, `b0`, … Four columns and five rows are in view.
fn letter_grid(count: Signal<usize>, widths: Signal<Vec<u16>>) -> View {
    virtual_grid(
        grid_style(),
        1,
        0,
        move || count.get(),
        move || widths.get(),
        letter_cell,
    )
    .into()
}

/// The letter grid with column widths `widths`, bound to `grid`.
fn referenced_grid(widths: Vec<u16>, grid: VirtualGridRef) -> View {
    virtual_grid(
        grid_style(),
        1,
        0,
        || 100,
        move || widths.clone(),
        letter_cell,
    )
    .grid_ref(grid)
    .into()
}

fn grid_style() -> Style {
    let mut style = Style::new();
    style.width(Length::Cells(12));
    style.height(Length::Cells(5));
    style
}

fn letter_cell(row: usize, column: usize) -> View {
    let letter = char::from(b'a' + (column % 26) as u8);
    text(format!("{letter}{row}")).into()
}

fn mounted_grid(doc: &Document) -> (NodeId, HeadlessRuntime) {
    let view = letter_grid(state(100), state(vec![3; 50]));
    let container = mount(doc, doc.root(), view).unwrap().roots()[0];
    let mut rt = HeadlessRuntime::new(doc.clone(), 12, 5);
    rt.render().unwrap();
    rt.render().unwrap();
    (container, rt)
}

/// The rows the grid holds: the band's children, less the keyed marker after them.
fn rows(doc: &Document, container: NodeId) -> Vec<NodeId> {
    let content = doc.get_children(container)[0];
    let band = doc.get_children(content)[1];
    let mut rows = doc.get_children(band);
    rows.pop();
    rows
}

/// A default row's cells, less the keyed marker after them.
fn cells(doc: &Document, row: NodeId) -> Vec<NodeId> {
    let mut cells = doc.get_children(row);
    cells.pop();
    cells
}

fn read_row(rt: &HeadlessRuntime, y: i32, n: i32) -> String {
    (0..n)
        .filter_map(|x| rt.get_cell(x, y).map(|cell| cell.text))
        .collect()
}

#[test]
fn a_virtual_grid_materializes_only_the_cells_in_view() {
    let doc = Document::new().unwrap();
    let (container, rt) = mounted_grid(&doc);

    assert_eq!(read_row(&rt, 0, 11), "a0 b0 c0 d0");
    assert_eq!(read_row(&rt, 3, 11), "a3 b3 c3 d3");
    let rows = rows(&doc, container);
    assert_eq!(rows.len(), 5);
    for row in rows {
        assert_eq!(cells(&doc, row).len(), 4);
    }
}

#[test]
fn spacers_keep_both_scroll_ranges_exact() {
    let doc = Document::new().unwrap();
    let (container, _rt) = mounted_grid(&doc);

    let layout = doc.get_node(container).unwrap().layout.unwrap();
    assert_eq!(layout.max_scroll_y, 100 - 5);
    assert_eq!(layout.max_scroll_x, 50 * 3 - 12);
}

#[test]
fn a_sideways_scroll_shows_its_columns_in_the_same_frame() {
    let doc = Document::new().unwrap();
    let (container, mut rt) = mounted_grid(&doc);

    doc.scroll_to(container, 30, 2).unwrap();
    rt.render().unwrap();
    assert_eq!(read_row(&rt, 0, 11), "k2 l2 m2 n2");
    assert_eq!(read_row(&rt, 3, 11), "k5 l5 m5 n5");
    for row in rows(&doc, container) {
        assert_eq!(cells(&doc, row).len(), 4);
    }
}

#[test]
fn a_column_still_in_view_keeps_its_cell_across_a_sideways_scroll() {
    let doc = Document::new().unwrap();
    let (container, mut rt) = mounted_grid(&doc);
    let row = rows(&doc, container)[0];
    let before = cells(&doc, row);

    doc.scroll_to(container, 3, 0).unwrap();
    rt.render().unwrap();
    assert_eq!(rows(&doc, container)[0], row);
    let after = cells(&doc, row);
    assert_eq!(after[..3], before[1..]);
    assert!(!before.contains(&after[3]));
}

#[test]
fn the_windows_follow_the_count_and_the_widths() {
    let count = state(100);
    let widths = state(vec![3; 50]);
    let mut h = Harness::new(12, 5, move || letter_grid(count, widths));
    assert_eq!(&h.row(0)[..11], "a0 b0 c0 d0");

    widths.update(|widths| widths[0] = 6);
    assert_eq!(&h.row(0)[..11], "a0    b0 c0");
    let container = h.document().get_children(h.document().root())[0];
    let layout = h.document().get_node(container).unwrap().layout.unwrap();
    assert_eq!(layout.max_scroll_x, 50 * 3 + 3 - 12);

    count.set(2);
    assert_eq!(h.row(2).trim(), "");
    let layout = h.document().get_node(container).unwrap().layout.unwrap();
    assert_eq!(layout.max_scroll_y, 0);
    assert_eq!(rows(h.document(), container).len(), 2);
}

#[test]
fn a_row_builder_wraps_the_cells_and_keeps_its_own_style() {
    let view = move || -> View {
        virtual_grid(grid_style(), 1, 0, || 100, || vec![3; 50], letter_cell)
            .row(move |index, cells| {
                let mut style = Style::new();
                style.height(Length::Cells(1));
                style.flex_shrink(0.0);
                if index == 1 {
                    style.background(Color::red());
                }
                boxed().style(style).child(cells).into()
            })
            .into()
    };
    let mut h = Harness::new(12, 5, view);
    assert_eq!(&h.row(1)[..11], "a1 b1 c1 d1");
    let painted = h.cell(0, 1).unwrap().bg;
    assert_ne!(h.cell(0, 0).unwrap().bg, painted);

    let container = h.document().get_children(h.document().root())[0];
    h.document().scroll_to(container, 30, 0).unwrap();
    assert_eq!(&h.row(1)[..11], "k1 l1 m1 n1");
    assert_eq!(h.cell(0, 1).unwrap().bg, painted);
}

#[test]
fn scroll_row_into_view_moves_the_least_distance_and_keeps_the_sideways_offset() {
    let grid = virtual_grid_ref();
    let mut h = Harness::new(12, 5, move || referenced_grid(vec![3; 50], grid));
    let container = grid.node().unwrap();
    h.document().scroll_to(container, 6, 0).unwrap();

    assert!(grid.scroll_row_into_view(10));
    assert_eq!(h.document().scroll_offset(container).y, 6);
    assert!(grid.scroll_row_into_view(2));
    assert_eq!(h.document().scroll_offset(container).y, 2);
    assert!(grid.scroll_row_into_view(4));
    assert_eq!(h.document().scroll_offset(container).y, 2);
    assert_eq!(h.document().scroll_offset(container).x, 6);
    assert_eq!(&h.row(0)[..11], "c2 d2 e2 f2");
}

#[test]
fn scroll_column_into_view_moves_the_least_distance_and_keeps_the_vertical_offset() {
    let grid = virtual_grid_ref();
    let mut h = Harness::new(12, 5, move || referenced_grid(vec![3; 50], grid));
    let container = grid.node().unwrap();
    h.document().scroll_to(container, 0, 7).unwrap();

    assert!(grid.scroll_column_into_view(5));
    assert_eq!(h.document().scroll_offset(container).x, 6);
    assert!(grid.scroll_column_into_view(1));
    assert_eq!(h.document().scroll_offset(container).x, 3);
    assert!(grid.scroll_column_into_view(2));
    assert_eq!(h.document().scroll_offset(container).x, 3);
    assert_eq!(h.document().scroll_offset(container).y, 7);
    assert_eq!(&h.row(0)[..11], "b7 c7 d7 e7");
}

#[test]
fn a_column_wider_than_the_viewport_scrolls_to_its_left_edge() {
    let grid = virtual_grid_ref();
    let mut widths = vec![3; 50];
    widths[1] = 20;
    let mut h = Harness::new(12, 5, move || referenced_grid(widths.clone(), grid));
    let container = grid.node().unwrap();

    assert!(grid.scroll_column_into_view(1));
    assert_eq!(h.document().scroll_offset(container).x, 3);
    assert!(h.row(0).starts_with("b0"));
}

#[test]
fn the_grid_ref_needs_a_laid_out_grid_and_an_index_in_range() {
    let doc = Document::new().unwrap();
    let grid = virtual_grid_ref();
    assert!(!grid.scroll_row_into_view(0));
    assert_eq!(grid.column_window(), None);

    let mounted = mount(&doc, doc.root(), referenced_grid(vec![3; 50], grid)).unwrap();
    assert!(!grid.scroll_column_into_view(0));
    let mut rt = HeadlessRuntime::new(doc.clone(), 12, 5);
    rt.render().unwrap();
    assert!(!grid.scroll_row_into_view(100));
    assert!(!grid.scroll_column_into_view(50));
    assert!(grid.scroll_row_into_view(99));
    assert!(grid.scroll_column_into_view(49));

    mounted.unmount();
    assert_eq!(grid.node(), None);
    assert_eq!(grid.column_window(), None);
    assert!(!grid.scroll_column_into_view(0));
}

#[test]
fn a_binding_reading_the_column_window_follows_a_sideways_scroll() {
    let grid = virtual_grid_ref();
    let mut h = Harness::new(12, 6, move || -> View {
        let mut column = Style::new();
        column.flex_direction(FlexDirection::Column);
        let window = dyn_text(move || match grid.column_window() {
            Some(window) => format!("{:?} {}", window.items, window.lead),
            None => String::from("none"),
        });
        boxed()
            .style(column)
            .child(window)
            .child(referenced_grid(vec![3; 50], grid))
            .into()
    });
    assert_eq!(h.row(0).trim(), "0..4 0");

    let container = grid.node().unwrap();
    h.document().scroll_to(container, 30, 0).unwrap();
    assert_eq!(h.row(0).trim(), "10..14 30");
}

#[test]
fn an_unbounded_virtual_grid_mounts_only_the_cells_on_screen() {
    let doc = Document::new().unwrap();
    let mut style = Style::new();
    style.width(Length::Cells(12));
    style.flex_shrink(0.0);
    let grid = virtual_grid(style, 1, 0, || 100, || vec![3; 50], letter_cell);
    let mut column = Style::new();
    column.flex_direction(FlexDirection::Column);
    doc.set_style(doc.root(), &column).unwrap();
    // A row that is a column item floors at its content, so the grid is as tall as all its rows.
    let wrapper = mount(&doc, doc.root(), super::boxed().child(grid))
        .unwrap()
        .roots()[0];
    let container = doc.get_children(wrapper)[0];

    let mut rt = HeadlessRuntime::new(doc.clone(), 12, 5);
    // The first layout sizes the spacers, the second shows what is on screen, the third paints it.
    rt.render().unwrap();
    rt.render().unwrap();
    rt.render().unwrap();

    assert_eq!(
        doc.get_node(container).unwrap().layout.unwrap().rect.height,
        100
    );
    assert_eq!(read_row(&rt, 4, 11), "a4 b4 c4 d4");
    assert_eq!(rows(&doc, container).len(), 5);
}

#[test]
fn a_row_past_the_last_is_scrolled_to_when_the_count_reaches_it() {
    let (count, grid) = (state(20), virtual_grid_ref());
    let mut h = Harness::new(12, 5, move || -> View {
        virtual_grid(
            grid_style(),
            1,
            0,
            move || count.get(),
            || vec![3; 50],
            letter_cell,
        )
        .grid_ref(grid)
        .into()
    });
    assert!(!grid.scroll_row_into_view(24));
    count.set(25);
    assert!(h.row(0).starts_with("a20"), "{:?}", h.row(0));
    let container = grid.node().unwrap();
    assert_eq!(h.document().scroll_offset(container).y, 20);
}
