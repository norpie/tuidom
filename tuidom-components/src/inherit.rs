use tuidom::style::Style;

/// The style of a text whose box says how it is drawn: a text is otherwise painted in its own
/// color, bold, italic and underline, whatever its box sets.
pub(crate) fn inherited() -> Style {
    let mut style = Style::new();
    style.inherit_color();
    style.inherit_bold();
    style.inherit_italic();
    style.inherit_underline();
    style
}
