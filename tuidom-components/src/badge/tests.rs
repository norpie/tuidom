use tuidom::style::{Color, ResolvedColor, Style};
use tuidom_ui::testing::Harness;
use tuidom_ui::view;

use super::*;
use crate::test_support::{cell, literal, shown};
use crate::theme::{Palette, Theme, install_theme};

fn harness(tone: Tone) -> Harness {
    Harness::new(12, 1, move || {
        install_theme(Theme::dark());
        view! { box { Badge { text: "3 new", tone: tone }, text("x") } }
    })
}

/// The background of the node drawn at column `x`, or of its parent box for a text node.
fn fill(h: &mut Harness, x: i32) -> Option<ResolvedColor> {
    h.row(0);
    let doc = h.document();
    let mut node = doc.node_at(x, 0)?;
    if doc.resolved_style(node).unwrap().background.is_none() {
        node = doc.node(node).unwrap().parent?;
    }
    doc.resolved_style(node).unwrap().background
}

#[test]
fn a_badge_pads_its_text_on_its_tones_fill() {
    let mut h = harness(Tone::Warning);
    assert_eq!(h.row(0), " 3 new x");
    let warning = literal(&Palette::dark().warning);
    assert_eq!(fill(&mut h, 0), Some(warning));
    assert_eq!(fill(&mut h, 6), Some(warning));
    assert_ne!(fill(&mut h, 7), Some(warning));
}

#[test]
fn the_text_is_drawn_in_the_color_read_against_the_fill() {
    let mut h = harness(Tone::Warning);
    let fg = cell(&mut h, "3").fg.unwrap();
    assert_eq!((fg.r, fg.g, fg.b), (0, 0, 0));
}

#[test]
fn a_style_from_the_app_reaches_the_text() {
    let mut h = Harness::new(12, 1, move || {
        install_theme(Theme::dark());
        let mut style = Style::new();
        style.italic(true);
        style.color(Color::var("--chart-1"));
        view! { box { Badge { text: "3 new", style: style.clone() } } }
    });
    let drawn = cell(&mut h, "3");
    assert!(drawn.italic);
    assert_eq!(drawn.fg, Some(shown(&Theme::dark(), "--chart-1")));
}

#[test]
fn each_tone_fills_with_its_own_color() {
    let palette = Palette::dark();
    for (tone, color) in [
        (Tone::Default, &palette.primary),
        (Tone::Success, &palette.success),
        (Tone::Destructive, &palette.destructive),
    ] {
        let mut h = harness(tone);
        assert_eq!(fill(&mut h, 1), Some(literal(color)));
    }
}
