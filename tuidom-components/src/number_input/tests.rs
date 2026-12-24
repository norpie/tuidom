use tuidom::event::KeyCode;
use tuidom::style::{AlignItems, Length, Style};
use tuidom::{NodeId, NodeKindView};
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, state, view};

use super::*;
use crate::modal::Modal;
use crate::theme::{Theme, install_theme};

/// A number input from 0 to 10 stepping by `step`, then a focusable box after it.
fn harness(value: Signal<f64>, step: f64) -> Harness {
    Harness::new(16, 6, move || {
        install_theme(Theme::dark());
        let mut host = Style::new();
        host.width(Length::Percent(100.0));
        host.flex_direction(tuidom::style::FlexDirection::Column);
        host.align_items(AlignItems::FlexStart);
        view! {
            box {
                style: host.clone(),
                NumberInput { value: value, step: step, min: 0.0, max: 10.0 },
                box { "test_id": "after", focusable: true, text("after") },
            }
        }
    })
}

fn input(h: &mut Harness) -> NodeId {
    let doc = h.document();
    let mut stack = vec![doc.root()];
    while let Some(node) = stack.pop() {
        let view = doc.node(node).unwrap();
        if matches!(view.kind, NodeKindView::Input { .. }) {
            return node;
        }
        stack.extend(view.children);
    }
    panic!("no input");
}

fn shown(h: &mut Harness) -> String {
    let input = input(h);
    h.row(0);
    h.document().input_value(input).unwrap()
}

fn focused(value: Signal<f64>, step: f64) -> Harness {
    let mut h = harness(value, step);
    let input = input(&mut h);
    h.focus(input);
    h
}

fn retype(h: &mut Harness, text: &str) {
    for _ in 0..8 {
        h.press(KeyCode::Backspace);
    }
    h.type_text(text);
}

#[test]
fn up_and_down_step_within_the_range() {
    let value = state(9.0);
    let mut h = focused(value, 1.0);
    h.press(KeyCode::Up);
    assert_eq!(value.get(), 10.0);
    h.press(KeyCode::Up);
    assert_eq!(value.get(), 10.0);
    h.press(KeyCode::Down);
    assert_eq!(shown(&mut h), "9");
}

#[test]
fn a_fractional_step_shows_its_decimals_without_float_drift() {
    let value = state(0.0);
    let mut h = focused(value, 0.1);
    for _ in 0..3 {
        h.press(KeyCode::Up);
    }
    assert_eq!(shown(&mut h), "0.3");
}

#[test]
fn typed_text_is_read_on_enter_and_clamped() {
    let value = state(2.0);
    let mut h = focused(value, 1.0);
    retype(&mut h, "7");
    assert_eq!(value.get(), 2.0);
    h.press(KeyCode::Enter);
    assert_eq!(value.get(), 7.0);

    retype(&mut h, "42");
    h.press(KeyCode::Enter);
    assert_eq!(value.get(), 10.0);
    assert_eq!(shown(&mut h), "10");
}

/// What each submit handler read, in the order they ran.
type Submitted = Signal<Vec<(&'static str, f64)>>;

/// A number input from 0 to 10 in an open modal, its input focused.
fn in_modal(value: Signal<f64>, submitted: Submitted) -> Harness {
    let mut h = Harness::new(24, 10, move || {
        install_theme(Theme::dark());
        view! {
            Modal {
                open: state(true),
                on_submit: move |_| submitted.update(|s| s.push(("modal", value.get()))),
                NumberInput {
                    value: value,
                    min: 0.0,
                    max: 10.0,
                    on_submit: move |_| submitted.update(|s| s.push(("field", value.get()))),
                }
            }
        }
    });
    let input = input(&mut h);
    h.focus(input);
    h
}

#[test]
fn enter_in_a_modal_submits_the_number_typed() {
    let value = state(2.0);
    let submitted = state(Vec::new());
    let mut h = in_modal(value, submitted);
    retype(&mut h, "7");
    h.press(KeyCode::Enter);
    assert_eq!(submitted.get(), [("field", 7.0), ("modal", 7.0)]);
}

#[test]
fn a_number_over_the_maximum_is_clamped_before_it_is_submitted() {
    let value = state(2.0);
    let submitted = state(Vec::new());
    let mut h = in_modal(value, submitted);
    retype(&mut h, "42");
    h.press(KeyCode::Enter);
    assert_eq!(submitted.get(), [("field", 10.0), ("modal", 10.0)]);
}

#[test]
fn a_modal_closed_by_its_submit_handler_keeps_the_number_typed() {
    let value = state(2.0);
    let open = state(true);
    let mut h = Harness::new(24, 10, move || {
        install_theme(Theme::dark());
        view! {
            Modal {
                open: open,
                on_submit: move |_| open.set(false),
                NumberInput { value: value, min: 1.0, max: 10.0 }
            }
        }
    });
    let input = input(&mut h);
    h.focus(input);
    retype(&mut h, "7");
    h.press(KeyCode::Enter);
    h.screen();
    assert!(h.document().node(input).is_none());
    assert_eq!(value.get(), 7.0);
}

#[test]
fn enter_outside_a_modal_calls_on_submit() {
    let value = state(2.0);
    let submitted = state(Vec::new());
    let mut h = Harness::new(16, 4, move || {
        install_theme(Theme::dark());
        view! {
            NumberInput {
                value: value,
                on_submit: move |_| submitted.update(|s| s.push(value.get())),
            }
        }
    });
    let input = input(&mut h);
    h.focus(input);
    retype(&mut h, "7");
    h.press(KeyCode::Enter);
    assert_eq!(submitted.get(), [7.0]);
}

#[test]
fn text_that_is_not_a_number_reverts_when_focus_leaves() {
    let value = state(3.0);
    let mut h = focused(value, 1.0);
    retype(&mut h, "abc");
    let after = h.find_attr("test_id", "after").unwrap();
    h.focus(after);
    assert_eq!(value.get(), 3.0);
    assert_eq!(shown(&mut h), "3");
}

#[test]
fn a_number_typed_then_left_is_kept() {
    let value = state(3.0);
    let mut h = focused(value, 1.0);
    retype(&mut h, "5");
    let after = h.find_attr("test_id", "after").unwrap();
    h.focus(after);
    assert_eq!(value.get(), 5.0);
}

#[test]
fn writing_the_value_updates_the_text() {
    let value = state(1.0);
    let mut h = harness(value, 1.0);
    value.set(6.0);
    assert_eq!(shown(&mut h), "6");
}
