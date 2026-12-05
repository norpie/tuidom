use tuidom::event::KeyCode;
use tuidom::style::{AlignItems, Length, ResolvedStyle, Style};
use tuidom::{NodeId, NodeKindView};
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, state, view};

use super::*;
use crate::test_support::{field_of, literal, shown};
use crate::theme::{FocusMark, Palette, Shape, Surface, Theme, install_theme};

/// A full-width host that does not stretch the field vertically.
fn harness(theme: Theme, field: impl Fn() -> View + Send + Sync + 'static) -> Harness {
    Harness::new(12, 4, move || {
        install_theme(theme);
        let mut host = Style::new();
        host.width(Length::Percent(100.0));
        host.align_items(AlignItems::FlexStart);
        view! { box { test_id: "host", style: host.clone(), { field() } } }
    })
}

fn surfaced(surface: Surface) -> Theme {
    Theme {
        shape: Shape {
            field: surface,
            focus: FocusMark::Ring,
            ..Shape::default()
        },
        ..ringed()
    }
}

/// The field's frame and its input node.
fn nodes(h: &mut Harness) -> (NodeId, NodeId) {
    let host = h.find_attr("test_id", "host").unwrap();
    let frame = field_of(h, host);
    let doc = h.document();
    let line = doc.get_node(frame).unwrap().children[0];
    let input = *doc.get_node(line).unwrap().children.last().unwrap();
    (frame, input)
}

/// The text node showing `content`, which the input laid over it hides from hit testing.
fn text_node(h: &mut Harness, content: &str) -> NodeId {
    let host = h.find_attr("test_id", "host").unwrap();
    let doc = h.document();
    let mut pending = vec![host];
    while let Some(node) = pending.pop() {
        let view = doc.get_node(node).unwrap();
        if matches!(&view.kind, NodeKindView::Text { content: c, .. } if &**c == content) {
            return node;
        }
        pending.extend(view.children);
    }
    panic!("no text node shows {content:?}");
}

fn resolved(h: &Harness, node: NodeId) -> ResolvedStyle {
    h.document().resolved_style(node).unwrap()
}

fn named(value: Signal<String>) -> impl Fn() -> View + Send + Sync {
    move || view! { TextInput { value: value, placeholder: "Name".to_string() } }
}

#[test]
fn a_bordered_field_fills_its_container_and_shows_the_placeholder_while_empty() {
    let mut h = harness(surfaced(Surface::Bordered), named(state(String::new())));
    assert_eq!(h.row(0), "╭──────────╮");
    assert_eq!(h.row(1), "│ Name     │");
    assert_eq!(h.row(2), "╰──────────╯");

    let placeholder = text_node(&mut h, "Name");
    assert_eq!(
        resolved(&h, placeholder).color,
        literal(&Palette::dark().muted_foreground)
    );
}

#[test]
fn typing_writes_the_callers_signal_and_hides_the_placeholder() {
    let value = state(String::new());
    let mut h = harness(ringed(), named(value));
    let (_, input) = nodes(&mut h);
    h.focus(input);
    h.type_text("Ada");
    assert_eq!(value.get(), "Ada");
    assert_eq!(h.row(0).trim_end(), " Ada");

    value.set("Grace".to_string());
    assert_eq!(h.row(0).trim_end(), " Grace");
    value.set(String::new());
    assert_eq!(h.row(0).trim_end(), " Name");
}

#[test]
fn a_masked_field_hides_its_value() {
    let value = state("pw".to_string());
    let mut h = harness(ringed(), move || {
        view! { TextInput { value: value, mask: Some('•') } }
    });
    assert_eq!(h.row(0).trim_end(), " ••");
}

#[test]
fn a_long_value_scrolls_instead_of_widening_the_field() {
    let value = state(String::new());
    let mut h = harness(ringed(), named(value));
    let (_, input) = nodes(&mut h);
    h.focus(input);
    h.type_text("abcdefghijkl");
    let row = h.row(0);
    assert!(row.starts_with(' '), "{row:?}");
    assert!(row.contains("ijkl") && !row.contains('a'), "{row:?}");
}

