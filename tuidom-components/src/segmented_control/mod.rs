#[cfg(test)]
mod tests;

use tuidom::event::KeyCode;
use tuidom::style::{AlignItems, Color, EdgeInsets, FlexDirection, Style};
use tuidom_ui::{Signal, View, component, derived, node_ref, state, view};

use crate::autofocus::focus_item_on_mount;
use crate::roving::focus_item;
use crate::theme::{Density, FocusMark, Shape, use_shape};

/// A row of `options` joined into one bar, one of which is selected: `selected` is the index
/// into `options`, read and written. A compact stand-in for a [`RadioGroup`](crate::RadioGroup)
/// when the options are few and short.
///
/// The bar is drawn in `--muted` with the selected segment filled with `--primary`. It is a
/// single tab stop, on the selected segment, but each segment takes focus on its own, so hovering
/// one focuses it and the theme's focus mark is drawn on it. Left and Right move focus and the
/// selection together, falling through to spatial navigation at the first and last segment.
/// Enter, Space, or a click selects a segment. `disabled` blocks focus and selection, mutes
/// every label and fills the selected segment with `--border`.
///
/// `autofocus` focuses the selected segment, the bar's tab stop, once the bar is mounted, unless
/// disabled then.
///
/// `style` is merged over the bar's own style.
#[component]
pub fn SegmentedControl(
    options: Vec<String>,
    selected: Signal<usize>,
    #[prop(default)] disabled: bool,
    #[prop(default)] autofocus: bool,
    #[prop(default)] style: Style,
) -> View {
    let shape = use_shape();
    let focused = state(None::<usize>);
    let bar_ref = node_ref();
    let stop = move || {
        let last = options.with(Vec::len).saturating_sub(1);
        selected.get().min(last)
    };
    focus_item_on_mount(bar_ref, stop, autofocus, disabled);
    let bar = derived(move || {
        let mut bar = Style::new();
        bar.flex_direction(FlexDirection::Row);
        bar.flex_shrink(0.0);
        bar.align_self(AlignItems::FlexStart);
        bar.selectable(false);
        bar.background(Color::var("--muted"));
        bar.merge(&style.get());
        bar
    });
    let segment = move |index: usize| SegmentLook {
        selected: selected.get() == index,
        focused: focused.get() == Some(index),
        disabled: disabled.get(),
        shape: shape.get(),
    };
    let tab_stop = move |index: usize| stop() == index;

    view! {
        box {
            ref: bar_ref,
            disabled: disabled.get(),
            style: bar.get(),
            on_key_press: move |ev| {
                let Some(current) = focused.get() else {
                    return;
                };
                let last = options.with(Vec::len).saturating_sub(1);
                let chosen = match ev.code {
                    KeyCode::Left if current > 0 => current - 1,
                    KeyCode::Right if current < last => current + 1,
                    KeyCode::Enter | KeyCode::Char(' ') => current,
                    _ => return,
                };
                ev.prevent_default();
                ev.stop_propagation();
                selected.set(chosen);
                focus_item(bar_ref, chosen);
            },
            each i, option in options.get() key = (i, option.clone()) {
                box {
                    "item": i,
                    focusable: true,
                    tab_stop: tab_stop(i),
                    style: segment(i).frame(),
                    on_focus: move |_| focused.set(Some(i)),
                    on_blur: move |_| focused.set(None),
                    on_click: move || selected.set(i),
                    text(option.clone()) { style: segment(i).label() },
                }
            },
        }
    }
}

/// How far a ring focus moves a segment's fill toward `--foreground`.
const FOCUS_TINT: f64 = 0.15;

#[derive(Clone, Default)]
struct SegmentLook {
    selected: bool,
    focused: bool,
    disabled: bool,
    shape: Shape,
}

impl SegmentLook {
    fn mark(&self) -> Option<FocusMark> {
        (self.focused && !self.disabled).then_some(self.shape.focus.without_bar())
    }

    fn fill(&self) -> &'static str {
        match (self.selected, self.disabled) {
            (true, false) => "--primary",
            (true, true) => "--border",
            (false, _) => "--muted",
        }
    }

    fn frame(&self) -> Style {
        let mut style = Style::new();
        let padding = match self.shape.density {
            Density::Compact => 1,
            Density::Comfortable => 2,
        };
        style.padding(EdgeInsets::symmetric(padding, 0));
        match self.mark() {
            Some(FocusMark::Reverse) => style.background(Color::var("--foreground")),
            Some(FocusMark::Ring) => style
                .background(Color::var(self.fill()).mix(Color::var("--foreground"), FOCUS_TINT)),
            _ if self.selected => style.background(Color::var(self.fill())),
            _ => {}
        }
        style
    }

    fn label(&self) -> Style {
        let mut style = Style::new();
        let color = match self.mark() {
            Some(FocusMark::Reverse) => "--background",
            _ if self.selected && !self.disabled => "--primary-foreground",
            _ => "--muted-foreground",
        };
        style.color(Color::var(color));
        if self.mark() == Some(FocusMark::Underline) {
            style.underline(true);
        }
        style
    }
}
