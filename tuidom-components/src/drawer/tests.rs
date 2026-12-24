use tuidom::LayoutRect;
use tuidom::event::KeyCode;
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, state, view};

use super::*;
use crate::button::Button;
use crate::text_input::TextInput;
use crate::theme::{Theme, install_theme};

/// A focusable box under a drawer on `edge`, `size` deep, holding a button, on a 40×10 screen.
fn harness(open: Signal<bool>, edge: Signal<DrawerEdge>, size: u16) -> Harness {
    Harness::new(40, 10, move || {
        install_theme(Theme::dark());
        view! {
            box {
                box { "test_id": "behind", focusable: true, text("behind") },
                Drawer {
                    open: open,
                    edge: edge.get(),
                    size: size,
                    title: "Filters",
                    Button { label: "Apply", on_press: move |_| open.set(false) },
                },
            }
        }
    })
}

/// Where the open drawer's panel is drawn.
fn panel(h: &mut Harness) -> LayoutRect {
    h.screen();
    let doc = h.document();
    let backdrop = *doc.node(doc.root()).unwrap().children.last().unwrap();
    let card = doc.node(backdrop).unwrap().children[0];
    doc.node(card).unwrap().layout.unwrap().rect
}

#[test]
fn a_drawer_on_a_side_is_size_columns_wide_and_the_full_height() {
    let edge = state(DrawerEdge::Right);
    let mut h = harness(state(true), edge, 12);
    let rect = panel(&mut h);
    assert_eq!((rect.x, rect.y, rect.width, rect.height), (28, 0, 12, 10));

    edge.set(DrawerEdge::Left);
    let rect = panel(&mut h);
    assert_eq!((rect.x, rect.width, rect.height), (0, 12, 10));
}

#[test]
fn a_drawer_at_the_bottom_is_size_rows_tall_and_the_full_width() {
    let mut h = harness(state(true), state(DrawerEdge::Bottom), 4);
    let rect = panel(&mut h);
    assert_eq!((rect.x, rect.y, rect.width, rect.height), (0, 6, 40, 4));
}

#[test]
fn a_drawer_traps_focus_and_closes_on_escape() {
    let open = state(false);
    let mut h = harness(open, state(DrawerEdge::Right), 12);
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
fn enter_in_a_field_submits_the_drawer() {
    let (submitted, field) = (state(0), state(0));
    let mut h = Harness::new(40, 10, move || {
        install_theme(Theme::dark());
        view! {
            box {
                Drawer {
                    open: state(true),
                    on_submit: move |_| submitted.update(|n| *n += 1),
                    TextInput {
                        value: state(String::new()),
                        on_submit: move |_| field.update(|n| *n += 1),
                    },
                },
            }
        }
    });
    h.screen();
    h.press(KeyCode::Enter);
    assert_eq!((field.get(), submitted.get()), (1, 1));
}

#[test]
fn a_press_outside_closes_it() {
    let open = state(true);
    let mut h = harness(open, state(DrawerEdge::Right), 12);
    h.click(2, 5);
    assert!(!open.get());
}