#[test]
fn clicking_the_frame_focuses_the_input() {
    let mut h = harness(ringed(), named(state(String::new())));
    let (_, input) = nodes(&mut h);
    h.click(0, 0);
    assert_eq!(h.document().focused(), Some(input));
}

#[test]
fn focus_rings_the_edge() {
    let mut h = harness(surfaced(Surface::Bordered), named(state(String::new())));
    let (frame, input) = nodes(&mut h);
    let dark = Palette::dark();
    assert_eq!(resolved(&h, frame).border_color, Some(literal(&dark.input)));
    h.focus(input);
    assert_eq!(resolved(&h, frame).border_color, Some(literal(&dark.ring)));
}

#[test]
fn a_disabled_field_cannot_be_focused_or_edited() {
    let value = state("x".to_string());
    let mut h = harness(surfaced(Surface::Bordered), move || {
        view! { TextInput { value: value, disabled: true } }
    });
    let (frame, input) = nodes(&mut h);
    h.click(0, 1);
    h.click(2, 1);
    assert_eq!(h.document().focused(), None);
    h.type_text("y");
    assert_eq!(value.get(), "x");

    let dark = Palette::dark();
    assert_eq!(
        resolved(&h, frame).border_color,
        Some(literal(&dark.border))
    );
    assert_eq!(resolved(&h, input).color, literal(&dark.muted_foreground));
}

#[test]
fn unbordered_surfaces_fill_with_the_input_color() {
    for surface in [Surface::HalfBlock, Surface::Flat] {
        let mut h = harness(surfaced(surface), named(state(String::new())));
        let (frame, _) = nodes(&mut h);
        assert_eq!(
            resolved(&h, frame).background,
            Some(literal(&Palette::dark().input)),
            "{surface:?}"
        );
        assert_eq!(h.row(1).trim_end(), "", "{surface:?}");
        assert!(h.row(0).contains("Name"), "{surface:?}");
    }
}

#[test]
fn a_flat_field_tints_its_fill_toward_the_ring_while_focused() {
    let mut h = harness(surfaced(Surface::Flat), named(state(String::new())));
    let (_, input) = nodes(&mut h);
    let unfocused = h.cell(0, 0).unwrap().bg.unwrap();
    h.focus(input);
    let focused = h.cell(0, 0).unwrap().bg.unwrap();
    assert!(
        focused.r > unfocused.r,
        "{focused:?} focused, {unfocused:?} not"
    );
    assert_eq!(
        resolved(&h, input).color,
        literal(&Palette::dark().foreground)
    );
}

#[test]
fn the_style_prop_merges_over_the_frame() {
    let mut h = harness(surfaced(Surface::Bordered), || {
        let mut narrow = Style::new();
        narrow.width(Length::Cells(6));
        view! { TextInput { value: state(String::new()), style: narrow.clone() } }
    });
    assert_eq!(h.row(0).trim_end(), "╭────╮");
}

#[test]
fn a_stretched_field_keeps_its_text_on_the_middle_row() {
    let mut h = Harness::new(12, 5, || {
        install_theme(ringed());
        // The input is out of flow, so its value gives the field no width; the host has to.
        let mut host = Style::new();
        host.width(Length::Percent(100.0));
        view! { box { style: host.clone(), TextInput { value: state("hi".to_string()) } } }
    });
    assert_eq!(h.row(1).trim_end(), "");
    assert_eq!(h.row(2).trim_end(), " hi");
    assert_eq!(h.row(3).trim_end(), "");
}

fn labeled_field(label: Signal<String>, disabled: bool) -> impl Fn() -> View + Send + Sync {
    move || {
        view! {
            TextInput {
                value: state(String::new()),
                label: label.get(),
                placeholder: "Ada".to_string(),
                disabled: disabled,
            }
        }
    }
}

