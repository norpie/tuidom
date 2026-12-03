//! The shared surface and interaction behavior of floating content.

#[cfg(test)]
mod tests;

use tuidom::Document;
use tuidom::NodeId;
use tuidom::event::{KeyCode, MouseButton};
use tuidom::style::{AnchorAxis, AnchorEdge, Color, PlacementTarget, Position, Style};
use tuidom_ui::{
    Callback, Children, Signal, View, component, derived, node_ref, on_cleanup, on_mount, state,
    use_document, view,
};

use crate::theme::{Theme, use_theme};

/// Where a [`Popover`] starts before the layout engine considers a flip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopoverPlacement {
    /// Below a node, aligned at its left edge.
    Below(NodeId),
    /// Above a node, aligned at its left edge.
    Above(NodeId),
    /// Right of a node, aligned at its top edge.
    Right(NodeId),
    /// Left of a node, aligned at its top edge.
    Left(NodeId),
    /// At a screen cell, extending right and down when space permits.
    Cell {
        /// Screen column.
        x: i32,
        /// Screen row.
        y: i32,
    },
}

impl Default for PopoverPlacement {
    fn default() -> Self {
        Self::Cell { x: 0, y: 0 }
    }
}

/// Why a [`Popover`] was asked to close.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopoverDismiss {
    /// Escape was pressed.
    Escape,
    /// A mouse button was pressed outside the surface.
    PressOutside {
        /// Screen column of the press.
        x: i32,
        /// Screen row of the press.
        y: i32,
    },
}

/// Floating `children`, positioned beside a node or at a screen cell.
///
/// Mount this component while it should be open. It draws through a portal and takes the nearest
/// theme's popover palette. It traps focus by default, restoring previous focus when unmounted.
/// Escape and a press outside call `on_dismiss`; the caller unmounts it to close. A trapping
/// popover consumes the outside press unless its button is in `pass_through` and `on_dismiss`
/// unmounted the popover, in which case the press goes on to what is under the pointer. With
/// `trap_focus: false`, every outside press reaches its original target and focus is not moved
/// or restored. `trap_focus` is read once at mount; remount the popover to change it.
///
/// The preferred side flips when the opposite side shows more of the surface. Across that side,
/// the surface shifts into the screen when it fits. `offset` moves the preferred placement in
/// cells; its signed direction mirrors when the side flips. `style` merges over the surface style.
#[component]
pub fn Popover(
    placement: PopoverPlacement,
    #[prop(default)] offset: (i32, i32),
    #[prop(default = true)] trap_focus: bool,
    #[prop(default)] style: Style,
    #[prop(default)] on_dismiss: Callback<PopoverDismiss>,
    #[prop(default)] pass_through: Vec<MouseButton>,
    #[prop(default)] on_hover_outside: Callback<(i32, i32)>,
    children: Children,
) -> View {
    let theme = use_theme();
    let trapped = trap_focus.get();
    let surface = node_ref();
    let on_dismiss = state(on_dismiss);
    let on_hover_outside = state(on_hover_outside);
    let frame = derived(move || {
        let mut frame = surface_style(theme);
        frame.merge(&style.get());
        // Placement and focus eligibility are owned by the component even when caller style
        // changes its paint or size.
        frame.position(placement_position(placement.get(), offset.get()));
        frame.stacking_context(true);
        frame
    });

    // Outside events only belong to a focus context. A nontrapping surface observes presses
    // before target dispatch, so a target stopping propagation cannot suppress dismissal.
    if !trapped {
        on_mount(move || {
            let (Some(doc), Some(surface)) = (use_document(), surface.node()) else {
                return;
            };
            let mouse_doc = doc.clone();
            let handle = doc.on_mouse_down_capture(move |ev| {
                if !contains(&mouse_doc, surface, ev.target())
                    && let Some(callback) = on_dismiss.try_get()
                {
                    callback.call(PopoverDismiss::PressOutside { x: ev.x, y: ev.y });
                }
            });
            let cleanup_doc = doc.clone();
            on_cleanup(move || {
                cleanup_doc.remove_listener(handle);
            });
            match doc.on_key_press(doc.root(), move |ev| {
                if ev.code == KeyCode::Esc {
                    ev.prevent_default();
                    if let Some(callback) = on_dismiss.try_get() {
                        callback.call(PopoverDismiss::Escape);
                    }
                }
            }) {
                Ok(handle) => on_cleanup(move || {
                    doc.remove_listener(handle);
                }),
                Err(err) => tracing::warn!("popover cannot watch Escape: {err}"),
            }
        });
    }

    view! {
        portal {
            box {
                ref: surface,
                trap_focus: trapped,
                style: frame.get(),
                on_press_outside: move |ev| {
                    // Read first: unmounting in `on_dismiss` disposes the prop.
                    let passes = pass_through.with(|buttons| buttons.contains(&ev.button));
                    if trapped && let Some(callback) = on_dismiss.try_get() {
                        callback.call(PopoverDismiss::PressOutside { x: ev.x, y: ev.y });
                    }
                    if passes {
                        ev.pass_through();
                    }
                },
                on_hover_outside: move |ev| {
                    if let Some(callback) = on_hover_outside.try_get() {
                        callback.call((ev.x, ev.y));
                    }
                },
                on_key_press: move |ev| {
                    if trapped && ev.code == KeyCode::Esc {
                        ev.prevent_default();
                        ev.stop_propagation();
                        if let Some(callback) = on_dismiss.try_get() {
                            callback.call(PopoverDismiss::Escape);
                        }
                    }
                },
                { children },
            }
        }
    }
}

