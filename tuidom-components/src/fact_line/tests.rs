use tuidom::style::Style;
use tuidom_ui::testing::Harness;
use tuidom_ui::view;

use super::*;
use crate::test_support::shown;
use crate::theme::{Theme, install_theme};

#[test]
fn facts_are_joined_by_a_faint_dot_each_in_its_tone() {
    let mut h = Harness::new(30, 1, || {
        install_theme(Theme::dark());
        view! {
            FactLine {
                facts: vec![
                    Fact::new("Build").tone(LabelTone::Accent),
                    Fact::new(String::from("Big Pickle")).tone(LabelTone::Default),
                    Fact::new("2.3s"),
                ]
            }
        }
    });
    assert_eq!(h.row(0).trim_end(), "Build \u{b7} Big Pickle \u{b7} 2.3s");
    let theme = Theme::dark();
    let mut fg = |x| h.cell(x, 0).unwrap().fg;
    assert_eq!(fg(0), Some(shown(&theme, "--primary")));
    assert_eq!(fg(4), Some(shown(&theme, "--primary")));
    assert_eq!(fg(6), Some(shown(&theme, "--faint-foreground")));
    assert_eq!(fg(8), Some(shown(&theme, "--foreground")));
    assert_eq!(fg(19), Some(shown(&theme, "--faint-foreground")));
    assert_eq!(fg(21), Some(shown(&theme, "--muted-foreground")));
}

#[test]
fn one_fact_draws_no_separator_and_empty_facts_are_left_out() {
    let mut h = Harness::new(20, 1, || {
        install_theme(Theme::dark());
        view! { FactLine { facts: vec![Fact::new(""), Fact::new("only"), Fact::new("")] } }
    });
    assert_eq!(h.row(0).trim_end(), "only");
}

#[test]
fn the_style_prop_merges_over_the_line() {
    let mut h = Harness::new(20, 1, || {
        install_theme(Theme::dark());
        let mut bold = Style::new();
        bold.bold(true);
        view! { FactLine { facts: vec![Fact::new("x")], style: bold.clone() } }
    });
    assert!(h.cell(0, 0).unwrap().bold);
}

#[test]
fn a_fact_in_parts_draws_each_in_its_tone() {
    let mut h = Harness::new(30, 1, || {
        install_theme(Theme::dark());
        view! {
            FactLine {
                facts: vec![
                    Fact::new("Engineering")
                        .tone(LabelTone::Default)
                        .part(" \u{203a} ", LabelTone::Faint)
                        .part("Engine", LabelTone::Default),
                    Fact::new("").part("", LabelTone::Faint),
                ]
            }
        }
    });
    assert_eq!(h.row(0).trim_end(), "Engineering \u{203a} Engine");
    let theme = Theme::dark();
    let mut fg = |x| h.cell(x, 0).unwrap().fg;
    assert_eq!(fg(0), Some(shown(&theme, "--foreground")));
    assert_eq!(fg(12), Some(shown(&theme, "--faint-foreground")));
    assert_eq!(fg(14), Some(shown(&theme, "--foreground")));
}
