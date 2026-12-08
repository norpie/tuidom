use tuidom::event::{KeyCode, KeyModifiers};
use tuidom::style::{FlexDirection, Length, Style};
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, node_ref, state, view};

use super::*;
use crate::theme::{Theme, install_theme};

fn items() -> Vec<MenuItem> {
    vec![
        MenuItem::new("Open file"),
        MenuItem::new("Close tab"),
        MenuItem::new("Copy path"),
        MenuItem {
            disabled: true,
            ..MenuItem::new("Compile")
        },
    ]
}

struct Fixture {
    h: Harness,
    query: Signal<String>,
    open: Signal<bool>,
    chosen: Signal<Vec<usize>>,
    dismissed: Signal<u32>,
}

/// A field whose value is the query, with suggestions under it, focused.
fn fixture() -> Fixture {
    keyed_fixture(None)
}

/// The same, with `keys` as the list's prop.
fn keyed_fixture(keys: Option<SuggestionKeys>) -> Fixture {
    bound_fixture(keys, None)
}

/// The same, with `highlight` bound as well.
fn bound_fixture(
    keys: Option<SuggestionKeys>,
    highlight: Option<Signal<Option<usize>>>,
) -> Fixture {
    let (query, open, chosen, dismissed) = (
        state(String::new()),
        state(true),
        state(Vec::new()),
        state(0),
    );
    let mut h = Harness::new(30, 12, move || {
        install_theme(Theme::dark());
        let field = node_ref();
        let mut column = Style::new();
        column.flex_direction(FlexDirection::Column);
        let mut wide = Style::new();
        wide.width(Length::Cells(20));
        wide.height(Length::Cells(1));
        view! {
            box {
                style: column.clone(),
                input { ref: field, test_id: "field", bind_value: query, style: wide.clone() },
                text("below"),
                box { test_id: "after", focusable: true, text("after") },
                Suggestions {
                    items: items(),
                    query: query.get(),
                    open: open.get(),
                    anchor: field,
                    input: field,
                    on_choose: move |i| chosen.update(|c| c.push(i)),
                    on_dismiss: move |()| dismissed.update(|n| *n += 1),
                    keys: keys.clone(),
                    highlight: highlight,
                },
            }
        }
    });
    let field = h.find_attr("test_id", "field").unwrap();
    h.focus(field);
    Fixture {
        h,
        query,
        open,
        chosen,
        dismissed,
    }
}

fn field(f: &mut Fixture) -> Option<tuidom::NodeId> {
    f.h.find_attr("test_id", "field")
}

#[test]
fn typing_narrows_the_list_while_the_input_keeps_focus() {
    let mut f = fixture();
    assert!(f.h.find_text("Open file").is_some());
    f.h.type_text("co");
    assert_eq!(f.query.get(), "co");
    assert!(f.h.find_text("Open file").is_none());
    let copy = f.h.find_text("Copy path").unwrap();
    let close = f.h.find_text("Close tab").unwrap();
    assert!(copy.1 < close.1, "the prefix match ranks first");
    assert_eq!(f.h.document().focused(), field(&mut f));
}

#[test]
fn up_down_and_enter_in_the_input_pick_a_match() {
    let mut f = fixture();
    f.h.press(KeyCode::Down);
    f.h.press(KeyCode::Down);
    f.h.press(KeyCode::Up);
    f.h.press(KeyCode::Enter);
    assert_eq!(f.chosen.get(), vec![1]);

    // The highlight goes back to the first match when the query changes.
    f.h.type_text("c");
    f.h.press(KeyCode::Enter);
    assert_eq!(f.chosen.get(), vec![1, 1]);
    assert_eq!(f.h.document().focused(), field(&mut f));
}

#[test]
fn a_disabled_item_is_skipped_and_nothing_matched_leaves_enter_alone() {
    let mut f = fixture();
    for _ in 0..5 {
        f.h.press(KeyCode::Down);
    }
    f.h.press(KeyCode::Enter);
    assert_eq!(f.chosen.get(), vec![2]);

    f.h.type_text("zz");
    assert!(f.h.find_text("No matches").is_some());
    f.h.press(KeyCode::Enter);
    assert_eq!(f.chosen.get(), vec![2]);
}