fn contains(doc: &Document, parent: NodeId, mut node: NodeId) -> bool {
    loop {
        if node == parent {
            return true;
        }
        let Some(next) = doc.get_parent(node) else {
            return false;
        };
        node = next;
    }
}

/// The themed background used by both interactive popovers and tooltips.
pub(crate) fn surface_style(theme: Option<Signal<Theme>>) -> Style {
    let mut style = Style::new();
    if let Some(theme) = theme {
        theme.get().palette.declare_on(&mut style);
    }
    style.stacking_context(true);
    style.background(Color::var("--popover"));
    style
}

/// Use the engine's measured, same-frame placement rather than a watched layout rectangle.
pub(crate) fn placement_position(placement: PopoverPlacement, offset: (i32, i32)) -> Position {
    use AnchorEdge::{End, Start};
    let (target, x, y, flip_x, flip_y, clamp_x, clamp_y) = match placement {
        PopoverPlacement::Below(node) => (
            PlacementTarget::Node(node),
            AnchorAxis::new(Start, Start),
            AnchorAxis::new(End, Start),
            false,
            true,
            true,
            false,
        ),
        PopoverPlacement::Above(node) => (
            PlacementTarget::Node(node),
            AnchorAxis::new(Start, Start),
            AnchorAxis::new(Start, End),
            false,
            true,
            true,
            false,
        ),
        PopoverPlacement::Right(node) => (
            PlacementTarget::Node(node),
            AnchorAxis::new(End, Start),
            AnchorAxis::new(Start, Start),
            true,
            false,
            false,
            true,
        ),
        PopoverPlacement::Left(node) => (
            PlacementTarget::Node(node),
            AnchorAxis::new(Start, End),
            AnchorAxis::new(Start, Start),
            true,
            false,
            false,
            true,
        ),
        PopoverPlacement::Cell { x, y } => (
            PlacementTarget::Cell { x, y },
            AnchorAxis::new(Start, Start),
            AnchorAxis::new(Start, Start),
            false,
            true,
            true,
            false,
        ),
    };
    Position::Adaptive {
        target,
        x: x.offset(offset.0),
        y: y.offset(offset.1),
        flip_x,
        flip_y,
        clamp_x,
        clamp_y,
    }
}