/// The focused node, if it is an input.
fn focused_input(h: &mut Harness) -> Option<NodeId> {
    let doc = h.document();
    doc.focused()
        .filter(|&node| matches!(doc.get_node(node).unwrap().kind, NodeKindView::Input { .. }))
}

#[test]
fn a_label_sits_bold_above_the_field_and_a_click_on_it_focuses_the_input() {
    let mut h = harness(ringed(), labeled_field(state("Name".to_string()), false));
    assert_eq!(h.row(0).trim_end(), "Name");
    assert_eq!(h.row(1).trim_end(), " Ada");
    let label = text_node(&mut h, "Name");
    assert!(resolved(&h, label).bold);
    assert_eq!(
        resolved(&h, label).color,
        literal(&Palette::dark().foreground)
    );

    h.click_text("Name");
    assert!(focused_input(&mut h).is_some());
    h.type_text("x");
    assert_eq!(h.row(1).trim_end(), " x");
}

#[test]
fn a_disabled_fields_label_is_muted_and_does_not_focus_it() {
    let mut h = harness(ringed(), labeled_field(state("Name".to_string()), true));
    let label = text_node(&mut h, "Name");
    assert_eq!(
        resolved(&h, label).color,
        literal(&Palette::dark().muted_foreground)
    );
    h.click_text("Name");
    assert_eq!(focused_input(&mut h), None);
}

#[test]
fn renaming_the_label_keeps_the_field_and_its_focus() {
    let label = state("Name".to_string());
    let mut h = Harness::new(12, 4, move || {
        install_theme(ringed());
        view! { TextInput { value: state(String::new()), label: label.get() } }
    });
    h.click_text("Name");
    let input = focused_input(&mut h).unwrap();
    label.set("Full name".to_string());
    assert_eq!(h.row(0).trim_end(), "Full name");
    assert_eq!(focused_input(&mut h), Some(input));
}

fn checked(
    value: Signal<String>,
    error: Signal<String>,
) -> impl Fn() -> View + Send + Sync + 'static {
    move || {
        view! {
            TextInput {
                value: value,
                description: "Your full name".to_string(),
                error: error.get(),
            }
        }
    }
}

#[test]
fn the_description_shows_muted_below_and_an_error_replaces_it_in_destructive() {
    let error = state(String::new());
    let mut h = harness(
        surfaced(Surface::Bordered),
        checked(state(String::new()), error),
    );
    assert_eq!(h.row(3).trim_end(), "Your full na");
    let description = text_node(&mut h, "Your full name");
    assert_eq!(
        resolved(&h, description).color,
        literal(&Palette::dark().muted_foreground)
    );

    error.set("Required".to_string());
    assert_eq!(h.row(3).trim_end(), "Required");
    let message = text_node(&mut h, "Required");
    assert_eq!(
        resolved(&h, message).color,
        literal(&Palette::dark().destructive)
    );

    error.set(String::new());
    assert_eq!(h.row(3).trim_end(), "Your full na");
}

#[test]
fn a_field_with_no_text_around_it_has_no_message_row() {
    let error = state(String::new());
    let mut h = harness(surfaced(Surface::Bordered), move || {
        view! { TextInput { value: state(String::new()), error: error.get() } }
    });
    assert_eq!(h.row(3).trim_end(), "");
    error.set("Required".to_string());
    assert_eq!(h.row(3).trim_end(), "Required");
}

#[test]
fn an_error_coming_and_going_while_typing_keeps_the_input_and_its_focus() {
    let value = state(String::new());
    let mut h = harness(ringed(), move || {
        view! {
            TextInput {
                value: value,
                error: if value.get().is_empty() { "Required".to_string() } else { String::new() },
            }
        }
    });
    let (_, input) = nodes(&mut h);
    h.focus(input);
    h.type_text("a");
    assert!(h.find_text("Required").is_none());
    h.press(KeyCode::Backspace);
    assert!(h.find_text("Required").is_some());
    h.type_text("b");
    assert_eq!(h.document().focused(), Some(input));
    assert_eq!(value.get(), "b");
}

