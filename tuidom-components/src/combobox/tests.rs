use tuidom::NodeId;
use tuidom::event::KeyCode;
use tuidom::style::{AlignItems, Length, Style};
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, state, view};

use super::*;
use crate::test_support::field_of;
use crate::theme::{FocusMark, Shape, Theme, install_theme};

fn fruits() -> Vec<String> {
    ["Apple", "Banana", "Cherry", "Grape"]
        .map(String::from)
        .to_vec()
}

fn harness(options: Vec<String>, selected: Signal<Option<usize>>, disabled: bool) -> Harness {
    Harness::new(30, 16, move || {
        install_theme(ringed());
        let mut host = Style::new();
        host.align_items(AlignItems::FlexStart);
        view! {
            box {
                test_id: "host",
                style: host.clone(),
                Combobox {
                    options: options.clone(),
                    selected: selected,
                    placeholder: "Fruit".to_string(),
                    disabled: disabled,
                },
                box { test_id: "beside", focusable: true, text("beside") },
            }
        }
    })
}

fn trigger(h: &mut Harness) -> NodeId {
    let host = h.find_attr("test_id", "host").unwrap();
    field_of(h, host)
}

/// The open list's popover: the last child of the root, where the portal put it.
fn popover(h: &mut Harness) -> Option<NodeId> {
    let _ = h.screen();
    let doc = h.document();
    let last = *doc.get_node(doc.root()).unwrap().children.last().unwrap();
    let style = doc.resolved_style(last).unwrap();
    style.stacking_context.then_some(last)
}

fn focus_field(h: &mut Harness) {
    let trigger = trigger(h);
    h.focus(trigger);
}

/// The value of the focused node, which is the filter input while the list is open.
fn query(h: &mut Harness) -> String {
    let focused = h.document().focused().unwrap();
    h.document().input_value(focused).unwrap()
}

#[test]
fn the_field_shows_the_placeholder_then_the_selection() {
    let selected = state(None);
    let mut h = harness(fruits(), selected, false);
    assert_eq!(h.row(0).trim_end(), " Fruit  ▾ beside");

    selected.set(Some(2));
    assert_eq!(h.row(0).trim_end(), " Cherry ▾ beside");
}

#[test]
fn a_click_or_an_opening_key_opens_it_on_the_selection() {
    for open in [KeyCode::Enter, KeyCode::Char(' '), KeyCode::Down] {
        let selected = state(Some(2));
        let mut h = harness(fruits(), selected, false);
        focus_field(&mut h);
        h.press(open);
        assert!(popover(&mut h).is_some());
        assert_eq!(query(&mut h), "");
        h.press(KeyCode::Enter);
        assert_eq!(selected.get(), Some(2));
    }

    let mut h = harness(fruits(), state(None), false);
    h.click_text("Fruit");
    assert!(popover(&mut h).is_some());
}

#[test]
fn typing_into_the_closed_field_opens_it_filtered() {
    let selected = state(None);
    let mut h = harness(fruits(), selected, false);
    focus_field(&mut h);
    h.type_text("gr");
    assert_eq!(query(&mut h), "gr");
    assert!(h.find_text("Grape").is_some());
    assert!(h.find_text("Apple").is_none());

    h.press(KeyCode::Enter);
    assert_eq!(selected.get(), Some(3));
    assert!(popover(&mut h).is_none());
    assert_eq!(h.document().focused(), Some(trigger(&mut h)));
    assert_eq!(h.row(0).trim_end(), " Grape  ▾ beside");
}

#[test]
fn escape_and_a_press_outside_leave_the_selection() {
    let selected = state(Some(0));
    let mut h = harness(fruits(), selected, false);
    focus_field(&mut h);
    h.type_text("b");
    h.press(KeyCode::Esc);
    assert!(popover(&mut h).is_none());
    assert_eq!(h.document().focused(), Some(trigger(&mut h)));

    h.press(KeyCode::Enter);
    h.press(KeyCode::Down);
    h.click_text("beside");
    assert!(popover(&mut h).is_none());
    assert_eq!(selected.get(), Some(0));
}

#[test]
fn a_disabled_combobox_stays_closed() {
    let mut h = harness(fruits(), state(None), true);
    let (x, y) = h.find_text("Fruit").unwrap();
    h.hover(x, y);
    h.click(x, y);
    h.press(KeyCode::Enter);
    assert_eq!(h.document().focused(), None);
    assert!(popover(&mut h).is_none());
}

#[test]
fn a_long_list_shows_eight_options_starting_from_the_selection() {
    let options: Vec<String> = (0..20).map(|i| format!("Option {i:02}")).collect();
    let mut h = harness(options, state(Some(15)), false);
    focus_field(&mut h);
    h.press(KeyCode::Enter);
    let below = h.screen().lines().skip(1).collect::<Vec<_>>().join("\n");
    let shown: Vec<usize> = (0..20)
        .filter(|i| below.contains(&format!("Option {i:02}")))
        .collect();
    assert_eq!(shown, (8..16).collect::<Vec<_>>());
}

#[test]
fn the_list_is_at_least_as_wide_as_the_field() {
    let mut style = Style::new();
    style.width(Length::Cells(24));
    let mut h = Harness::new(30, 16, move || {
        install_theme(ringed());
        view! {
            box {
                test_id: "host",
                Combobox { options: fruits(), selected: state(None), style: style.clone() },
            }
        }
    });
    focus_field(&mut h);
    h.press(KeyCode::Enter);
    let trigger = trigger(&mut h);
    let field = h.document().screen_rect(trigger).unwrap();
    let list = popover(&mut h).unwrap();
    let list = h.document().screen_rect(list).unwrap();
    assert_eq!(field.width, 24);
    assert!(list.width >= field.width);
}

#[test]
fn a_description_and_an_error_show_below_the_field() {
    let error = state(String::new());
    let mut h = Harness::new(30, 4, move || {
        install_theme(ringed());
        view! {
            box {
                test_id: "host",
                Combobox {
                    options: fruits(),
                    selected: state(None),
                        description: "Any fruit".to_string(),
                    error: error.get(),
                },
            }
        }
    });
    let trigger = trigger(&mut h);
    let field = h.document().screen_rect(trigger).unwrap();
    let below = field.y + i32::from(field.height);
    assert_eq!(h.find_text("Any fruit"), Some((0, below)));
    error.set("Required".to_string());
    assert_eq!(h.find_text("Required"), Some((0, below)));
    assert!(h.find_text("Any fruit").is_none());
}

/// The dark theme with the ring as its focus mark, which these tests were written against.
fn ringed() -> Theme {
    Theme {
        shape: Shape {
            focus: FocusMark::Ring,
            ..Shape::default()
        },
        ..Theme::dark()
    }
}
