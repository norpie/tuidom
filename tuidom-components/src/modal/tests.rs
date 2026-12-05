use tuidom::NodeId;
use tuidom::event::KeyCode;
use tuidom::style::{Color, FlexDirection, ResolvedColor, Style};
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, state, view};

use super::*;
use crate::button::{Button, ButtonProps};
use crate::scrollable::{Scrollable, ScrollableProps};
use crate::test_support::shown;
use crate::text_input::{TextInput, TextInputProps};
use crate::theme::{FocusMark, Palette, Shape, Theme, ThemeScope, ThemeScopeProps, install_theme};

/// An opener button with a modal holding a close button, on a 24×8 screen.
fn harness(open: Signal<bool>, dismissible: bool, opened: Signal<u32>) -> Harness {
    counting_dismissals(open, dismissible, opened, state(0))
}

fn counting_dismissals(
    open: Signal<bool>,
    dismissible: bool,
    opened: Signal<u32>,
    dismissed: Signal<u32>,
) -> Harness {
    Harness::new(24, 8, move || {
        install_theme(ringed());
        let mut column = Style::new();
        column.flex_direction(FlexDirection::Column);
        view! {
            box {
                style: column.clone(),
                box {
                    test_id: "opener",
                    focusable: true,
                    on_click: move || opened.update(|n| *n += 1),
                    text("opener"),
                },
                Modal {
                    open: open,
                    title: "Confirm".to_string(),
                    dismissible: dismissible,
                    on_dismiss: move |_| dismissed.update(|n| *n += 1),
                    text("Sure?"),
                    Button { label: "Close".to_string(), on_press: move |_| open.set(false) },
                },
            }
        }
    })
}

/// The open modal's backdrop, the root's last child.
fn backdrop(h: &mut Harness) -> Option<NodeId> {
    let doc = h.document();
    let last = *doc.get_node(doc.root()).unwrap().children.last().unwrap();
    let card = doc.get_node(last).unwrap().children.first().copied()?;
    doc.resolved_style(card)
        .unwrap()
        .stacking_context
        .then_some(last)
}

#[test]
fn a_closed_modal_draws_nothing() {
    let mut h = harness(state(false), true, state(0));
    assert!(backdrop(&mut h).is_none());
    assert!(!h.screen().contains("Confirm"));
}

#[test]
fn an_open_modal_centers_its_panel_over_a_dimmed_screen() {
    let mut h = harness(state(true), true, state(0));
    let backdrop = backdrop(&mut h).unwrap();
    assert_eq!(h.row(3).trim_end(), "        Confirm");
    assert_eq!(h.row(4).trim_end(), "        Sure?");
    assert_eq!(h.row(5).trim_end(), "          Close");
    let card = h.cell(6, 3).unwrap().bg;
    assert_eq!(h.cell(18, 5).unwrap().bg, card);
    for (x, y) in [(5, 3), (19, 3), (6, 1), (6, 7)] {
        assert_ne!(h.cell(x, y).unwrap().bg, card, "({x}, {y})");
    }
    assert_ne!(
        h.document().resolved_style(backdrop).unwrap().background,
        None
    );
}

#[test]
fn the_backdrop_dims_the_text_behind_it() {
    let open = state(false);
    let mut h = harness(open, true, state(0));
    let lit = h.cell(0, 0).unwrap().fg.unwrap();
    open.set(true);
    let dimmed = h.cell(0, 0).unwrap();
    assert_eq!(dimmed.text, "o");
    assert!(
        dimmed.fg.unwrap().r < lit.r,
        "{:?} under the modal, {lit:?} without",
        dimmed.fg
    );
}

#[test]
fn the_backdrop_is_the_background_at_partial_alpha() {
    let mut h = Harness::new(24, 8, || {
        install_theme(ringed());
        let mut dimmed = Style::new();
        dimmed.background(Color::var("--background").with_alpha(0.6));
        view! {
            box {
                box { test_id: "probe", style: dimmed.clone() },
                Modal { open: state(true), text("inside") },
            }
        }
    });
    let backdrop = backdrop(&mut h).unwrap();
    let probe = h.find_attr("test_id", "probe").unwrap();
    let doc = h.document();
    assert_eq!(
        doc.resolved_style(backdrop).unwrap().background,
        doc.resolved_style(probe).unwrap().background
    );
}

#[test]
fn focus_moves_inside_and_returns_to_the_opener_on_close() {
    let open = state(false);
    let mut h = harness(open, true, state(0));
    let opener = h.find_attr("test_id", "opener").unwrap();
    h.focus(opener);
    open.set(true);
    h.screen();
    assert_ne!(h.document().focused(), Some(opener));
    h.press(KeyCode::Tab);
    assert_ne!(h.document().focused(), Some(opener));

    h.press(KeyCode::Enter);
    assert!(!open.get());
    h.screen();
    assert_eq!(h.document().focused(), Some(opener));
}

