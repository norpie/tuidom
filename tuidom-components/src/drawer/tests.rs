use tuidom::LayoutRect;
use tuidom::event::KeyCode;
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, state, view};

use super::*;
use crate::button::{Button, ButtonProps};
use crate::theme::{Theme, install_theme};

/// A focusable box under a drawer on `edge`, `size` deep, holding a button, on a 40×10 screen.
fn harness(open: Signal<bool>, edge: Signal<Edge>, size: u16) -> Harness {
    Harness::new(40, 10, move || {
        install_theme(Theme::dark());
        view! {
            box {
                box { test_id: "behind", focusable: true, text("behind") },
                Drawer {
                    open: open,
                    edge: edge.get(),
                    size: size,
                    title: "Filters".to_string(),
                    Button { label: "Apply".to_string(), on_press: move |_| open.set(false) },
                },
            }
        }
    })
}

/// Where the open drawer's panel is drawn.
fn panel(h: &mut Harness) -> LayoutRect {
    h.screen();
    let doc = h.document();
    let backdrop = *doc.get_node(doc.root()).unwrap().children.last().unwrap();
    let card = doc.get_node(backdrop).unwrap().children[0];
    doc.get_node(card).unwrap().layout.unwrap().rect
}

#[test]
fn a_drawer_on_a_side_is_size_columns_wide_and_the_full_height() {
    let edge = state(Edge::Right);
    let mut h = harness(state(true), edge, 12);
    let rect = panel(&mut h);
    assert_eq!((rect.x, rect.y, rect.width, rect.height), (28, 0, 12, 10));

    edge.set(Edge::Left);
    let rect = panel(&mut h);
    assert_eq!((rect.x, rect.width, rect.height), (0, 12, 10));
}

#[test]
fn a_drawer_at_the_bottom_is_size_rows_tall_and_the_full_width() {
    let mut h = harness(state(true), state(Edge::Bottom), 4);
    let rect = panel(&mut h);
    assert_eq!((rect.x, rect.y, rect.width, rect.height), (0, 6, 40, 4));
}

#[test]
fn a_drawer_traps_focus_and_closes_on_escape() {
    let open = state(false);
    let mut h = harness(open, state(Edge::Right), 12);
    let behind = h.find_attr("test_id", "behind").unwrap();
    h.focus(behind);
    open.set(true);
    h.screen();
    assert_ne!(h.document().focused(), Some(behind));

    h.press(KeyCode::Esc);
    assert!(!open.get());
    h.screen();
    assert_eq!(h.document().focused(), Some(behind));
}

#[test]
fn a_press_outside_closes_it() {
    let open = state(true);
    let mut h = harness(open, state(Edge::Right), 12);
    h.click(2, 5);
    assert!(!open.get());
}
