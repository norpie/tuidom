use tuidom::event::KeyCode;
use tuidom::spans::{Span, SpanStyle};
use tuidom::style::{FlexDirection, Length, Style};
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, state, view};

use super::*;
use crate::theme::{Theme, install_theme};

/// `fn` in bold, the rest plain: a stand-in for a highlighter.
fn highlight(line: &str) -> Vec<Span> {
    match line.strip_prefix("fn") {
        Some(rest) => vec![
            Span::new("fn", SpanStyle::default().bold()),
            Span::plain(rest),
        ],
        None => vec![Span::plain(line)],
    }
}

fn numbered(count: usize) -> Signal<Vec<String>> {
    state((0..count).map(|i| format!("fn f{i}() {{}}")).collect())
}

/// A focusable box above a four-row code view of `lines`.
fn harness(lines: Signal<Vec<String>>, numbers: bool) -> Harness {
    Harness::new(24, 5, move || {
        install_theme(Theme::dark());
        let mut column = Style::new();
        column.flex_direction(FlexDirection::Column);
        let mut sized = Style::new();
        sized.width(Length::Cells(24));
        sized.height(Length::Cells(4));
        view! {
            box {
                style: column.clone(),
                box { test_id: "above", focusable: true, text("above") },
                CodeView {
                    count: lines.with(Vec::len),
                    line: move |i: usize| lines.with(|lines: &Vec<String>| highlight(&lines[i])),
                    numbers: numbers,
                    style: sized.clone(),
                },
            }
        }
    })
}

fn focus(h: &mut Harness) {
    let above = h.find_attr("test_id", "above").unwrap();
    h.focus(above);
    h.press(KeyCode::Tab);
}

/// Row `y` without the scrollbar in the last column.
fn row(h: &mut Harness, y: u16) -> String {
    let row: String = h.row(y).chars().take(23).collect();
    row.trim_end().to_string()
}

#[test]
fn lines_are_numbered_in_a_gutter_as_wide_as_the_last_number() {
    let mut h = harness(numbered(12), true);
    assert_eq!(row(&mut h, 1), " 1 fn f0() {}");
    focus(&mut h);
    h.press(KeyCode::End);
    assert_eq!(row(&mut h, 4), "12 fn f11() {}");
}

#[test]
fn each_span_is_drawn_in_its_own_style() {
    let mut h = harness(numbered(3), false);
    assert_eq!(row(&mut h, 1), "fn f0() {}");
    assert!(h.cell(0, 1).unwrap().bold);
    assert!(h.cell(1, 1).unwrap().bold);
    assert!(!h.cell(3, 1).unwrap().bold);
}

#[test]
fn a_line_redraws_when_what_it_read_changes() {
    let lines = numbered(3);
    let mut h = harness(lines, false);
    h.row(0);
    let before = h.document().node_at(0, 2).unwrap();
    lines.update(|lines| lines[1] = "let x = 1;".to_string());
    assert_eq!(row(&mut h, 2), "let x = 1;");
    assert!(!h.cell(0, 2).unwrap().bold);
    // Patched in place, so a selection or anything else held on the node survives.
    assert_eq!(h.document().node_at(0, 2), Some(before));
}

#[test]
fn arrows_scroll_a_line_and_leave_focus_at_the_top() {
    let mut h = harness(numbered(10), false);
    focus(&mut h);
    h.press(KeyCode::Down);
    assert_eq!(row(&mut h, 1), "fn f1() {}");
    h.press(KeyCode::Up);
    h.press(KeyCode::Up);
    let above = h.find_attr("test_id", "above").unwrap();
    assert_eq!(h.document().focused(), Some(above));
}

#[test]
fn a_long_line_is_cut_at_the_edge() {
    let lines = state(vec!["x".repeat(40)]);
    let mut h = harness(lines, false);
    assert_eq!(h.row(1), "x".repeat(24));
}
