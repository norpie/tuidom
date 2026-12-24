use std::time::Duration;

use tuidom_ui::testing::Harness;
use tuidom_ui::{state, view};

use super::*;
use crate::test_support::{cell, literal, shown};
use crate::theme::{Palette, Theme, install_theme};

#[test]
fn it_turns_on_the_engine_clock_beside_its_label() {
    let mut h = Harness::new(12, 1, || {
        install_theme(Theme::dark());
        view! { box { Spinner { label: "Loading" } } }
    });
    assert_eq!(h.row(0).trim_end(), "⠋ Loading");
    h.advance(Duration::from_millis(80));
    assert_eq!(h.row(0).trim_end(), "⠙ Loading");
    h.advance(Duration::from_millis(80 * 9));
    assert_eq!(h.row(0).trim_end(), "⠋ Loading");
}

#[test]
fn the_glyph_is_primary_and_a_bare_spinner_is_one_cell() {
    let mut h = Harness::new(4, 1, || {
        install_theme(Theme::dark());
        view! { box { Spinner {} } }
    });
    assert_eq!(h.row(0), "⠋");
    let doc = h.document().clone();
    let outer = doc.node(doc.root()).unwrap().children[0];
    let spinner = doc.node(outer).unwrap().children[0];
    let glyph = doc.node(spinner).unwrap().children[0];
    assert_eq!(
        doc.resolved_style(glyph).unwrap().color,
        literal(&Palette::dark().primary)
    );
}

#[test]
fn the_glyph_takes_its_tone_and_a_new_one_does_not_restart_it() {
    let tone = state(LabelTone::Accent);
    let mut h = Harness::new(4, 1, move || {
        install_theme(Theme::dark());
        view! { box { Spinner { tone: tone.get() } } }
    });
    h.advance(Duration::from_millis(80));
    for (next, var) in [
        (LabelTone::Default, "--foreground"),
        (LabelTone::Muted, "--muted-foreground"),
        (LabelTone::Faint, "--faint-foreground"),
        (LabelTone::Accent, "--primary"),
        (LabelTone::Success, "--success"),
        (LabelTone::Warning, "--warning"),
        (LabelTone::Destructive, "--destructive"),
    ] {
        tone.set(next);
        let glyph = h.cell(0, 0).unwrap();
        assert_eq!(glyph.text, "⠙", "{next:?}");
        assert_eq!(glyph.fg, Some(shown(&Theme::dark(), var)), "{next:?}");
    }
}

#[test]
fn the_label_takes_the_color_and_bold_of_the_spinners_style() {
    let mut h = Harness::new(12, 1, || {
        install_theme(Theme::dark());
        let mut style = Style::new();
        style.color(Color::var("--warning"));
        style.bold(true);
        view! { box { Spinner { label: "Loading", style: style.clone() } } }
    });
    let label = cell(&mut h, "Loading");
    assert_eq!(label.fg, Some(shown(&Theme::dark(), "--warning")));
    assert!(label.bold);
    assert_eq!(
        h.cell(0, 0).unwrap().fg,
        Some(shown(&Theme::dark(), "--primary"))
    );
}
