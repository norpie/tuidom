//! The style and listeners virtual lists and grids take for their scroll containers.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use tuidom::NodeId;
use tuidom::style::{Color, FlexDirection, Length, Overflow, Style};

use super::{View, text, virtual_grid, virtual_grid_ref, virtual_list, virtual_list_ref};
use crate::testing::Harness;
use crate::{Signal, state};

/// A 6x4 style in blue or red that also asks for the opposite of what a virtual container forces.
fn contrary_style(red: Signal<bool>) -> Style {
    let mut style = Style::new();
    style.width(Length::Cells(6));
    style.height(Length::Cells(4));
    style.background(if red.get() {
        Color::oklch(0.6, 0.2, 25.0)
    } else {
        Color::oklch(0.5, 0.2, 260.0)
    });
    style.flex_direction(FlexDirection::Row);
    style.overflow_x(Overflow::Visible);
    style.overflow_y(Overflow::Visible);
    style.scroll_anchor(true);
    style
}

#[test]
fn a_restyled_virtual_list_stays_where_it_was() {
    let (red, list) = (state(false), virtual_list_ref());
    let mut h = Harness::new(6, 4, move || -> View {
        virtual_list(|| 100, |i| text(i.to_string()).into())
            .dyn_style(move || contrary_style(red))
            .list_ref(list)
            .into()
    });
    let container = list.node().unwrap();
    h.document().scroll_to(container, 0, 50).unwrap();
    assert!(h.row(0).starts_with("50"), "{:?}", h.row(0));
    let items = |h: &mut Harness| {
        let doc = h.document();
        doc.children(doc.children(container)[0])
    };
    let mounted = items(&mut h);
    let blue = h.cell(3, 0).unwrap().bg;

    red.set(true);
    assert!(h.row(0).starts_with("50"), "{:?}", h.row(0));
    assert_ne!(h.cell(3, 0).unwrap().bg, blue);
    assert_eq!(list.node(), Some(container));
    assert_eq!(h.document().scroll_offset(container).y, 50);
    assert_eq!(items(&mut h), mounted);
    let style = h.document().resolved_style(container).unwrap();
    assert_eq!(style.flex_direction, FlexDirection::Column);
    assert_eq!(style.overflow_y, Overflow::Scroll);
    assert!(!style.scroll_anchor);
}

#[test]
fn a_virtual_list_calls_the_containers_listeners() {
    let list = virtual_list_ref();
    let rendered = Arc::new(AtomicUsize::new(0));
    let (scrolled, clicked) = (state(Vec::new()), state(0));
    let mut h = Harness::new(6, 4, move || -> View {
        let (built, seen) = (rendered.clone(), rendered.clone());
        virtual_list(
            || 100,
            move |i| {
                built.fetch_max(i, Ordering::SeqCst);
                text(i.to_string()).into()
            },
        )
        .style(contrary_style(state(false)))
        .on_scroll(move |_| scrolled.update(|s| s.push(seen.load(Ordering::SeqCst))))
        .on_click(move |_| clicked.update(|n| *n += 1))
        .list_ref(list)
        .into()
    });
    h.document().scroll_to(list.node().unwrap(), 0, 50).unwrap();
    h.screen();
    // The list's own listener ran first, so the items at the new offset were already built.
    assert_eq!(scrolled.get(), vec![53]);

    h.click(0, 0);
    assert_eq!(clicked.get(), 1);
}

fn cell_text(row: usize, column: usize) -> View {
    text(format!("{row}.{column}")).into()
}

#[test]
fn a_restyled_virtual_grid_stays_where_it_was() {
    let (red, grid) = (state(false), virtual_grid_ref());
    let mut h = Harness::new(6, 4, move || -> View {
        virtual_grid(|| 100, || vec![6; 20], cell_text)
            .dyn_style(move || contrary_style(red))
            .grid_ref(grid)
            .into()
    });
    let container = grid.node().unwrap();
    h.document().scroll_to(container, 30, 50).unwrap();
    assert!(h.row(0).starts_with("50.5"), "{:?}", h.row(0));
    let cells = |h: &mut Harness| -> Vec<NodeId> {
        let doc = h.document();
        let content = doc.children(container)[0];
        let band = doc.children(content)[1];
        let rows = doc.children(band);
        rows.into_iter().flat_map(|row| doc.children(row)).collect()
    };
    let mounted = cells(&mut h);
    let blue = h.cell(4, 0).unwrap().bg;

    red.set(true);
    assert!(h.row(0).starts_with("50.5"), "{:?}", h.row(0));
    assert_ne!(h.cell(4, 0).unwrap().bg, blue);
    assert_eq!(grid.node(), Some(container));
    let offset = h.document().scroll_offset(container);
    assert_eq!((offset.x, offset.y), (30, 50));
    assert_eq!(cells(&mut h), mounted);
    let style = h.document().resolved_style(container).unwrap();
    assert_eq!(style.flex_direction, FlexDirection::Column);
    assert_eq!(style.overflow_x, Overflow::Scroll);
    assert_eq!(style.overflow_y, Overflow::Scroll);
}

#[test]
fn a_virtual_grid_calls_the_containers_listeners() {
    let grid = virtual_grid_ref();
    let (scrolled, clicked) = (state(0), state(0));
    let mut h = Harness::new(6, 4, move || -> View {
        virtual_grid(|| 100, || vec![6; 20], cell_text)
            .style(contrary_style(state(false)))
            .on_scroll(move |_| scrolled.update(|n| *n += 1))
            .on_click(move |_| clicked.update(|n| *n += 1))
            .grid_ref(grid)
            .into()
    });
    h.document()
        .scroll_to(grid.node().unwrap(), 30, 50)
        .unwrap();
    h.screen();
    assert_eq!(scrolled.get(), 1);

    h.click(0, 0);
    assert_eq!(clicked.get(), 1);
}
