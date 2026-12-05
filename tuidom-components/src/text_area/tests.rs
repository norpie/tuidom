use tuidom::event::KeyCode;
use tuidom::style::{AlignItems, FlexDirection, Length, Style};
use tuidom::{NodeId, NodeKindView};
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, state, view};

use super::*;
use crate::fact_line::{Fact, FactLine, FactLineProps};
use crate::label::LabelTone;
use crate::test_support::{literal, shown};
use crate::theme::{FocusMark, Palette, Shape, Surface, Theme, install_theme};

fn bordered() -> Theme {
    Theme {
        shape: Shape {
            field: Surface::Bordered,
            ..Shape::default()
        },
        ..Theme::dark()
    }
}

/// A bordered area, `rows` tall, over a focusable box to tab to.
fn harness(value: Signal<String>, rows: u16) -> Harness {
    mount(value, rows, true)
}

fn mount(value: Signal<String>, rows: u16, wrap: bool) -> Harness {
    Harness::new(12, 10, move || {
        install_theme(bordered());
        let mut host = Style::new();
        host.flex_direction(FlexDirection::Column);
        host.align_items(AlignItems::FlexStart);
        host.width(Length::Percent(100.0));
        view! {
            box {
                style: host.clone(),
                TextArea {
                    value: value,
                    rows: rows,
                    wrap: wrap,
                    placeholder: "Notes".to_string(),
                },
                box { test_id: "after", focusable: true, text("after") },
            }
        }
    })
}

/// The first node of the mounted tree that `test` picks.
fn find(h: &mut Harness, test: impl Fn(&NodeKindView) -> bool) -> NodeId {
    let doc = h.document();
    let mut pending = vec![doc.root()];
    while let Some(node) = pending.pop() {
        let view = doc.get_node(node).unwrap();
        if test(&view.kind) {
            return node;
        }
        pending.extend(view.children);
    }
    panic!("no such node mounted");
}

fn input(h: &mut Harness) -> NodeId {
    find(h, |kind| matches!(kind, NodeKindView::Input { .. }))
}

fn rows(h: &mut Harness, range: std::ops::Range<u16>) -> Vec<String> {
    range.map(|y| h.row(y)).collect()
}

#[test]
fn it_is_rows_tall_with_the_placeholder_at_the_top() {
    let mut h = harness(state(String::new()), 3);
    assert_eq!(
        rows(&mut h, 0..6),
        [
            "╭──────────╮",
            "│ Notes    │",
            "│          │",
            "│          │",
            "╰──────────╯",
            "after",
        ]
    );
    let placeholder = find(
        &mut h,
        |kind| matches!(kind, NodeKindView::Text { content, .. } if &**content == "Notes"),
    );
    assert_eq!(
        h.document().resolved_style(placeholder).unwrap().color,
        literal(&Palette::dark().muted_foreground)
    );
}

#[test]
fn enter_breaks_the_line_and_writes_the_callers_signal() {
    let value = state(String::new());
    let mut h = harness(value, 3);
    let input = input(&mut h);
    h.focus(input);
    h.type_text("one");
    h.press(KeyCode::Enter);
    h.type_text("two");
    assert_eq!(value.get(), "one\ntwo");
    assert_eq!(h.row(1), "│ one      │");
    assert_eq!(h.row(2), "│ two      │");

    value.set("x\ny\nz".to_string());
    assert_eq!(
        rows(&mut h, 1..4),
        ["│ x        │", "│ y        │", "│ z        │"]
    );
}

#[test]
fn up_and_down_stay_inside_and_tab_leaves() {
    let value = state("one\ntwo".to_string());
    let mut h = harness(value, 3);
    let input = input(&mut h);
    h.focus(input);
    h.press(KeyCode::Down);
    h.press(KeyCode::Down);
    assert_eq!(h.document().focused(), Some(input));
    h.press(KeyCode::Up);
    h.press(KeyCode::Up);
    assert_eq!(h.document().focused(), Some(input));

    h.press(KeyCode::Tab);
    let after = h.find_attr("test_id", "after").unwrap();
    assert_eq!(h.document().focused(), Some(after));
}

