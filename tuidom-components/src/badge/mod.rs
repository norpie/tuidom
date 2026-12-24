#[cfg(test)]
mod tests;

use tuidom::style::{Color, EdgeInsets, Style};
use tuidom_ui::{View, component, derived, view};

use crate::inherit::inherited;
use crate::tone::Tone;

/// A short label on a fill of its `tone`'s color, such as a count beside a heading or a state
/// in a table row.
///
/// The text is drawn in whichever of black or white reads better on the fill, with a cell of
/// padding on each side. It takes no focus and no clicks. `style` is merged over its own.
#[component]
pub fn Badge(text: String, #[prop(default)] tone: Tone, #[prop(default)] style: Style) -> View {
    let frame = derived(move || {
        let mut frame = Style::new();
        frame.padding(EdgeInsets::symmetric(1, 0));
        frame.flex_shrink(0.0);
        frame.background(tone.get().color());
        frame.color(Color::current_bg().contrast());
        frame.selectable(false);
        frame.merge(&style.get());
        frame
    });
    view! {
        box {
            style: frame.get(),
            text(text.get()) { style: inherited() },
        }
    }
}
