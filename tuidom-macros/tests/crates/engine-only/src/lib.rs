//! `style!` in a crate that depends on the engine and takes the macro from `tuidom-macros`.
//! The styles cover every engine path the macro emits.

use tuidom::style::Style;
use tuidom_macros::style;

// Compiles the example in `tuidom-macros`' README, which that crate cannot do itself.
#[cfg(doctest)]
#[doc = include_str!("../../../../README.md")]
struct MacrosReadme;

/// A style for the others to start from.
pub fn base() -> Style {
    style! { color: white }
}

/// Lengths, edges, gaps, enums, state keywords and a base.
pub fn layout() -> Style {
    style! {
        ..base(),
        width: 50%,
        height: 3,
        min_width: auto,
        padding: 1 2,
        gap: 1 2,
        flex_direction: column,
        opacity: inherit,
        z_index: unset,
        position: absolute(1, -2),
    }
}

/// Borders, sides and charsets.
pub fn edges() -> Style {
    style! {
        border: rounded top bottom,
        half_block_edges: top left,
        scrollbar_charset: block,
        position: flow,
        gap: 1,
    }
}

/// The values that name no sides, or all of them.
pub fn whole_edges() -> Style {
    style! {
        border: single,
        half_block_edges: all,
    }
}

/// No border and no edges.
pub fn no_edges() -> Style {
    style! {
        border: none,
        half_block_edges: none,
    }
}

/// Color variables and derived colors.
pub fn colors() -> Style {
    style! {
        --accent: oklch(0.6, 0.2, 250),
        background: --accent.darken(0.1),
        color: current_bg.mix(white, 0.2),
    }
}

#[cfg(test)]
mod tests {
    use tuidom::style::{
        Border, BorderCharset, Color, EdgeInsets, FlexDirection, FlexGap, Length, Position,
        ScrollbarCharset, Sides,
    };

    use super::*;

    #[test]
    fn layout_matches_the_setters() {
        let mut expected = Style::new();
        expected.color(Color::white());
        expected.width(Length::Percent(50.0));
        expected.height(Length::Cells(3));
        expected.min_width(Length::Auto);
        expected.padding(EdgeInsets::new(1, 2, 1, 2));
        expected.gap(FlexGap::new(1, 2));
        expected.flex_direction(FlexDirection::Column);
        expected.inherit_opacity();
        expected.unset_z_index();
        expected.position(Position::Absolute { x: 1, y: -2 });
        assert_eq!(layout(), expected);
    }

    #[test]
    fn edges_match_the_setters() {
        let mut expected = Style::new();
        expected.border(
            Border::new(BorderCharset::rounded()).with_sides(Sides::new(true, false, true, false)),
        );
        expected.half_block_edges(Sides::new(true, false, false, true));
        expected.scrollbar_charset(ScrollbarCharset::block());
        expected.position(Position::Flow);
        expected.gap(FlexGap::all(1));
        assert_eq!(edges(), expected);

        let mut expected = Style::new();
        expected.border(Border::new(BorderCharset::single()));
        expected.half_block_edges(Sides::ALL);
        assert_eq!(whole_edges(), expected);

        let mut expected = Style::new();
        expected.border(Border::none());
        expected.half_block_edges(Sides::NONE);
        assert_eq!(no_edges(), expected);
    }

    #[test]
    fn colors_match_the_setters() {
        let mut expected = Style::new();
        expected.color_var("--accent", Color::oklch(0.6, 0.2, 250.0));
        expected.background(Color::var("--accent").darken(0.1));
        expected.color(Color::current_bg().mix(Color::white(), 0.2));
        assert_eq!(colors(), expected);
    }
}
