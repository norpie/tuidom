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
                        view! { KeyHint { key: "q", label: "quit" } },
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
                KeyHint { key: "q", label: "quit", style: padded.clone() },
            }
        }
    });
    assert_eq!(h.row(0).trim_end(), "  q quit");
}

fn hint(id: u64, priority: i32, width: u16) -> HintSize {
    HintSize {
        id,
        priority,
        text: width,
        extra: 0,
    }
}

#[test]
fn fit_drops_the_lowest_priority_and_later_hints_first() {
    let hints = [hint(0, 1, 6), hint(1, 0, 6), hint(2, 0, 6), hint(3, 2, 6)];
    // All four take 30 columns; the left at 4 needs 6 with the gap.
    let fitted = fit(30, 4, None, &hints, 20);
    assert_eq!(fitted.hidden, vec![2]);
    assert!(!fitted.cut);
}

#[test]
fn fit_cuts_the_left_to_its_minimum_before_dropping_a_hint() {
    let hints = [hint(0, 0, 6)];
    let fitted = fit(30, 40, None, &hints, 20);
    assert_eq!(
        fitted,
        Fit {
            hidden: Vec::new(),
            cut: true
        }
    );
    let fitted = fit(27, 40, None, &hints, 20);
    assert_eq!(
        fitted,
        Fit {
            hidden: vec![0],
            cut: true
        }
    );
}

#[test]
fn fit_drops_hints_that_do_not_fit_beside_an_empty_left_side() {
    let hints = [hint(0, 0, 6), hint(1, 0, 6), hint(2, 0, 10)];
    let fitted = fit(20, 0, None, &hints, 20);
    assert_eq!(fitted.hidden, vec![2]);
    assert!(!fitted.cut);
}

#[test]
fn fit_drops_hints_that_do_not_fit_with_no_minimum_for_the_left_side() {
    let fitted = fit(10, 8, None, &[hint(0, 0, 6), hint(1, 0, 6)], 0);
    assert_eq!(
        fitted,
        Fit {
            hidden: vec![1],
            cut: true
        }
    );
}

#[test]
fn fit_drops_a_hint_beside_other_content_too_wide_for_it() {
    let fitted = fit(10, 0, Some(6), &[hint(0, 0, 4)], 20);
    assert_eq!(fitted.hidden, vec![0]);
}

#[test]
fn fit_never_hides_other_right_content() {
    let fitted = fit(10, 8, Some(6), &[hint(0, 0, 4)], 20);
    assert_eq!(
        fitted,
        Fit {
            hidden: vec![0],
            cut: true
        }
    );
}

#[test]
fn fit_changes_nothing_when_everything_fits() {
    let hints = [hint(0, 0, 6), hint(1, 0, 6)];
    assert_eq!(fit(40, 10, Some(4), &hints, 20), Fit::default());
}

fn bar(width: u16, left: &'static str, hints: Vec<(&'static str, &'static str, i32)>) -> Harness {
    Harness::new(width, 1, move || {
        install_theme(Theme::dark());
        let mut full = Style::new();
        full.width(Length::Percent(100.0));
        let hints = hints.clone();
        view! {
            box {
                style: full.clone(),
                StatusBar {
                    left: view! { text(left) },
                    right: fragment(
                        hints
                            .iter()
                            .map(|&(key, label, priority)| {
                                view! {
                                    KeyHint {
                                        key: key.to_string(),
                                        label: label.to_string(),
                                        priority: priority,
                                    }
                                }
                            })
                            .collect::<Vec<_>>(),
                    ),
                },
            }
        }
    })
}

fn five_hints() -> Vec<(&'static str, &'static str, i32)> {
    vec![
        ("q", "quit", 5),
        ("?", "help", 4),
        ("tab", "switch", 3),
        ("ctrl+p", "commands", 1),
        ("esc", "back", 2),
    ]
}

#[test]
fn a_narrow_bar_keeps_its_highest_priority_hints_whole() {
    let mut h = bar(40, "main.rs", five_hints());
    assert_eq!(h.row(0), "  main.rs   q quit  ? help  tab switch");
}

#[test]
fn a_long_left_side_is_cut_with_an_ellipsis_before_any_hint_goes() {
    let long = "a very long file name for the status bar.rs";
    let mut h = bar(40, long, vec![("q", "quit", 0), ("?", "help", 0)]);
    assert_eq!(h.row(0), "  a very long file na…  q quit  ? help");
    let (x, y) = h.find_text("…").unwrap();
    let muted = shown(&Theme::dark(), "--muted-foreground");
    assert_eq!(h.cell(x, y).unwrap().fg, Some(muted));
}

#[test]
fn a_narrow_bar_with_an_empty_left_side_hides_hints() {
    let mut h = bar(24, "", five_hints());
    assert_eq!(h.row(0), "        q quit  ? help");
}

#[test]
fn a_wide_bar_shows_everything() {
    let mut h = bar(80, "main.rs", five_hints());
    let hints = "q quit  ? help  tab switch  ctrl+p commands  esc back";
    let row = h.row(0);
    assert!(row.starts_with("  main.rs  "), "{row:?}");
    assert!(row.ends_with(hints), "{row:?}");
    assert!(!row.contains('…'));
}

#[test]
fn a_bar_widened_again_shows_its_hints_again() {
    let mut h = bar(40, "main.rs", five_hints());
    assert!(!h.row(0).contains("esc back"));
    h.resize(80, 1);
    assert!(h.row(0).contains("esc back"), "{:?}", h.row(0));
}

fn padded() -> Style {
    let mut style = Style::new();
    style.padding(EdgeInsets::symmetric(1, 0));
    style
}

#[test]
fn other_right_content_stays_while_hints_go() {
    let mut h = Harness::new(25, 1, || {
        install_theme(Theme::dark());
        let mut full = Style::new();
        full.width(Length::Percent(100.0));
        view! {
            box {
                style: full.clone(),
                StatusBar {
                    left: view! { text("main.rs") },
                    right: fragment([
                        view! {
                            KeyHint {
                                key: "q",
                                label: "quit",
                                style: padded(),
                            }
                        },
                        text("Ln 4").into(),
                        view! {
                            KeyHint { key: "?", label: "help", priority: 1 }
                        },
                    ]),
                },
            }
        }
    });
    // 21 columns inside: main.rs (7), the gap (2), Ln 4 (4) and `? help` (6) with its gap fit;
    // ` q quit ` (8) with its gap does not.
    assert_eq!(h.row(0), "  main.rs  Ln 4  ? help");
}
