use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, state, view};

use super::*;
use crate::theme::{Theme, install_theme};

fn pairs(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(key, description)| (key.to_string(), description.to_string()))
        .collect()
}

fn groups() -> Vec<(String, Vec<(String, String)>)> {
    vec![
        (
            "Move".to_string(),
            pairs(&[("↑/↓", "select"), ("PgUp", "page up"), ("g", "top")]),
        ),
        (
            "Edit".to_string(),
            pairs(&[("e", "edit"), ("ctrl-d", "delete")]),
        ),
    ]
}

fn harness(open: Signal<bool>, width: u16, height: u16) -> Harness {
    Harness::new(width, height, move || {
        install_theme(Theme::dark());
        view! { KeyHelp { open: open, groups: groups() } }
    })
}

/// The screen's rows with the panel's edges and the scrollbar column dropped.
fn rows(h: &mut Harness, from: u16, to: u16) -> Vec<String> {
    (from..to).map(|y| h.row(y).trim().to_string()).collect()
}

#[test]
fn groups_that_fit_sit_side_by_side_with_their_keys_right_aligned() {
    let mut h = harness(state(true), 60, 14);
    assert_eq!(
        rows(&mut h, 5, 9),
        [
            "Keys",
            "Move             Edit",
            "↑/↓  select          e  edit",
            "PgUp  page up    ctrl-d  delete",
        ]
    );
    assert_eq!(h.row(9).trim(), "g  top");
    let (x, _) = h.find_text("g  top").unwrap();
    let (pgup, _) = h.find_text("PgUp").unwrap();
    assert_eq!(x, pgup + 3);
}

#[test]
fn groups_that_do_not_fit_wrap_below_each_other() {
    let mut h = harness(state(true), 24, 14);
    let (_, move_row) = h.find_text("Move").unwrap();
    let (_, edit_row) = h.find_text("Edit").unwrap();
    assert!(edit_row > move_row + 3);
}

#[test]
fn a_list_taller_than_the_screen_stays_on_it_and_scrolls() {
    let mut h = harness(state(true), 24, 8);
    assert!(h.row(0).contains('▄'));
    assert!(h.row(7).contains('▀'));
    assert!(h.find_text("Edit").is_none());
    let (x, y) = h.find_text("Move").unwrap();
    h.scroll(x, y, -10);
    assert!(h.find_text("Edit").is_some());
}

#[test]
fn escape_closes_it() {
    let open = state(true);
    let mut h = harness(open, 60, 14);
    h.row(0);
    h.press(tuidom::event::KeyCode::Esc);
    assert!(!open.get());
    assert!(h.find_text("Keys").is_none());
}
