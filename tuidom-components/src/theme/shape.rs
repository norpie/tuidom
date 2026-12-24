use tuidom::style::{BackgroundClip, Border, BorderCharset, Color, EdgeInsets, Sides, Style};

/// The non-color half of a theme: how components frame, space, and mark themselves.
///
/// Fields may be added, so end a literal in `..Default::default()` or another base.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    /// Characters bordered surfaces and lines such as dividers draw with. The terminal stand-in
    /// for a corner radius.
    pub border: BorderCharset,
    /// How buttons are framed.
    pub button: Surface,
    /// How fields are framed: the text input, the select trigger, and the list a select or menu
    /// opens.
    pub field: Surface,
    /// How containers are framed: panels and modals.
    pub container: Surface,
    /// How much padding sits inside controls and containers.
    pub density: Density,
    /// How a focused component shows it.
    pub focus: FocusMark,
    /// How a collection draws its selected row.
    pub row: RowHighlight,
}

impl Default for Shape {
    fn default() -> Self {
        Self {
            border: BorderCharset::rounded(),
            button: Surface::Flat,
            field: Surface::Flat,
            container: Surface::Flat,
            density: Density::Comfortable,
            focus: FocusMark::Bar,
            row: RowHighlight::Bar,
        }
    }
}

/// How a surface is framed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Surface {
    /// A border in the theme's charset, which takes a cell on each side.
    #[default]
    Bordered,
    /// Half-block edges, which frame the fill without taking layout space.
    HalfBlock,
    /// The fill alone.
    Flat,
}

/// How much padding sits inside controls and containers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Density {
    /// The least padding that keeps content readable.
    Compact,
    /// A cell more on the long axis.
    #[default]
    Comfortable,
}

/// How a focused component shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum FocusMark {
    /// Its border or edge takes `--ring`.
    #[default]
    Ring,
    /// Its label is underlined.
    Underline,
    /// Its colors swap.
    Reverse,
    /// A thin bar in `--ring` down the left edge of a flat field or button. Everything else with
    /// a focus mark treats it as `Ring`.
    Bar,
}

/// How a collection draws its selected row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum RowHighlight {
    /// The row's colors change.
    #[default]
    Fill,
    /// A thin bar down the row's left edge, over a fill, with the text staying bright.
    Bar,
}

/// A heavy vertical line, ending in `╹` on the bottom row; only `left` is drawn, as a left-only
/// border. The end sits on the corner a half-block bottom edge makes.
pub(crate) const BAR: BorderCharset = BorderCharset {
    top: '\u{2503}',
    right: '\u{2503}',
    bottom: '\u{2503}',
    left: '\u{2503}',
    top_left: '\u{2503}',
    top_right: '\u{2503}',
    bottom_left: '\u{2579}',
    bottom_right: '\u{2503}',
};

/// The bar's column with nothing in it, so a component's content sits in the same place whether
/// or not the bar shows.
const BLANK: BorderCharset = BorderCharset {
    top: ' ',
    right: ' ',
    bottom: ' ',
    left: ' ',
    top_left: ' ',
    top_right: ' ',
    bottom_left: ' ',
    bottom_right: ' ',
};

/// The theme's accent bar: a left-only border drawn as a heavy vertical line. Put it on any box
/// with `border_color` set to `--primary` (or `--ring`) to mark it the way the theme's own
/// components do, such as a message in a transcript, and set `background_clip` to `PaddingBox`
/// beside it so the bar sits on what is behind the box instead of on its fill. The charset needs
/// no theme, so this is a free function.
pub fn accent_bar() -> Border {
    Border::new(BAR).with_sides(Sides::new(false, false, false, true))
}

/// Sets `style`'s left edge to the bar's column, a left-only border under
/// `BackgroundClip::PaddingBox`, so the column is never filled. `Some(color)` draws the bar in it;
/// `None` draws blanks, so the content box is the same either way. `padding` is the whole inset
/// because a style has no per-side padding setter.
pub(crate) fn bar_edge(style: &mut Style, padding: EdgeInsets, color: Option<Color>) {
    match color {
        Some(color) => {
            style.border(accent_bar());
            style.border_color(color);
        }
        None => style.border(Border::new(BLANK).with_sides(Sides::new(false, false, false, true))),
    }
    style.background_clip(BackgroundClip::PaddingBox);
    style.padding(padding);
}

impl FocusMark {
    /// The mark components that have no bar draw: `Bar` rings.
    pub(crate) fn without_bar(self) -> Self {
        match self {
            Self::Bar => Self::Ring,
            mark => mark,
        }
    }
}