#[test]
fn escape_and_a_press_outside_close_a_dismissible_modal() {
    let (open, opened) = (state(true), state(0));
    let mut h = harness(open, true, opened);
    h.press(KeyCode::Esc);
    assert!(!open.get());

    open.set(true);
    h.click_text("Sure?");
    assert!(open.get());
    h.click(0, 7);
    assert!(!open.get());

    // The opener sits under the backdrop; the press that closes the modal does not click it.
    open.set(true);
    h.click_text("opener");
    assert!(!open.get());
    assert_eq!(opened.get(), 0);
}

#[test]
fn on_dismiss_hears_escape_and_a_press_outside_but_not_closing_from_code() {
    let (open, dismissed) = (state(true), state(0));
    let mut h = counting_dismissals(open, true, state(0), dismissed);
    h.press(KeyCode::Esc);
    assert_eq!(dismissed.get(), 1);

    open.set(true);
    h.click(0, 7);
    assert_eq!(dismissed.get(), 2);

    open.set(true);
    h.click_text("Close");
    assert!(!open.get());
    open.set(true);
    h.screen();
    open.set(false);
    assert_eq!(dismissed.get(), 2);
}

#[test]
fn a_modal_that_is_not_dismissible_stays_open() {
    let (open, dismissed) = (state(true), state(0));
    let mut h = counting_dismissals(open, false, state(0), dismissed);
    h.press(KeyCode::Esc);
    h.click(0, 7);
    assert!(open.get());
    assert_eq!(dismissed.get(), 0);
    h.click_text("Close");
    assert!(!open.get());
}

#[test]
fn the_modal_takes_the_theme_it_is_declared_in() {
    let mut palette = Palette::light();
    palette.popover = Color::red();
    let scoped = Theme {
        palette,
        ..Theme::light()
    };
    let mut h = Harness::new(24, 8, move || {
        install_theme(ringed());
        view! {
            box {
                ThemeScope {
                    theme: scoped.clone(),
                    Modal { open: state(true), text("inside") },
                },
            }
        }
    });
    let backdrop = backdrop(&mut h).unwrap();
    let doc = h.document();
    let card = doc.get_node(backdrop).unwrap().children[0];
    let panel = doc.get_node(card).unwrap().children[0];
    assert_eq!(
        doc.resolved_style(panel).unwrap().background,
        Some(ResolvedColor::red())
    );
}

#[test]
fn a_modal_taller_than_the_screen_stays_on_it_with_its_content_scrolling() {
    let mut h = Harness::new(24, 8, || {
        install_theme(ringed());
        view! {
            Modal {
                open: state(true),
                style: shrinking(),
                Scrollable {
                    style: shrinking(),
                    each _, i in 0..20 key = i {
                        text(format!("line {i}"))
                    },
                },
            }
        }
    });
    assert_eq!(h.find_text("line 0").map(|(_, y)| y), Some(1));
    assert_eq!(h.find_text("line 5").map(|(_, y)| y), Some(6));
    assert!(h.find_text("line 7").is_none());
}

fn shrinking() -> Style {
    let mut style = Style::new();
    style.min_height(tuidom::style::Length::Cells(0));
    style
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

#[test]
fn the_card_is_filled_with_the_popover_color() {
    let mut h = harness(state(true), true, state(0));
    assert_eq!(
        h.cell(6, 3).unwrap().bg,
        Some(shown(&ringed(), "--popover"))
    );
    assert_eq!(
        h.cell(6, 2).unwrap().bg,
        Some(shown(&ringed(), "--popover"))
    );
}

/// A modal with a text input and a button, counting submits and button presses.
fn form(submitted: Signal<u32>, pressed: Signal<u32>, field_submitted: Signal<u32>) -> Harness {
    Harness::new(30, 12, move || {
        install_theme(ringed());
        view! {
            Modal {
                open: state(true),
                on_submit: move |_| submitted.update(|n| *n += 1),
                TextInput {
                    value: state(String::new()),
                    on_submit: move |_| field_submitted.update(|n| *n += 1),
                },
                Button { label: "Save".to_string(), on_press: move |_| pressed.update(|n| *n += 1) },
            }
        }
    })
}

#[test]
fn enter_in_a_field_submits_the_form_after_the_field() {
    let (submitted, pressed, field) = (state(0), state(0), state(0));
    let mut h = form(submitted, pressed, field);
    h.screen();
    h.press(KeyCode::Enter);
    assert_eq!((field.get(), submitted.get(), pressed.get()), (1, 1, 0));
}

#[test]
fn enter_on_a_button_presses_only_the_button() {
    let (submitted, pressed, field) = (state(0), state(0), state(0));
    let mut h = form(submitted, pressed, field);
    h.screen();
    h.press(KeyCode::Tab);
    h.press(KeyCode::Enter);
    assert_eq!((field.get(), submitted.get(), pressed.get()), (0, 0, 1));
}