#[test]
fn more_lines_than_rows_scroll_to_keep_the_cursor_in_view() {
    let value = state(String::new());
    let mut h = harness(value, 3);
    let input = input(&mut h);
    h.focus(input);
    for line in ["a", "b", "c", "d"] {
        h.type_text(line);
        h.press(KeyCode::Enter);
    }
    h.type_text("e");
    // The bar takes the column kept for it, so it covers no text.
    assert_eq!(
        rows(&mut h, 1..4),
        ["│ c      ░ │", "│ d      █ │", "│ e      █ │"]
    );
    assert_eq!(h.row(5), "after");

    for _ in 0..4 {
        h.press(KeyCode::Up);
    }
    assert_eq!(
        rows(&mut h, 1..4),
        ["│ a      █ │", "│ b      █ │", "│ c      ░ │"]
    );
}

#[test]
fn the_wheel_scrolls_the_lines_past_its_rows() {
    let value = state("a\nb\nc\nd\ne".to_string());
    let mut h = harness(value, 3);
    assert_eq!(h.row(1), "│ a      █ │");
    h.scroll(3, 2, -1);
    h.scroll(3, 2, -1);
    assert_eq!(
        rows(&mut h, 1..4),
        ["│ c      ░ │", "│ d      █ │", "│ e      █ │"]
    );
    assert_eq!(h.row(5), "after");
}

#[test]
fn a_stretched_area_shows_more_rows_with_its_text_at_the_top() {
    let value = state("top".to_string());
    let mut h = Harness::new(12, 8, move || {
        install_theme(bordered());
        let mut host = Style::new();
        host.height(Length::Cells(7));
        host.width(Length::Percent(100.0));
        view! { box { style: host.clone(), TextArea { value: value, rows: 2 } } }
    });
    assert_eq!(h.row(1), "│ top      │");
    assert_eq!(h.row(5), "│          │");
    assert_eq!(h.row(6), "╰──────────╯");

    let input = input(&mut h);
    h.focus(input);
    h.press(KeyCode::End);
    for line in ["1", "2", "3", "4"] {
        h.press(KeyCode::Enter);
        h.type_text(line);
    }
    assert_eq!(h.row(1), "│ top      │");
    assert_eq!(h.row(5), "│ 4        │");
}

#[test]
fn it_takes_a_label_and_an_error_like_a_text_input() {
    let mut h = Harness::new(12, 8, || {
        install_theme(bordered());
        let mut host = Style::new();
        host.align_items(AlignItems::FlexStart);
        host.width(Length::Percent(100.0));
        view! {
            box {
                style: host.clone(),
                TextArea {
                    value: state(String::new()),
                    rows: 2,
                    label: "Notes".to_string(),
                    error: "Too short".to_string(),
                },
            }
        }
    });
    assert_eq!(h.row(0).trim_end(), "Notes");
    assert_eq!(h.row(1), "╭──────────╮");
    assert_eq!(h.row(4), "╰──────────╯");
    assert_eq!(h.row(5).trim_end(), "Too short");

    h.click_text("Notes");
    let input = input(&mut h);
    assert_eq!(h.document().focused(), Some(input));
}

#[test]
fn a_disabled_area_cannot_be_focused_or_edited() {
    let value = state("x".to_string());
    let mut h = Harness::new(12, 6, move || {
        install_theme(bordered());
        view! { TextArea { value: value, disabled: true } }
    });
    h.click(2, 1);
    h.click(2, 3);
    assert_eq!(h.document().focused(), None);
    h.type_text("y");
    assert_eq!(value.get(), "x");
}

#[test]
fn long_lines_wrap_at_the_areas_width() {
    let value = state("one two three four".to_string());
    let mut h = harness(value, 3);
    let input = input(&mut h);
    h.focus(input);
    assert_eq!(
        rows(&mut h, 1..4),
        ["│ one two  │", "│ three    │", "│ four     │"]
    );
    h.press(KeyCode::Up);
    h.press(KeyCode::End);
    h.type_text("!");
    // The space a row breaks after belongs to that row, so End lands past it.
    assert_eq!(value.get(), "one two three !four");
}

#[test]
fn without_wrap_long_lines_scroll_sideways() {
    let value = state("one two three four".to_string());
    let mut h = mount(value, 3, false);
    let input = input(&mut h);
    h.focus(input);
    h.press(KeyCode::End);
    assert_eq!(
        rows(&mut h, 1..4),
        ["│ e four   │", "│          │", "│          │"]
    );
}

