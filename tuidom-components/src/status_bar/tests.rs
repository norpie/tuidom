use tuidom::style::{Color, EdgeInsets, FlexDirection, Length, Style};
use tuidom_ui::testing::Harness;
use tuidom_ui::{fragment, text, view};

use super::*;
use crate::test_support::shown;
use crate::theme::{Theme, install_theme};

/// A full-height column with content above a status bar.
fn harness() -> Harness {
    Harness::new(30, 4, || {
        install_theme(Theme::dark());
        let mut column = Style::new();
        column.flex_direction(FlexDirection::Column);
        column.width(Length::Percent(100.0));
        column.height(Length::Percent(100.0));
        let mut grow = Style::new();
        grow.flex_grow(1.0);
        view! {
            box {
                style: column.clone(),
                box { style: grow.clone(), text("content") },
                StatusBar {
                    left: fragment([
                        text("main.rs").into(),
                        view! { KeyHint { key: "q".to_string(), label: "quit".to_string() } },
                    ]),
                    right: view! { text("Ln 4") },
                },
            }
        }
    })
}

#[test]
fn the_bar_spreads_its_sides_across_the_last_row_on_the_background_behind_it() {
    let mut h = harness();
    assert_eq!(h.row(3), "  main.rs  q quit       Ln 4");
    let behind = h.cell(0, 0).unwrap().bg;
    assert_eq!(behind, Some(shown(&Theme::dark(), "--background")));
    for x in [0, 15, 29] {
        assert_eq!(h.cell(x, 3).unwrap().bg, behind);
    }
}

#[test]
fn a_background_in_its_style_fills_the_bar() {
    let mut h = Harness::new(12, 1, || {
        install_theme(Theme::dark());
        let mut full = Style::new();
        full.width(Length::Percent(100.0));
        let mut filled = Style::new();
        filled.background(Color::var("--muted"));
        view! {
            box {
                style: full.clone(),
                StatusBar { right: view! { text("Ln 4") }, style: filled.clone() },
            }
        }
    });
    let muted = Some(shown(&Theme::dark(), "--muted"));
    assert_eq!(h.cell(0, 0).unwrap().bg, muted);
    assert_eq!(h.cell(11, 0).unwrap().bg, muted);
}

#[test]
fn plain_text_in_the_bar_is_bright() {
    let mut h = harness();
    let (x, y) = h.find_text("Ln 4").unwrap();
    let fg = h.cell(x, y).unwrap().fg;
    assert_eq!(fg, Some(shown(&Theme::dark(), "--foreground")));
}

#[test]
fn a_key_hint_draws_its_key_bold_bright_and_its_label_muted() {
    let mut h = harness();
    let (x, y) = h.find_text("q quit").unwrap();
    let theme = Theme::dark();
    let key = h.cell(x, y).unwrap();
    assert_eq!(key.fg, Some(shown(&theme, "--foreground")));
    assert!(key.bold);
    let label = h.cell(x + 2, y).unwrap();
    assert_eq!(label.fg, Some(shown(&theme, "--muted-foreground")));
    assert!(!label.bold);
}

#[test]
fn either_side_can_be_left_out() {
    let mut h = Harness::new(12, 1, || {
        install_theme(Theme::dark());
        let mut full = Style::new();
        full.width(Length::Percent(100.0));
        view! { box { style: full.clone(), StatusBar { right: view! { text("Ln 4") } } } }
    });
    assert_eq!(h.row(0), "      Ln 4");
}

#[test]
fn a_key_hint_takes_a_style() {
    let mut h = Harness::new(12, 1, || {
        install_theme(Theme::dark());
        let mut padded = Style::new();
        padded.padding(EdgeInsets::symmetric(2, 0));
        view! {
            box {
                KeyHint { key: "q".to_string(), label: "quit".to_string(), style: padded.clone() },
            }
        }
    });
    assert_eq!(h.row(0).trim_end(), "  q quit");
}
