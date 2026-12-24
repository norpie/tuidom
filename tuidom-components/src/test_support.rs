use tuidom::headless::{ScreenCell, ScreenColor};
use tuidom::style::{Color, Position, ResolvedColor, Style};
use tuidom::{Document, NodeId};
use tuidom_ui::testing::Harness;
use tuidom_ui::view;

use crate::theme::{FocusMark, Theme, install_theme};

/// The concrete color behind a palette entry, for comparing against resolved styles.
pub(crate) fn literal(color: &Color) -> ResolvedColor {
    let doc = Document::new();
    doc.resolve_color(doc.root(), color)
        .unwrap()
        .unwrap_or_else(|| panic!("palette color does not resolve on its own: {color:?}"))
}

/// The drawn cell `needle` starts in.
pub(crate) fn cell(h: &mut Harness, needle: &str) -> ScreenCell {
    let (x, y) = h
        .find_text(needle)
        .unwrap_or_else(|| panic!("{needle:?} is not on screen"));
    h.cell(x, y).unwrap_or_else(|| panic!("no cell at {x},{y}"))
}

/// The dark theme showing focus as `focus`.
pub(crate) fn marking(focus: FocusMark) -> Theme {
    let mut theme = Theme::dark();
    theme.shape.focus = focus;
    theme
}

/// Press on the start of `needle` and release one cell to its right, as a click that wobbles.
pub(crate) fn wobble(h: &mut Harness, needle: &str) {
    let (x, y) = h
        .find_text(needle)
        .unwrap_or_else(|| panic!("{needle:?} is not on screen"));
    h.drag((x, y), &[(x + 1, y)]);
}

/// The field inside the column a field component mounts as `host`'s first child: the node after
/// the label block's out-of-flow marker.
pub(crate) fn field_of(h: &mut Harness, host: NodeId) -> NodeId {
    let doc = h.document();
    let column = doc.node(host).unwrap().children[0];
    let children = doc.node(column).unwrap().children;
    let marker = children
        .iter()
        .position(|&child| {
            let style = doc.resolved_style(child).unwrap();
            matches!(style.position, Position::Absolute { .. })
                && doc.node(child).unwrap().children.is_empty()
        })
        .unwrap_or_else(|| panic!("no label marker in {column:?}"));
    children[marker + 1]
}

/// How `theme` shows its palette color `var` on screen, read off a cell filled with it.
pub(crate) fn shown(theme: &Theme, var: &'static str) -> ScreenColor {
    let theme = theme.clone();
    let mut h = Harness::new(1, 1, move || {
        install_theme(theme.clone());
        let mut fill = Style::new();
        fill.background(Color::var(var));
        view! { box { style: fill.clone(), text(" ") } }
    });
    h.cell(0, 0).unwrap().bg.unwrap()
}