#[test]
fn a_focused_flat_area_draws_the_bar_the_full_height_of_its_rows() {
    let theme = Theme {
        shape: Shape {
            focus: FocusMark::Bar,
            ..Shape::default()
        },
        ..Theme::dark()
    };
    let value = state(String::new());
    let mut h = Harness::new(12, 6, {
        let theme = theme.clone();
        move || {
            install_theme(theme.clone());
            let mut host = Style::new();
            host.flex_direction(FlexDirection::Column);
            host.align_items(AlignItems::FlexStart);
            host.width(Length::Percent(100.0));
            view! { box { style: host.clone(), TextArea { value: value, rows: 3 } } }
        }
    });
    let input = input(&mut h);
    assert_eq!(h.cell(0, 1).unwrap().text.trim(), "");
    h.focus(input);
    let ring = Some(shown(&theme, "--ring"));
    for y in 0..4 {
        let cell = h.cell(0, y).unwrap();
        assert_eq!(cell.text, "\u{2503}", "row {y}");
        assert_eq!(cell.fg, ring, "row {y}");
    }
    assert_eq!(h.cell(0, 4).unwrap().text, "\u{2579}");
    assert_eq!(h.cell(0, 4).unwrap().fg, ring);
    let behind = Some(shown(&theme, "--background"));
    for y in 0..5 {
        assert_eq!(h.cell(0, y).unwrap().bg, behind, "row {y}");
    }
    assert_eq!(h.cell(1, 1).unwrap().bg, Some(shown(&theme, "--input")));
    assert_eq!(h.cell(1, 4).unwrap().text, "\u{2580}");
    assert_eq!(h.cell(0, 5).unwrap().text.trim(), "");
}

/// A flat area of `rows` growing to `max_rows`, over a node to read its height from, in a
/// 12 by 10 screen.
fn growing(value: Signal<String>, rows: u16, max_rows: u16) -> Harness {
    Harness::new(12, 10, move || {
        install_theme(Theme::dark());
        let mut host = Style::new();
        host.flex_direction(FlexDirection::Column);
        host.align_items(AlignItems::FlexStart);
        host.width(Length::Percent(100.0));
        view! {
            box {
                style: host.clone(),
                TextArea { value: value, rows: rows, max_rows: max_rows },
                text("below"),
            }
        }
    })
}

fn row_of(h: &mut Harness, text: &str) -> Option<u16> {
    (0..10).find(|&y| h.row(y).trim() == text)
}

#[test]
fn a_growing_area_follows_its_lines_up_to_max_rows_then_scrolls() {
    let value = state(String::new());
    let mut h = growing(value, 1, 3);
    assert_eq!(row_of(&mut h, "below"), Some(3));
    let input = input(&mut h);
    h.focus(input);
    h.type_text("a");
    assert_eq!(row_of(&mut h, "below"), Some(3));
    h.press(KeyCode::Enter);
    h.type_text("b");
    assert_eq!(row_of(&mut h, "below"), Some(4));
    h.press(KeyCode::Enter);
    h.type_text("c");
    assert_eq!(row_of(&mut h, "below"), Some(5));
    h.press(KeyCode::Enter);
    h.type_text("d");
    assert_eq!(row_of(&mut h, "below"), Some(5));
    assert_eq!(
        rows(&mut h, 1..4),
        ["┃  b     ░", "┃  c     █", "┃  d     █"]
    );

    h.press(KeyCode::Backspace);
    h.press(KeyCode::Backspace);
    assert_eq!(value.get(), "a\nb\nc");
    assert_eq!(row_of(&mut h, "below"), Some(5));
    h.press(KeyCode::Backspace);
    h.press(KeyCode::Backspace);
    assert_eq!(value.get(), "a\nb");
    assert_eq!(row_of(&mut h, "below"), Some(4));
}

#[test]
fn a_growing_area_grows_on_enter_before_anything_is_typed_on_the_new_line() {
    let value = state(String::new());
    let mut h = growing(value, 1, 3);
    let input = input(&mut h);
    h.focus(input);
    h.type_text("a");
    h.press(KeyCode::Enter);
    assert_eq!(row_of(&mut h, "below"), Some(4));
    assert_eq!(h.row(1).trim_end(), "┃  a");
}