#[test]
fn escape_calls_on_dismiss_and_a_closed_list_takes_no_keys() {
    let mut f = fixture();
    f.h.press(KeyCode::Esc);
    assert_eq!(f.dismissed.get(), 1);

    f.open.set(false);
    assert!(f.h.find_text("Open file").is_none());
    f.h.press(KeyCode::Enter);
    f.h.press(KeyCode::Esc);
    assert_eq!(f.chosen.get(), Vec::<usize>::new());
    assert_eq!(f.dismissed.get(), 1);
}

#[test]
fn the_pointer_highlights_a_row_without_taking_focus_and_a_click_picks() {
    let mut f = fixture();
    let (x, y) = f.h.find_text("Copy path").unwrap();
    f.h.hover(x, y);
    assert_eq!(f.h.document().focused(), field(&mut f));
    f.h.press(KeyCode::Enter);
    assert_eq!(f.chosen.get(), vec![2]);

    f.h.click_text("Close tab");
    assert_eq!(f.chosen.get(), vec![2, 1]);
    assert_eq!(f.h.document().focused(), field(&mut f));
}

fn tab_chooses() -> SuggestionKeys {
    SuggestionKeys {
        choose: vec![(KeyCode::Tab, KeyModifiers::empty())],
        ..SuggestionKeys::default()
    }
}

#[test]
fn a_rebound_choose_key_picks_and_keeps_focus_and_enter_is_left_alone() {
    let mut f = keyed_fixture(Some(tab_chooses()));
    f.h.press(KeyCode::Down);
    f.h.press(KeyCode::Tab);
    assert_eq!(f.chosen.get(), vec![1]);
    assert_eq!(f.h.document().focused(), field(&mut f));
    f.h.press(KeyCode::Enter);
    assert_eq!(f.chosen.get(), vec![1]);
}

#[test]
fn rebound_up_and_down_keys_move_the_highlight() {
    let ctrl = KeyModifiers::CONTROL;
    let mut f = keyed_fixture(Some(SuggestionKeys {
        up: vec![(KeyCode::Char('p'), ctrl)],
        down: vec![(KeyCode::Char('n'), ctrl)],
        ..SuggestionKeys::default()
    }));
    f.h.press_with(KeyCode::Char('n'), ctrl);
    f.h.press_with(KeyCode::Char('n'), ctrl);
    f.h.press_with(KeyCode::Char('p'), ctrl);
    f.h.press(KeyCode::Enter);
    assert_eq!(f.chosen.get(), vec![1]);
    f.h.press(KeyCode::Down);
    assert_ne!(f.h.document().focused(), field(&mut f));
}

#[test]
fn a_choose_key_with_nothing_matched_is_left_to_the_input() {
    let mut f = keyed_fixture(Some(tab_chooses()));
    f.h.type_text("zz");
    f.h.press(KeyCode::Tab);
    assert!(f.chosen.get().is_empty());
    assert_eq!(f.h.document().focused(), f.h.find_attr("test_id", "after"));
}

#[test]
fn the_pointer_over_a_row_writes_the_bound_highlight() {
    let bound = state(None);
    let mut f = bound_fixture(None, Some(bound));
    let (x, y) = f.h.find_text("Copy path").unwrap();
    f.h.hover(x, y);
    assert_eq!(bound.get(), Some(2));
}

#[test]
fn the_bound_highlight_follows_down_and_the_query_reset() {
    let bound = state(None);
    let mut f = bound_fixture(None, Some(bound));
    assert_eq!(bound.get(), Some(0));
    f.h.press(KeyCode::Down);
    assert_eq!(bound.get(), Some(1));
    f.h.type_text("c");
    let first = bound.get();
    assert!(first.is_some());
    f.h.press(KeyCode::Enter);
    assert_eq!(f.chosen.get(), vec![first.unwrap()]);
    f.h.type_text("zz");
    assert_eq!(bound.get(), None);
}

#[test]
fn the_app_writing_the_bound_highlight_moves_it_and_enter_chooses_that_item() {
    let bound = state(None);
    let mut f = bound_fixture(None, Some(bound));
    bound.set(Some(2));
    f.h.press(KeyCode::Enter);
    assert_eq!(f.chosen.get(), vec![2]);
    bound.set(Some(1));
    f.h.press(KeyCode::Enter);
    assert_eq!(f.chosen.get(), vec![2, 1]);
}

