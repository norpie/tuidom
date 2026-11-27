use tuidom::NodeId;
use tuidom::style::{Color, Position, ResolvedColor};
use tuidom_ui::testing::Harness;

/// The concrete color behind a palette entry, for comparing against resolved styles.
pub(crate) fn literal(color: &Color) -> ResolvedColor {
    match color {
        Color::Literal(resolved) => *resolved,
        other => panic!("palette color is not a literal: {other:?}"),
    }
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
    let column = doc.get_node(host).unwrap().children[0];
    let children = doc.get_node(column).unwrap().children;
    let marker = children
        .iter()
        .position(|&child| {
            let style = doc.resolved_style(child).unwrap();
            matches!(style.position, Position::Absolute { .. })
                && doc.get_node(child).unwrap().children.is_empty()
        })
        .unwrap_or_else(|| panic!("no label marker in {column:?}"));
    children[marker + 1]
}
