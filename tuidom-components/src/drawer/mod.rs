#[cfg(test)]
mod tests;

use tuidom::style::Style;
use tuidom_ui::{Callback, Children, Signal, View, component, derived, state};

use crate::modal::{Overlay, Place, overlay};

/// The edge of the screen a [`Drawer`] is drawn against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DrawerEdge {
    /// The left edge.
    Left,
    /// The right edge.
    #[default]
    Right,
    /// The top edge.
    Top,
    /// The bottom edge.
    Bottom,
}

/// A [`Modal`](crate::Modal) drawn against an `edge` of the screen instead of in its middle:
/// `size` cells deep, in columns against the left or right edge and in rows against the top or
/// bottom, and the full length of the edge.
///
/// It dims and blocks the rest of the screen, traps focus, and closes on Escape or a press outside
/// it while `dismissible` is true, as a modal does. Focus starts on its first focusable node, or
/// on the component inside with `autofocus`. It is a form as a modal is: plain Enter in a
/// text field inside it calls `on_submit`, after the field's own.
///
/// `style` is merged over the panel's own style.
#[component]
pub fn Drawer(
    open: Signal<bool>,
    #[prop(default)] edge: DrawerEdge,
    #[prop(default = 32)] size: u16,
    #[prop(default)] title: String,
    #[prop(default = true)] dismissible: bool,
    #[prop(default)] on_dismiss: Callback<()>,
    #[prop(default)] on_submit: Callback<()>,
    #[prop(default)] style: Style,
    children: Children,
) -> View {
    overlay(Overlay {
        open,
        title,
        dismissible,
        on_dismiss,
        on_submit: state(on_submit),
        style,
        children,
        place: derived(move || Place::Edge(edge.get(), size.get())),
    })
}