#[test]
fn a_growing_area_counts_a_wrapped_line_as_its_rows() {
    let value = state("one two three four".to_string());
    let mut h = growing(value, 1, 5);
    assert_eq!(row_of(&mut h, "below"), Some(5));
}

#[test]
fn an_area_without_max_rows_stays_rows_tall() {
    let value = state("a\nb\nc\nd".to_string());
    let mut h = growing(value, 2, 0);
    assert_eq!(row_of(&mut h, "below"), Some(4));
}

#[test]
fn no_footer_leaves_no_blank_row() {
    let value = state("hi".to_string());
    let mut h = growing(value, 1, 4);
    assert_eq!(row_of(&mut h, "below"), Some(3));
}

fn with_footer(focus: FocusMark) -> Harness {
    let theme = Theme {
        shape: Shape {
            focus,
            ..Shape::default()
        },
        ..Theme::dark()
    };
    Harness::new(12, 8, move || {
        install_theme(theme.clone());
        let mut host = Style::new();
        host.flex_direction(FlexDirection::Column);
        host.align_items(AlignItems::FlexStart);
        host.width(Length::Percent(100.0));
        view! {
            box {
                style: host.clone(),
                TextArea {
                    value: state("hi".to_string()),
                    rows: 1,
                    max_rows: 4,
                    footer: view! { FactLine { facts: vec![Fact::new("Build").tone(LabelTone::Accent)] } },
                },
                text("below"),
            }
        }
    })
}

#[test]
fn a_footer_sits_inside_the_fill_after_a_blank_row() {
    let mut h = with_footer(FocusMark::Ring);
    assert_eq!(h.row(0).trim(), "");
    assert_eq!(h.row(1).trim_end(), " hi");
    assert_eq!(h.row(2).trim(), "");
    assert_eq!(h.row(3).trim_end(), " Build");
    assert_eq!(h.row(4).trim(), "\u{2580}".repeat(12));
    assert_eq!(h.row(5).trim(), "below");
    let fill = Some(shown(&Theme::dark(), "--input"));
    for y in 0..4 {
        for x in 0..12 {
            assert_eq!(h.cell(x, y).unwrap().bg, fill, "({x}, {y})");
        }
    }
}

#[test]
fn a_focused_flat_area_draws_the_bar_down_its_footer_too() {
    let mut h = with_footer(FocusMark::Bar);
    let input = input(&mut h);
    h.focus(input);
    let ring = Some(shown(&Theme::dark(), "--ring"));
    for y in 0..4 {
        let cell = h.cell(0, y).unwrap();
        assert_eq!(cell.text, "\u{2503}", "row {y}");
        assert_eq!(cell.fg, ring, "row {y}");
    }
    assert_eq!(h.row(3).trim_end(), "\u{2503}  Build");
    assert_eq!(h.cell(0, 4).unwrap().text, "\u{2579}");
}

fn submitting(value: Signal<String>, submitted: Signal<u32>, submit_on_enter: bool) -> Harness {
    Harness::new(12, 10, move || {
        install_theme(bordered());
        view! {
            TextArea {
                value: value,
                submit_on_enter: submit_on_enter,
                on_submit: move |_| submitted.update(|n| *n += 1),
            }
        }
    })
}

#[test]
fn plain_enter_submits_a_submitting_area_and_alt_enter_breaks_a_line() {
    let value = state(String::new());
    let submitted = state(0);
    let mut h = submitting(value, submitted, true);
    let input = input(&mut h);
    h.focus(input);
    h.type_text("one");
    h.press(KeyCode::Enter);
    assert_eq!(submitted.get(), 1);
    assert_eq!(value.get(), "one");

    h.press_with(KeyCode::Enter, tuidom::event::KeyModifiers::ALT);
    h.type_text("two");
    assert_eq!(submitted.get(), 1);
    assert_eq!(value.get(), "one\ntwo");
}

#[test]
fn a_plain_area_breaks_the_line_and_never_submits() {
    let value = state(String::new());
    let submitted = state(0);
    let mut h = submitting(value, submitted, false);
    let input = input(&mut h);
    h.focus(input);
    h.type_text("one");
    h.press(KeyCode::Enter);
    h.type_text("two");
    assert_eq!(value.get(), "one\ntwo");
    assert_eq!(submitted.get(), 0);
}
