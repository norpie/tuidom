use tuidom::NodeId;
use tuidom::event::KeyCode;
use tuidom::style::{FlexDirection, Length, Style};
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, state, view};

use super::*;
use crate::test_support::{cell, shown};
use crate::theme::{Theme, install_theme};

/// A focusable box above a five-row log of `lines`.
fn harness(lines: Signal<Vec<String>>) -> Harness {
    Harness::new(20, 6, move || {
        install_theme(Theme::dark());
        view! {
            box {
                style: column(),
                box { "test_id": "above", focusable: true, text("above") },
                LogView {
                    count: lines.with(Vec::len),
                    line: move |i: usize| lines.with(|lines: &Vec<String>| lines[i].clone()),
                    style: sized(),
                },
            }
        }
    })
}

fn column() -> Style {
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style
}

fn sized() -> Style {
    let mut style = Style::new();
    style.width(Length::Cells(20));
    style.height(Length::Cells(5));
    style
}

fn numbered(count: usize) -> Signal<Vec<String>> {
    state((0..count).map(|i| format!("line {i}")).collect())
}

fn push(lines: Signal<Vec<String>>) {
    lines.update(|lines| lines.push(format!("line {}", lines.len())));
}

/// The log's focusable frame, below the box above it.
fn log(h: &mut Harness) -> NodeId {
    let above = h.find_attr("test_id", "above").unwrap();
    let doc = h.document();
    let column = doc.node(above).unwrap().parent.unwrap();
    doc.node(column).unwrap().children[1]
}

/// Log row `y`, one to five, without the scrollbar in the last column.
fn row(h: &mut Harness, y: i32) -> String {
    let row: String = h.row(y).chars().take(19).collect();
    row.trim_end().to_string()
}

#[test]
fn a_log_mounted_with_more_lines_than_fit_shows_its_end() {
    let mut h = harness(numbered(20));
    assert_eq!(row(&mut h, 5), "line 19");
    assert_eq!(row(&mut h, 1), "line 15");
}

#[test]
fn a_log_at_its_end_follows_new_lines() {
    let lines = numbered(3);
    let mut h = harness(lines);
    assert_eq!(row(&mut h, 1), "line 0");

    for _ in 0..4 {
        push(lines);
    }
    assert_eq!(row(&mut h, 5), "line 6");
    assert!(h.find_text("new line").is_none());
}

#[test]
fn a_log_scrolled_up_stays_put_and_counts_new_lines() {
    let lines = numbered(20);
    let mut h = harness(lines);
    h.wheel(2, 3, 3);
    assert_eq!(row(&mut h, 1), "line 12");

    push(lines);
    assert_eq!(row(&mut h, 1), "line 12");
    assert_eq!(row(&mut h, 5).trim_start(), "↓ 1 new line");

    push(lines);
    assert_eq!(row(&mut h, 5).trim_start(), "↓ 2 new lines");
    assert_eq!(
        cell(&mut h, "↓").fg,
        Some(shown(&Theme::dark(), "--primary-foreground"))
    );
}

#[test]
fn end_follows_again_and_clears_the_count() {
    let lines = numbered(20);
    let mut h = harness(lines);
    let log = log(&mut h);
    h.focus(log);
    h.press(KeyCode::Home);
    assert_eq!(row(&mut h, 1), "line 0");
    push(lines);
    assert!(h.find_text("↓ 1 new line").is_some());

    h.press(KeyCode::End);
    assert_eq!(row(&mut h, 5), "line 20");
    assert!(h.find_text("new line").is_none());

    push(lines);
    assert_eq!(row(&mut h, 5), "line 21");
}

#[test]
fn clicking_the_count_follows_again() {
    let lines = numbered(20);
    let mut h = harness(lines);
    h.wheel(2, 3, 5);
    push(lines);
    push(lines);

    h.click_text("2 new lines");
    assert_eq!(row(&mut h, 5), "line 21");
    push(lines);
    assert_eq!(row(&mut h, 5), "line 22");
}

#[test]
fn scrolling_back_to_the_bottom_follows_again() {
    let lines = numbered(20);
    let mut h = harness(lines);
    h.wheel(2, 3, 2);
    push(lines);
    // The count takes the bottom row, so the bottom is one line further.
    h.wheel(2, 3, -10);
    assert!(h.find_text("new line").is_none());

    push(lines);
    assert_eq!(row(&mut h, 5), "line 21");
}

#[test]
fn arrows_scroll_a_line_and_leave_focus_at_the_top() {
    let mut h = harness(numbered(20));
    let log = log(&mut h);
    h.focus(log);

    h.press(KeyCode::Up);
    assert_eq!(row(&mut h, 1), "line 14");
    h.press(KeyCode::Down);
    assert_eq!(row(&mut h, 1), "line 15");

    h.press(KeyCode::Home);
    h.press(KeyCode::Up);
    let above = h.find_attr("test_id", "above").unwrap();
    assert_eq!(h.document().focused(), Some(above));
}

#[test]
fn page_keys_scroll_a_screenful() {
    let mut h = harness(numbered(20));
    let log = log(&mut h);
    h.focus(log);

    h.press(KeyCode::PageUp);
    assert_eq!(row(&mut h, 1), "line 10");
    h.press(KeyCode::PageDown);
    assert_eq!(row(&mut h, 1), "line 15");
}

#[test]
fn a_long_line_is_cut_at_the_edge() {
    let lines = state(vec!["x".repeat(40)]);
    let mut h = harness(lines);
    assert_eq!(h.row(1).trim_end(), "x".repeat(20));
}
