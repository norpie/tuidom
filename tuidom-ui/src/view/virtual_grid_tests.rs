use tuidom::headless::HeadlessRuntime;
use tuidom::style::{Color, Length, Style};
use tuidom::{Document, NodeId};

use super::{View, boxed, mount, text, virtual_grid};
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
