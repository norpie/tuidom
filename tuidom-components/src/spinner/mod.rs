#[cfg(test)]
mod tests;

use std::time::Duration;

use tuidom::style::{Color, Style};
use tuidom_ui::{View, component, view};

use crate::inherit::inherited;
use crate::label::LabelTone;

const FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
const INTERVAL: Duration = Duration::from_millis(80);

/// A braille spinner in `tone`'s color, `--primary` unless given, followed by `label` when there
/// is one.
///
/// It turns on the engine clock, repainting at its own 80ms pace only while it is mounted.
/// `style` styles the row holding it, and the label takes its color and text attributes.
#[component]
pub fn Spinner(
    #[prop(default)] label: String,
    #[prop(default = LabelTone::Accent)] tone: LabelTone,
    #[prop(default)] style: Style,
) -> View {
    view! {
        box {
            style: style.get(),
            frames(FRAMES, INTERVAL) { style: toned(tone.get()) },
            if !label.get().is_empty() {
                text(" "),
                text(label.get()) { style: inherited() },
            },
        }
    }
}

fn toned(tone: LabelTone) -> Style {
    let mut style = Style::new();
    style.color(Color::var(tone.variable()));
    style
}
