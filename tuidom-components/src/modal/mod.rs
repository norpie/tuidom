#[cfg(test)]
mod tests;

use tuidom::event::KeyCode;
use tuidom::style::{AlignItems, Color, FlexDirection, JustifyContent, Length, Position, Style};
use tuidom_ui::{
    Callback, Children, Derived, Signal, View, component, derived, provide_context, state, view,
};

use crate::drawer::DrawerEdge;
use crate::panel::Panel;
use crate::theme::{Theme, use_theme};

/// A [`Panel`] centered over everything else while `open` is true, holding `title` and
/// `children`.
///
/// Behind it the screen is dimmed with `--background`, and everything there is inert: focus is
/// trapped in the modal, starting on its first focusable node unless a component inside has
/// `autofocus`, and goes back to where it was when the modal closes. While `dismissible` is true, Escape and a press outside the panel set `open`
/// to false and call `on_dismiss`, which closing it from code does not. Otherwise closing is up to
/// the content, such as a button that sets `open` itself.
///
/// The modal is a form: plain Enter in any [`TextInput`](crate::TextInput),
/// [`NumberInput`](crate::NumberInput) or submitting [`TextArea`](crate::TextArea) inside it calls
/// `on_submit`, after the field's own. A `NumberInput` reads its text into its value first.
///
/// `style` is merged over the panel's own style.
#[component]
pub fn Modal(
    open: Signal<bool>,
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
        place: derived(|| Place::Center),
    })
}

/// What a text field inside a [`Modal`] or [`Drawer`](crate::Drawer) calls after its own
/// `on_submit`.
#[derive(Clone, Copy)]
pub(crate) struct FormSubmit(pub(crate) Signal<Callback<()>>);

/// Provides the modal's [`FormSubmit`] to the children built inside it.
#[component]
fn Form(on_submit: Callback<()>, children: Children) -> View {
    provide_context(FormSubmit(state(on_submit)));
    View::from(children)
}

/// Where an overlay's panel sits on the screen.
#[derive(Clone, Copy, PartialEq, Default)]
pub(crate) enum Place {
    #[default]
    Center,
    /// Against one edge, `size` cells deep and the full length of the edge.
    Edge(DrawerEdge, u16),
}

/// What a [`Modal`] or a [`Drawer`](crate::Drawer) is built from.
pub(crate) struct Overlay {
    pub(crate) open: Signal<bool>,
    pub(crate) title: Signal<String>,
    pub(crate) dismissible: Signal<bool>,
    pub(crate) on_dismiss: Callback<()>,
    pub(crate) on_submit: Signal<Callback<()>>,
    pub(crate) style: Signal<Style>,
    pub(crate) children: Children,
    pub(crate) place: Derived<Place>,
}

pub(crate) fn overlay(overlay: Overlay) -> View {
    let Overlay {
        open,
        title,
        dismissible,
        on_dismiss,
        on_submit,
        style,
        children,
        place,
    } = overlay;
    let theme = use_theme();
    let backdrop = derived(move || backdrop(theme, place.get()));
    let on_dismiss = state(on_dismiss);
    let dismiss = move || {
        if dismissible.get() {
            open.set(false);
            if let Some(on_dismiss) = on_dismiss.try_get() {
                on_dismiss.call(());
            }
        }
    };
    let panel = derived(move || {
        let mut panel = Style::new();
        panel.background(Color::var("--popover"));
        panel.color_var("--foreground", Color::var("--popover-foreground"));
        if matches!(place.get(), Place::Edge(..)) {
            panel.flex_grow(1.0);
        }
        panel.merge(&style.get());
        panel
    });

    view! {
        if open.get() {
            portal {
                box {
                    style: backdrop.get(),
                    box {
                        trap_focus: true,
                        style: card(place.get()),
                        on_press_outside: move |_| dismiss(),
                        on_key_press: move |ev| {
                            if ev.code == KeyCode::Esc {
                                ev.prevent_default();
                                ev.stop_propagation();
                                dismiss();
                            }
                        },
                        Panel { title: title.get(), style: panel.get(), Form { on_submit: on_submit.get(), { children } } },
                    },
                }
            }
        }
    }
}

/// The dimmed full-screen layer the panel is placed on. The palette is declared on it because
/// the portal mounts it outside any `ThemeScope` the modal sits in.
fn backdrop(theme: Option<Signal<Theme>>, place: Place) -> Style {
    let mut style = Style::new();
    if let Some(theme) = theme {
        theme.get().palette.declare_on(&mut style);
    }
    style.position(Position::Absolute { x: 0, y: 0 });
    style.width(Length::Percent(100.0));
    style.height(Length::Percent(100.0));
    style.background(Color::var("--background").with_alpha(0.6));
    match place {
        Place::Center => {
            style.justify_content(JustifyContent::Center);
            style.align_items(AlignItems::Center);
        }
        Place::Edge(edge, _) => {
            style.flex_direction(match edge {
                DrawerEdge::Left | DrawerEdge::Right => FlexDirection::Row,
                DrawerEdge::Top | DrawerEdge::Bottom => FlexDirection::Column,
            });
            style.justify_content(match edge {
                DrawerEdge::Left | DrawerEdge::Top => JustifyContent::FlexStart,
                DrawerEdge::Right | DrawerEdge::Bottom => JustifyContent::FlexEnd,
            });
            style.align_items(AlignItems::Stretch);
        }
    }
    style
}

fn card(place: Place) -> Style {
    let mut style = Style::new();
    style.stacking_context(true);
    // Never past the screen, so content that can shrink, such as a scrolling list, does.
    style.flex_direction(FlexDirection::Column);
    style.max_width(Length::Percent(100.0));
    style.max_height(Length::Percent(100.0));
    if let Place::Edge(edge, size) = place {
        style.flex_shrink(0.0);
        match edge {
            DrawerEdge::Left | DrawerEdge::Right => style.width(Length::Cells(size)),
            DrawerEdge::Top | DrawerEdge::Bottom => style.height(Length::Cells(size)),
        }
    }
    style
}
