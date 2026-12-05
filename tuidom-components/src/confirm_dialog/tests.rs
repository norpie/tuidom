use tuidom::event::KeyCode;
use tuidom::style::{ResolvedColor, Style};
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, state, view};

use super::*;
use crate::test_support::literal;
use crate::theme::{FocusMark, Palette, Shape, Theme, install_theme};

const LONG: &str = "Deleting this task also removes its comments, its attachments and its history \
                    from every project it belongs to.";

fn harness(
    open: Signal<bool>,
    message: &'static str,
    destructive: bool,
    results: Signal<Vec<bool>>,
) -> Harness {
    Harness::new(70, 14, move || {
        install_theme(ringed());
        view! {
            box {
                style: Style::new(),
                ConfirmDialog {
                    open: open,
                    title: "Delete task".to_string(),
                    message: message.to_string(),
                    confirm_label: "Delete".to_string(),
                    destructive: destructive,
                    on_result: move |confirmed| results.update(|r| r.push(confirmed)),
                },
            }
        }
    })
}

/// Where the last match of `label` is drawn, which for "Delete" is the button rather than the
/// title.
fn last_match(h: &mut Harness, label: &str) -> (i32, i32) {
    let screen = h.screen();
    let (y, line) = screen
        .lines()
        .enumerate()
        .filter(|(_, line)| line.contains(label))
        .last()
        .unwrap();
    let x = line[..line.rfind(label).unwrap()].chars().count();
    (x as i32, y as i32)
}

fn button_background(h: &mut Harness, label: &str) -> Option<ResolvedColor> {
    let (x, y) = last_match(h, label);
    let doc = h.document();
    let mut node = doc.node_at(x, y);
    while let Some(id) = node {
        if doc.is_focusable(id).unwrap() {
            return doc.resolved_style(id).unwrap().background;
        }
        node = doc.get_node(id).unwrap().parent;
    }
    None
}

#[test]
fn it_draws_the_title_message_and_both_buttons() {
    let mut h = harness(state(true), "This cannot be undone.", false, state(vec![]));
    assert_eq!(h.row(5).trim_end(), "                        Delete task");
    assert_eq!(
        h.row(7).trim_end(),
        "                        This cannot be undone."
    );
    assert_eq!(
        h.row(9).trim_end(),
        "                          Cancel      Delete"
    );
}

#[test]
fn focus_starts_on_cancel() {
    let (open, results) = (state(true), state(vec![]));
    let mut h = harness(open, "Sure?", true, results);
    h.screen();
    h.press(KeyCode::Enter);
    assert_eq!(results.get(), vec![false]);
    assert!(!open.get());
}

#[test]
fn every_way_out_gives_one_result_and_closes_it() {
    let (open, results) = (state(true), state(vec![]));
    let mut h = harness(open, "Sure?", false, results);
    let (x, y) = last_match(&mut h, "Delete");
    h.click(x, y);
    assert!(!open.get());

    open.set(true);
    h.click_text("Cancel");
    assert!(!open.get());

    open.set(true);
    h.screen();
    h.press(KeyCode::Esc);
    assert!(!open.get());

    open.set(true);
    h.click(0, 0);
    assert!(!open.get());

    assert_eq!(results.get(), vec![true, false, false, false]);
}

#[test]
fn closing_it_from_code_gives_no_result() {
    let (open, results) = (state(true), state(vec![]));
    let mut h = harness(open, "Sure?", false, results);
    h.screen();
    open.set(false);
    h.screen();
    assert!(results.get().is_empty());
}

#[test]
fn destructive_draws_the_confirm_button_in_destructive() {
    let dark = Palette::dark();
    let mut h = harness(state(true), "Sure?", false, state(vec![]));
    assert_eq!(
        button_background(&mut h, "Delete"),
        Some(literal(&dark.primary))
    );
    let mut h = harness(state(true), "Sure?", true, state(vec![]));
    assert_eq!(
        button_background(&mut h, "Delete"),
        Some(literal(&dark.destructive))
    );
}

#[test]
fn a_long_message_wraps_within_fifty_cells() {
    let mut h = harness(state(true), LONG, false, state(vec![]));
    let card = h.cell(12, 4).unwrap().bg;
    let width = (0..70)
        .filter(|&x| h.cell(x, 4).unwrap().bg == card)
        .count();
    assert_eq!(width, 50);
    assert_eq!(
        h.row(6).trim_end(),
        "            Deleting this task also removes its comments,"
    );
    assert_eq!(
        h.row(7).trim_end(),
        "            its attachments and its history from every"
    );
    assert_eq!(h.row(8).trim_end(), "            project it belongs to.");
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