#[test]
fn an_error_marks_the_edge_and_a_focus_ring_outranks_it() {
    let error = state("Required".to_string());
    let mut h = harness(
        surfaced(Surface::Bordered),
        checked(state(String::new()), error),
    );
    let (frame, input) = nodes(&mut h);
    let dark = Palette::dark();
    assert_eq!(
        resolved(&h, frame).border_color,
        Some(literal(&dark.destructive))
    );
    h.focus(input);
    assert_eq!(resolved(&h, frame).border_color, Some(literal(&dark.ring)));
    h.document().blur();
    error.set(String::new());
    let _ = h.screen();
    assert_eq!(resolved(&h, frame).border_color, Some(literal(&dark.input)));
}

#[test]
fn an_error_colors_a_half_block_fields_inner_edge() {
    let mut h = harness(surfaced(Surface::HalfBlock), move || {
        view! { TextInput { value: state(String::new()), error: "Required".to_string() } }
    });
    let (frame, _) = nodes(&mut h);
    assert_eq!(
        resolved(&h, frame).half_block_inner_color,
        Some(literal(&Palette::dark().destructive))
    );
}

#[test]
fn an_error_tints_a_flat_fields_fill_unless_it_is_focused() {
    let fill = |error: &'static str, focus: bool| {
        let mut h = harness(surfaced(Surface::Flat), move || {
            view! { TextInput { value: state(String::new()), error: error.to_string() } }
        });
        if focus {
            let (_, input) = nodes(&mut h);
            h.focus(input);
        }
        h.cell(0, 0).unwrap().bg.unwrap()
    };
    let plain = fill("", false);
    let invalid = fill("Required", false);
    assert!(invalid.r > plain.r, "{invalid:?} invalid, {plain:?} not");
    assert_eq!(fill("Required", true), fill("", true));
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

fn barred() -> Theme {
    Theme {
        shape: Shape {
            focus: FocusMark::Bar,
            ..Shape::default()
        },
        ..Theme::dark()
    }
}

#[test]
fn a_focused_flat_field_draws_the_bar_in_the_ring_then_a_gap_then_the_text() {
    let theme = barred();
    let value = state("hi".to_string());
    let mut h = harness(theme.clone(), named(value));
    let (_, input) = nodes(&mut h);
    let fill = h.cell(1, 0).unwrap().bg.unwrap();
    assert_eq!(fill, shown(&theme, "--input"));
    let behind = Some(shown(&theme, "--background"));
    assert_eq!(h.cell(0, 0).unwrap().text.trim(), "");
    assert_eq!(h.cell(0, 0).unwrap().bg, behind);
    assert_eq!(h.find_text("hi"), Some((3, 0)));
    h.focus(input);
    let bar = h.cell(0, 0).unwrap();
    assert_eq!(bar.text, "\u{2503}");
    assert_eq!(bar.fg, Some(shown(&theme, "--ring")));
    assert_eq!(bar.bg, behind);
    assert_eq!(h.cell(1, 0).unwrap().text.trim(), "");
    assert_eq!(h.cell(1, 0).unwrap().bg, Some(fill));
    assert_eq!(h.find_text("hi"), Some((3, 0)));
}

#[test]
fn enter_calls_on_submit_and_leaves_the_value_alone() {
    let value = state(String::new());
    let submitted = state(0);
    let mut h = harness(ringed(), move || {
        view! { TextInput { value: value, on_submit: move |_| submitted.update(|n| *n += 1) } }
    });
    let (_, input) = nodes(&mut h);
    h.focus(input);
    h.type_text("Ada");
    h.press(KeyCode::Enter);
    assert_eq!(submitted.get(), 1);
    assert_eq!(value.get(), "Ada");
}
