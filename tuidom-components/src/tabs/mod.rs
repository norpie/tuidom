#[cfg(test)]
mod tests;

use tuidom::event::KeyCode;
use tuidom::style::{Color, EdgeInsets, FlexDirection, Style};
use tuidom_ui::{Children, Signal, View, component, derived, node_ref, state, view};

use crate::autofocus::focus_item_on_mount;
use crate::roving::focus_item;
use crate::theme::{Density, FocusMark, Shape, bar_edge, use_shape};

/// A strip of `tabs` above `children`, with `selected` the index of the active tab, read and
/// written.
///
/// The strip has no fill of its own, so it sits on what is behind it. The active tab is filled
/// `--accent` with its label bold in `--foreground`; the others have no fill and
/// `--muted-foreground` labels. It is a single tab stop, on the active tab, but each tab takes
/// focus on its own, so hovering one focuses it and the theme's focus mark is drawn on it. Under
/// the bar mark the focused tab draws the bar in `--ring` in its left padding, so it does not
/// move, and a focused tab that is not the active one is filled `--muted` so the bar sits at the
/// edge of a fill. A ring tints the tab's fill toward `--foreground`, from `--accent` on the
/// active tab and `--muted` on the others. Left and Right move focus and switch tabs together, falling
/// through to spatial navigation at the first and last tab. Enter, Space, or a click activates a
/// tab. The children are placed below the strip whatever the tab; pick the pane in them
/// with a `match` on `selected`.
///
/// `disabled` blocks focus and switching on the strip, not the content below, mutes every label
/// and fills the active tab `--muted`, its label still bold.
///
/// `autofocus` focuses the active tab once the strip is mounted, unless disabled then.
///
/// `style` is merged over the outer column's own style.
#[component]
pub fn Tabs(
    tabs: Vec<String>,
    selected: Signal<usize>,
    #[prop(default)] disabled: bool,
    #[prop(default)] autofocus: bool,
    #[prop(default)] style: Style,
    children: Children,
) -> View {
    let shape = use_shape();
    let focused = state(None::<usize>);
    let strip_ref = node_ref();
    let stop = move || {
        let last = tabs.get().len().saturating_sub(1);
        selected.get().min(last)
    };
    focus_item_on_mount(strip_ref, stop, autofocus, disabled);
    let column = derived(move || {
        let mut column = Style::new();
        column.flex_direction(FlexDirection::Column);
        column.merge(&style.get());
        column
    });
    let tab = move |index: usize| TabLook {
        active: selected.get() == index,
        focused: focused.get() == Some(index),
        disabled: disabled.get(),
        shape: shape.get(),
    };
    let tab_stop = move |index: usize| stop() == index;

    view! {
        box {
            style: column.get(),
            box {
                ref: strip_ref,
                disabled: disabled.get(),
                style: strip(),
                on_key_press: move |ev| {
                    let Some(current) = focused.get() else {
                        return;
                    };
                    let last = tabs.get().len().saturating_sub(1);
                    let chosen = match ev.code {
                        KeyCode::Left if current > 0 => current - 1,
                        KeyCode::Right if current < last => current + 1,
                        KeyCode::Enter | KeyCode::Char(' ') => current,
                        _ => return,
                    };
                    ev.prevent_default();
                    ev.stop_propagation();
                    selected.set(chosen);
                    focus_item(strip_ref, chosen);
                },
                each i, name in tabs.get() key = (i, name.clone()) {
                    box {
                        "item": i,
                        focusable: true,
                        tab_stop: tab_stop(i),
                        style: tab(i).frame(),
                        on_focus: move |_| focused.set(Some(i)),
                        on_blur: move |_| focused.set(None),
                        on_click: move || selected.set(i),
                        text(name.clone()) { style: tab(i).label() },
                    }
                },
            },
            { children },
        }
    }
}

fn strip() -> Style {
    let mut style = Style::new();
    style.selectable(false);
    style
}

/// How far a ring focus moves a tab's fill toward `--foreground`.
const FOCUS_TINT: f64 = 0.1;

#[derive(Clone, Default)]
struct TabLook {
    active: bool,
    focused: bool,
    disabled: bool,
    shape: Shape,
}

impl TabLook {
    fn mark(&self) -> Option<FocusMark> {
        (self.focused && !self.disabled).then_some(self.shape.focus)
    }

    fn frame(&self) -> Style {
        let mut style = Style::new();
        let padding = match self.shape.density {
            Density::Compact => 1,
            Density::Comfortable => 2,
        };
        if self.mark() == Some(FocusMark::Bar) {
            // The bar takes a cell of the padding, so the tab is as wide as unmarked.
            bar_edge(
                &mut style,
                EdgeInsets::new(0, padding, 0, padding - 1),
                Some(Color::var("--ring")),
            );
        } else {
            style.padding(EdgeInsets::symmetric(padding, 0));
        }
        let base = if self.active { "--accent" } else { "--muted" };
        match self.mark() {
            Some(FocusMark::Reverse) => style.background(Color::var("--foreground")),
            Some(FocusMark::Ring) => {
                style.background(Color::var(base).mix(Color::var("--foreground"), FOCUS_TINT));
            }
            Some(FocusMark::Bar) => style.background(Color::var(base)),
            _ if self.active && self.disabled => style.background(Color::var("--muted")),
            _ if self.active => style.background(Color::var("--accent")),
            _ => {}
        }
        style
    }

    fn label(&self) -> Style {
        let mut style = Style::new();
        let color = match self.mark() {
            Some(FocusMark::Reverse) => "--background",
            Some(FocusMark::Ring | FocusMark::Bar) => "--foreground",
            _ if self.active && !self.disabled => "--foreground",
            _ => "--muted-foreground",
        };
        style.color(Color::var(color));
        if self.active {
            style.bold(true);
        }
        if self.mark() == Some(FocusMark::Underline) {
            style.underline(true);
        }
        style
    }
}
