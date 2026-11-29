use tuidom::event::KeyCode;
use tuidom::style::AlignItems;
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, state, view};

use super::*;
use crate::theme::{Theme, install_theme};

fn date(text: &str) -> Date {
    text.parse().unwrap()
}

/// The picker at its own height, so the calendar opens below it.
fn harness(value: Signal<Option<Date>>) -> Harness {
    Harness::new(30, 14, move || {
        install_theme(Theme::dark());
        let mut host = Style::new();
        host.align_items(AlignItems::FlexStart);
        view! {
            box {
                style: host.clone(),
                DatePicker {
                    value: value,
                    placeholder: "Pick a day".to_string(),
                    today: Some(date("2026-11-29")),
                    label: "Due".to_string(),
                },
            }
        }
    })
}

fn open(h: &mut Harness) {
    h.click_text("▾");
}

#[test]
fn the_field_shows_the_placeholder_then_the_date() {
    let value = state(None);
    let mut h = harness(value);
    assert!(h.find_text("Pick a day").is_some());
    value.set(Some(date("2026-03-04")));
    assert!(h.find_text("2026-03-04").is_some());
    assert!(h.find_text("Pick a day").is_none());
}

#[test]
fn an_empty_field_opens_on_today_and_a_pick_fills_it_and_closes() {
    let value = state(None);
    let mut h = harness(value);
    open(&mut h);
    assert!(h.find_text("November 2026").is_some());
    h.press(KeyCode::Left);
    h.press(KeyCode::Enter);
    assert_eq!(value.get(), Some(date("2026-11-28")));
    assert!(h.find_text("November 2026").is_none());
    assert!(h.find_text("2026-11-28").is_some());
}

#[test]
fn a_filled_field_opens_on_its_own_day() {
    let value = state(Some(date("2025-02-10")));
    let mut h = harness(value);
    open(&mut h);
    assert!(h.find_text("February 2025").is_some());
}

#[test]
fn escape_closes_it_unchanged() {
    let value = state(Some(date("2025-02-10")));
    let mut h = harness(value);
    open(&mut h);
    h.press(KeyCode::Right);
    h.press(KeyCode::Esc);
    assert!(h.find_text("February 2025").is_none());
    assert_eq!(value.get(), Some(date("2025-02-10")));
}

#[test]
fn enter_on_the_focused_field_opens_it() {
    let value = state(None);
    let mut h = harness(value);
    h.press(KeyCode::Tab);
    h.press(KeyCode::Enter);
    assert!(h.find_text("November 2026").is_some());
}
