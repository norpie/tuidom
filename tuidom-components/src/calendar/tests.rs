use tuidom::event::KeyCode;
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, state, view};

use super::*;
use crate::theme::{Theme, install_theme};

fn date(text: &str) -> Date {
    text.parse().unwrap()
}

fn harness(selected: Signal<Date>, picked: Signal<Vec<Date>>, week_start: Weekday) -> Harness {
    Harness::new(24, 9, move || {
        install_theme(Theme::dark());
        view! {
            Calendar {
                selected: selected,
                on_pick: move |d: Date| picked.update(|p| p.push(d)),
                today: Some(date("2026-11-29")),
                min: Some(date("2026-10-15")),
                week_start: week_start,
            }
        }
    })
}

fn screen(h: &mut Harness) -> Vec<String> {
    h.screen().lines().map(String::from).collect()
}

fn focused(selected: Signal<Date>, picked: Signal<Vec<Date>>) -> Harness {
    let mut h = harness(selected, picked, Weekday::Monday);
    let doc = h.document();
    let calendar = doc.get_node(doc.root()).unwrap().children[0];
    h.focus(calendar);
    h
}

/// The box drawing the day `label` in the grid, the first match below the weekday row.
fn day_cell(h: &mut Harness, label: &str, row: i32) -> tuidom::NodeId {
    let line = h.row(row as u16);
    let x = line.find(&format!("{label:>2}")).unwrap() as i32;
    let doc = h.document();
    let text = doc.node_at(x + 1, row).unwrap();
    doc.get_node(text).unwrap().parent.unwrap()
}

#[test]
fn the_selected_days_month_is_laid_out_in_weeks_from_the_week_start() {
    let mut h = harness(
        state(date("2026-11-29")),
        state(Vec::new()),
        Weekday::Monday,
    );
    assert_eq!(
        screen(&mut h)[..8],
        [
            " ‹  November 2026 ›",
            "Mo Tu We Th Fr Sa Su",
            "26 27 28 29 30 31  1",
            " 2  3  4  5  6  7  8",
            " 9 10 11 12 13 14 15",
            "16 17 18 19 20 21 22",
            "23 24 25 26 27 28 29",
            "30  1  2  3  4  5  6",
        ]
    );

    let mut h = harness(
        state(date("2026-11-29")),
        state(Vec::new()),
        Weekday::Sunday,
    );
    assert_eq!(screen(&mut h)[1], "Su Mo Tu We Th Fr Sa");
    assert_eq!(screen(&mut h)[2], " 1  2  3  4  5  6  7");
}

#[test]
fn days_are_drawn_by_what_they_are() {
    let mut h = harness(
        state(date("2026-11-29")),
        state(Vec::new()),
        Weekday::Monday,
    );
    let doc = h.document().clone();
    let style = |node| doc.resolved_style(node).unwrap();
    let selected = day_cell(&mut h, "29", 6);
    let ordinary = day_cell(&mut h, "28", 6);
    let outside = day_cell(&mut h, "31", 2);
    assert_ne!(style(selected).background, style(ordinary).background);
    assert!(style(selected).bold, "today is bold");
    assert!(!style(ordinary).bold);
    assert_ne!(style(outside).color, style(ordinary).color);
}

#[test]
fn keys_move_the_selection_and_turn_the_page() {
    let selected = state(date("2026-11-29"));
    let mut h = focused(selected, state(Vec::new()));
    h.press(KeyCode::Right);
    assert_eq!(selected.get(), date("2026-11-30"));
    h.press(KeyCode::Down);
    assert_eq!(selected.get(), date("2026-12-07"));
    assert_eq!(screen(&mut h)[0], " ‹  December 2026 ›");
    h.press(KeyCode::End);
    assert_eq!(selected.get(), date("2026-12-13"));
    h.press(KeyCode::Home);
    assert_eq!(selected.get(), date("2026-12-07"));
    h.press(KeyCode::PageUp);
    assert_eq!(selected.get(), date("2026-11-07"));
}

#[test]
fn the_selection_stays_after_min() {
    let selected = state(date("2026-10-20"));
    let mut h = focused(selected, state(Vec::new()));
    h.press(KeyCode::Up);
    assert_eq!(selected.get(), date("2026-10-15"));
    h.press(KeyCode::PageUp);
    assert_eq!(selected.get(), date("2026-10-15"));
}

#[test]
fn enter_and_a_click_pick_a_day_but_not_one_before_min() {
    let selected = state(date("2026-11-29"));
    let picked = state(Vec::new());
    let mut h = focused(selected, picked);
    h.press(KeyCode::Enter);
    let (x, _) = h.row(5).find("18").map(|x| (x as i32, ())).unwrap();
    h.click(x, 5);
    assert_eq!(picked.get(), vec![date("2026-11-29"), date("2026-11-18")]);
    assert_eq!(selected.get(), date("2026-11-18"));

    selected.set(date("2026-10-20"));
    let x = h.row(3).find(" 5").unwrap() as i32 + 1;
    h.click(x, 3);
    assert_eq!(selected.get(), date("2026-10-20"));
}

#[test]
fn the_header_arrows_turn_the_month() {
    let selected = state(date("2026-11-29"));
    let mut h = focused(selected, state(Vec::new()));
    h.click_text("›");
    assert_eq!(selected.get(), date("2026-12-29"));
    h.click_text("‹");
    h.click_text("‹");
    assert_eq!(selected.get(), date("2026-10-29"));
}
