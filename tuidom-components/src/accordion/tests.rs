use std::collections::HashSet;

use tuidom::event::KeyCode;
use tuidom::style::{FlexDirection, Style};
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, state, text, view};

use super::*;
use crate::test_support::{cell, marking, shown};
use crate::theme::{FocusMark, Theme, install_theme};

fn sections() -> Vec<String> {
    ["One", "Two", "Three"].map(String::from).to_vec()
}

/// A focusable box above an accordion whose section `i` holds `body i`.
fn harness(open: Signal<HashSet<usize>>, single: bool) -> Harness {
    Harness::new(20, 10, move || {
        install_theme(Theme::dark());
        let mut column = Style::new();
        column.flex_direction(FlexDirection::Column);
        view! {
            box {
                style: column.clone(),
                box { "test_id": "before", focusable: true, text("before") },
                Accordion {
                    sections: sections(),
                    open: open,
                    content: move |i: usize| text(format!("body {i}")).into(),
                    single: single,
                },
            }
        }
    })
}

fn screen(h: &mut Harness) -> Vec<String> {
    h.screen()
        .lines()
        .skip(1)
        .filter(|line| !line.is_empty())
        .map(String::from)
        .collect()
}

#[test]
fn an_open_section_shows_its_content_under_its_title() {
    let mut h = harness(state(HashSet::from([1])), false);
    assert_eq!(screen(&mut h), ["▸ One", "▾ Two", "  body 1", "▸ Three"]);
}

#[test]
fn the_focused_title_shows_the_focus_mark_on_its_name() {
    for (mark, color, underline) in [
        (FocusMark::Ring, "--ring", false),
        (FocusMark::Reverse, "--background", false),
        (FocusMark::Underline, "--foreground", true),
    ] {
        let mut h = Harness::new(20, 3, move || {
            install_theme(marking(mark));
            view! {
                box {
                    Accordion {
                        sections: sections(),
                        open: state(HashSet::new()),
                        content: move |i: usize| text(format!("body {i}")).into(),
                    }
                }
            }
        });
        let drawn = cell(&mut h, "One");
        assert_eq!(drawn.fg, Some(shown(&Theme::dark(), "--foreground")));
        assert!(drawn.bold && !drawn.underline);

        h.press(KeyCode::Tab);
        let drawn = cell(&mut h, "One");
        assert_eq!(drawn.fg, Some(shown(&Theme::dark(), color)), "{mark:?}");
        assert_eq!(drawn.underline, underline, "{mark:?}");
        assert!(drawn.bold);
    }
}

#[test]
fn a_click_on_a_title_opens_and_closes_its_section() {
    let open = state(HashSet::new());
    let mut h = harness(open, false);
    h.click_text("One");
    h.click_text("Three");
    assert_eq!(open.get(), HashSet::from([0, 2]));

    h.click_text("One");
    assert_eq!(open.get(), HashSet::from([2]));
    assert!(h.find_text("body 0").is_none());
}

#[test]
fn single_closes_the_others_when_one_opens() {
    let open = state(HashSet::from([0]));
    let mut h = harness(open, true);
    h.click_text("Two");
    assert_eq!(open.get(), HashSet::from([1]));
    assert_eq!(screen(&mut h), ["▸ One", "▾ Two", "  body 1", "▸ Three"]);
}

#[test]
fn arrows_move_between_titles_and_enter_toggles() {
    let open = state(HashSet::new());
    let mut h = harness(open, false);
    let before = h.find_attr("test_id", "before").unwrap();
    h.focus(before);
    h.press(KeyCode::Tab);
    h.press(KeyCode::Down);
    h.press(KeyCode::Enter);
    assert_eq!(open.get(), HashSet::from([1]));

    // Down passes the open content to the next title.
    h.press(KeyCode::Down);
    h.press(KeyCode::Char(' '));
    assert_eq!(open.get(), HashSet::from([1, 2]));

    h.press(KeyCode::Up);
    h.press(KeyCode::Up);
    h.press(KeyCode::Up);
    assert_eq!(h.document().focused(), Some(before));
}
