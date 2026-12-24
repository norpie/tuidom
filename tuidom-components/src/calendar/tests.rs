use tuidom::event::KeyCode;
use tuidom::headless::ScreenCell;
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, state, view};

use super::*;
use crate::test_support::{cell, literal, marking, shown};
use crate::theme::{FocusMark, Palette, Theme, install_theme};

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
    let calendar = doc.node(doc.root()).unwrap().children[0];
    h.focus(calendar);
    h
}

/// The box drawing the day `label` in the grid, the first match below the weekday row.
fn day_cell(h: &mut Harness, label: &str, row: i32) -> tuidom::NodeId {
    let line = h.row(row);
    let x = line.find(&format!("{label:>2}")).unwrap() as i32;
    let doc = h.document();
    let text = doc.node_at(x + 1, row).unwrap();
    doc.node(text).unwrap().parent.unwrap()
}

/// The drawn cell of the day `label`'s last digit on `row`.
fn day_text(h: &mut Harness, label: &str, row: i32) -> ScreenCell {
    let line = h.row(row);
    let x = line.find(&format!("{label:>2}")).unwrap() as i32;
    h.cell(x + 1, row).unwrap()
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
fn a_disabled_calendar_is_muted_and_takes_no_focus_and_no_change() {
    let (selected, picked) = (state(date("2026-11-29")), state(Vec::new()));
    let disabled = state(false);
    let mut h = Harness::new(24, 9, move || {
        install_theme(Theme::dark());
        view! {
            box {
                Calendar {
                    selected: selected,
                    on_pick: move |d: Date| picked.update(|p| p.push(d)),
                    disabled: disabled,
                }
            }
        }
    });
    let doc = h.document().clone();
    let style = |node| doc.resolved_style(node).unwrap();
    let dark = Palette::dark();
    let day = day_cell(&mut h, "29", 6);
    let host = doc.children(doc.root())[0];
    let calendar = doc.children(host)[0];
    h.focus(calendar);

    disabled.set(true);
    h.screen();
    assert_eq!(doc.focused(), None);
    assert_eq!(style(day).background, Some(literal(&dark.border)));
    let muted = Some(shown(&Theme::dark(), "--muted-foreground"));
    assert_eq!(day_text(&mut h, "29", 6).fg, muted);
    assert_eq!(day_text(&mut h, "28", 6).fg, muted);
    assert_eq!(cell(&mut h, "November").fg, muted);

    h.click_text("24");
    h.click_text("‹");
    h.press(KeyCode::Left);
    h.press(KeyCode::Enter);
    assert!(doc.focus(calendar).is_err());
    assert_eq!(selected.get(), date("2026-11-29"));
    assert!(picked.get().is_empty());

    disabled.set(false);
    h.screen();
    assert_eq!(style(day).background, Some(literal(&dark.primary)));
    h.click_text("24");
    assert_eq!(picked.get(), [date("2026-11-24")]);
}

#[test]
fn days_are_drawn_by_what_they_are() {
    let mut h = harness(
        state(date("2026-11-29")),
        state(Vec::new()),
        Weekday::Monday,
    );
    let theme = Theme::dark();
    let selected = day_text(&mut h, "29", 6);
    assert_eq!(selected.fg, Some(shown(&theme, "--primary-foreground")));
    assert_eq!(selected.bg, Some(shown(&theme, "--primary")));
    assert!(selected.bold, "today is bold");
    let ordinary = day_text(&mut h, "28", 6);
    assert_eq!(ordinary.fg, Some(shown(&theme, "--foreground")));
    assert!(!ordinary.bold);
    let outside = day_text(&mut h, "31", 2);
    assert_eq!(outside.fg, Some(shown(&theme, "--muted-foreground")));

    // `min` is 15 October, so the first day shown is allowed; a calendar turned to October
    // shows days before it.
    let mut h = harness(
        state(date("2026-10-20")),
        state(Vec::new()),
        Weekday::Monday,
    );
    let refused = day_text(&mut h, "14", 4);
    assert_eq!(refused.fg, Some(shown(&theme, "--border")));
}

#[test]
fn today_is_bold_while_not_selected() {
    let mut h = harness(
        state(date("2026-11-24")),
        state(Vec::new()),
        Weekday::Monday,
    );
    assert!(day_text(&mut h, "29", 6).bold);
}

#[test]
fn the_focused_selected_day_shows_the_focus_mark() {
    for (mark, color, underline) in [
        (FocusMark::Ring, "--background", false),
        (FocusMark::Reverse, "--background", false),
        (FocusMark::Underline, "--primary-foreground", true),
    ] {
        let mut h = Harness::new(24, 9, move || {
            install_theme(marking(mark));
            view! { box { Calendar { selected: state(date("2026-11-29")) } } }
        });
        h.press(KeyCode::Tab);
        let drawn = day_text(&mut h, "29", 6);
        assert_eq!(drawn.fg, Some(shown(&Theme::dark(), color)), "{mark:?}");
        assert_eq!(drawn.underline, underline, "{mark:?}");
    }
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
