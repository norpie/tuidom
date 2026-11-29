use tuidom::style::ResolvedColor;
use tuidom_ui::testing::Harness;
use tuidom_ui::view;

use super::*;
use crate::test_support::literal;
use crate::theme::{Palette, Theme, install_theme};

fn harness(tone: Tone) -> Harness {
    Harness::new(12, 1, move || {
        install_theme(Theme::dark());
        view! { box { Badge { text: "3 new".to_string(), tone: tone }, text("x") } }
    })
}

/// The background of the node drawn at column `x`, or of its parent box for a text node.
fn fill(h: &mut Harness, x: i32) -> Option<ResolvedColor> {
    h.row(0);
    let doc = h.document();
    let mut node = doc.node_at(x, 0)?;
    if doc.resolved_style(node).unwrap().background.is_none() {
        node = doc.get_node(node).unwrap().parent?;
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