#[test]
fn an_initial_bound_value_naming_a_match_is_kept() {
    let bound = state(Some(2));
    let mut f = bound_fixture(None, Some(bound));
    assert_eq!(bound.get(), Some(2));
    f.h.press(KeyCode::Enter);
    assert_eq!(f.chosen.get(), vec![2]);
}

#[test]
fn a_bound_index_that_is_not_a_match_leaves_the_choose_key_to_the_input() {
    let bound = state(None);
    let mut f = bound_fixture(Some(tab_chooses()), Some(bound));
    // Item 3 is disabled.
    bound.set(Some(3));
    f.h.press(KeyCode::Tab);
    assert!(f.chosen.get().is_empty());
    assert_eq!(bound.get(), Some(3));
    assert_eq!(f.h.document().focused(), f.h.find_attr("test_id", "after"));
}

fn described() -> Vec<MenuItem> {
    let hinted = |label: &str, hint: String| MenuItem {
        hint,
        ..MenuItem::new(label)
    };
    vec![
        hinted("Open", "alpha".to_string()),
        hinted("Close", format!("bravo {}", "b".repeat(34))),
        hinted("Copy", format!("charlie {}", "c".repeat(292))),
    ]
}

/// Suggestions over a one-row field on a screen `width` columns wide.
fn hinted_harness(
    width: u16,
    query: &'static str,
    hints: Hints,
    max_width: Option<u16>,
) -> Harness {
    Harness::new(width, 12, move || {
        install_theme(Theme::dark());
        let field = node_ref();
        let mut column = Style::new();
        column.flex_direction(FlexDirection::Column);
        let mut wide = Style::new();
        wide.width(Length::Cells(10));
        wide.height(Length::Cells(1));
        view! {
            box {
                style: column.clone(),
                input { ref: field, style: wide.clone() },
                Suggestions {
                    items: described(),
                    query: query.to_string(),
                    open: true,
                    anchor: field,
                    input: field,
                    hints: hints,
                    max_width: max_width,
                    on_choose: |_| {},
                },
            }
        }
    })
}

/// The columns from the first drawn cell to the last non-blank one of the row holding `needle`.
fn row_end(h: &mut Harness, needle: &str) -> usize {
    let (_, y) = h.find_text(needle).unwrap();
    h.row(u16::try_from(y).unwrap()).trim_end().chars().count()
}

#[test]
fn descriptions_start_at_one_column_and_rows_end_inside_the_screen() {
    let mut h = hinted_harness(80, "", Hints::Descriptions, None);
    let x = h.find_text("alpha").unwrap().0;
    assert_eq!(h.find_text("bravo").unwrap().0, x);
    assert_eq!(h.find_text("charlie").unwrap().0, x);
    for needle in ["alpha", "bravo", "charlie"] {
        assert!(row_end(&mut h, needle) <= 80);
    }
    let (_, y) = h.find_text("charlie").unwrap();
    assert!(h.row(u16::try_from(y).unwrap()).contains('…'));
    assert!(
        row_end(&mut h, "charlie") < 80,
        "the row ends before the edge"
    );
}

#[test]
fn max_width_caps_the_list_narrower_than_the_screen() {
    let mut h = hinted_harness(80, "", Hints::Descriptions, Some(40));
    assert!(row_end(&mut h, "bravo") <= 40);
    let (_, y) = h.find_text("charlie").unwrap();
    let row = h.row(u16::try_from(y).unwrap());
    assert!(row.trim_end().ends_with('…'), "{row:?}");
    assert!(row.trim_end().chars().count() <= 40);
}

#[test]
fn a_description_word_finds_an_item_under_descriptions_and_not_under_shortcuts() {
    let mut found = hinted_harness(80, "alph", Hints::Descriptions, None);
    assert!(found.find_text("Open").is_some());
    let mut missed = hinted_harness(80, "alph", Hints::Shortcuts, None);
    assert!(missed.find_text("Open").is_none());
    assert!(missed.find_text("No matches").is_some());
}

#[test]
fn a_resize_narrows_the_list() {
    let mut h = hinted_harness(80, "", Hints::Descriptions, None);
    let wide = row_end(&mut h, "charlie");
    h.resize(50, 12);
    let narrow = row_end(&mut h, "charlie");
    assert!(narrow < wide);
    assert!(narrow <= 50);
}
