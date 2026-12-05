use tuidom::NodeId;
use tuidom::event::KeyCode;
use tuidom::style::{AlignItems, Style};
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, state, view};

use super::*;
use crate::theme::{Theme, install_theme};

fn row(label: &str) -> PopupRow {
    PopupRow {
        label: label.to_string(),
        ..PopupRow::default()
    }
}

/// Open file, Save, Save as (disabled), Close (separated), Quit.
fn rows() -> Vec<PopupRow> {
    vec![
        row("Open file"),
        row("Save"),
        PopupRow {
            disabled: true,
            ..row("Save as")
        },
        PopupRow {
            separated: true,
            ..row("Close")
        },
        row("Quit"),
    ]
}

fn harness(initial_query: &str, picks: Signal<Vec<usize>>) -> Harness {
    let initial_query = initial_query.to_string();
    Harness::new(30, 16, move || {
        install_theme(Theme::dark());
        let mut host = Style::new();
        host.align_items(AlignItems::FlexStart);
        view! {
            box {
                style: host.clone(),
                FilteredList {
                    rows: rows(),
                    initial_query: initial_query.clone(),
                    placeholder: "Search".to_string(),
                    on_choose: move |i| picks.update(|all| all.push(i)),
                },
            }
        }
    })
}

/// A harness with an empty query and the input focused.
fn focused(picks: Signal<Vec<usize>>) -> (Harness, NodeId) {
    let mut h = harness("", picks);
    let (x, y) = h.find_text("Search").unwrap();
    h.hover(x, y);
    let input = h.document().focused().unwrap();
    (h, input)
}

/// The labels shown below the input, top to bottom.
fn shown(h: &mut Harness) -> Vec<String> {
    let labels = ["Open file", "Save as", "Save", "Close", "Quit"];
    let screen = h.screen();
    screen
        .lines()
        .skip(2)
        .filter_map(|line| {
            labels
                .iter()
                .find(|label| line.contains(*label))
                .map(|label| label.to_string())
        })
        .collect()
}

fn value(h: &Harness, input: NodeId) -> String {
    h.document().input_value(input).unwrap()
}

#[test]
fn typing_filters_the_rows_best_match_first() {
    let (mut h, _) = focused(state(Vec::new()));
    assert_eq!(
        shown(&mut h),
        ["Open file", "Save", "Save as", "Close", "Quit"]
    );

    h.type_text("s");
    assert_eq!(shown(&mut h), ["Save", "Save as", "Close"]);
}

#[test]
fn up_and_down_move_the_highlight_while_the_input_keeps_focus() {
    let picks = state(Vec::new());
    let (mut h, input) = focused(picks);
    h.press(KeyCode::Down);
    h.press(KeyCode::Down);
    assert_eq!(h.document().focused(), Some(input));
    h.press(KeyCode::Down);
    h.press(KeyCode::Up);
    h.press(KeyCode::Enter);
    assert_eq!(picks.get(), vec![3]);
}

#[test]
fn enter_picks_the_rows_index_in_the_unfiltered_list() {
    let picks = state(Vec::new());
    let (mut h, _) = focused(picks);
    h.type_text("cl");
    h.press(KeyCode::Enter);
    assert_eq!(picks.get(), vec![3]);
}

#[test]
fn a_disabled_row_is_skipped_and_cannot_be_picked() {
    let picks = state(Vec::new());
    let (mut h, _) = focused(picks);
    h.press(KeyCode::Down);
    h.press(KeyCode::Down);
    h.press(KeyCode::Enter);
    assert_eq!(picks.get(), vec![3]);

    h.type_text("saveas");
    assert_eq!(shown(&mut h), ["Save as"]);
    h.press(KeyCode::Enter);
    h.click_text("Save as");
    assert_eq!(picks.get(), vec![3]);
}

#[test]
fn a_query_change_moves_the_highlight_to_the_first_match() {
    let picks = state(Vec::new());
    let (mut h, _) = focused(picks);
    h.press(KeyCode::Down);
    h.type_text("o");
    h.press(KeyCode::Enter);
    assert_eq!(picks.get(), vec![0]);
}

#[test]
fn typing_on_a_hovered_row_edits_the_query_and_returns_to_the_input() {
    let picks = state(Vec::new());
    let (mut h, input) = focused(picks);
    let hover_quit = |h: &mut Harness| {
        let (x, y) = h.find_text("Quit").unwrap();
        h.hover(x, y);
        assert_ne!(h.document().focused(), Some(input));
    };

    hover_quit(&mut h);
    h.type_text("q");
    assert_eq!(h.document().focused(), Some(input));
    assert_eq!(value(&h, input), "q");

    hover_quit(&mut h);
    h.press(KeyCode::Char(' '));
    assert_eq!(value(&h, input), "q ");
    assert!(picks.get().is_empty());

    hover_quit(&mut h);
    h.press(KeyCode::Backspace);
    h.press(KeyCode::Backspace);
    assert_eq!(value(&h, input), "");
    assert_eq!(h.document().focused(), Some(input));
    h.type_text("u");
    assert_eq!(value(&h, input), "u");
    assert_eq!(h.document().input_cursor(input).unwrap(), 1);
}

#[test]
fn no_matches_says_so() {
    let (mut h, _) = focused(state(Vec::new()));
    h.type_text("zz");
    assert!(shown(&mut h).is_empty());
    assert!(h.find_text("No matches").is_some());
}

#[test]
fn separators_show_only_while_the_query_is_empty() {
    let (mut h, _) = focused(state(Vec::new()));
    let lines = |h: &mut Harness| h.screen().lines().filter(|line| line.contains('─')).count();
    assert_eq!(lines(&mut h), 2);

    h.type_text("c");
    assert_eq!(lines(&mut h), 1);
}

#[test]
fn the_initial_query_filters_from_the_start() {
    let picks = state(Vec::new());
    let mut h = harness("qu", picks);
    assert_eq!(shown(&mut h), ["Quit"]);
    assert!(h.find_text("qu").is_some());
}

#[test]
fn headings_show_only_while_the_query_is_empty() {
    let picks = state(Vec::new());
    let mut h = Harness::new(30, 16, move || {
        install_theme(Theme::dark());
        let mut rows = rows();
        rows[0].heading = "File".to_string();
        view! {
            FilteredList {
                rows: rows.clone(),
                placeholder: "Search".to_string(),
                on_choose: move |i| picks.update(|all| all.push(i)),
            }
        }
    });
    let (x, y) = h.find_text("Search").unwrap();
    h.hover(x, y);
    assert!(h.find_text("File").is_some());
    h.type_text("s");
    assert!(h.find_text("File").is_none());
    assert!(h.find_text("Save").is_some());
}
