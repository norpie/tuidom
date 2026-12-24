#[cfg(test)]
mod tests;

use tuidom::style::{Color, Style};
use tuidom_ui::{View, component, derived, view};

/// The color of a [`Label`]'s text, or of a [`Table`](crate::Table) or [`Tree`](crate::Tree) row's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum LabelTone {
    /// Ordinary text, in `--foreground`.
    #[default]
    Default,
    /// Hints and secondary text, in `--muted-foreground`.
    Muted,
    /// Separators and what only separates, in `--faint-foreground`; nothing that has to be read.
    Faint,
    /// One or two words a screen, such as a status line's first fact, in `--primary`.
    Accent,
    /// Something that went well, in `--success`.
    Success,
    /// Something that needs attention, in `--warning`.
    Warning,
    /// Something that failed or destroys, in `--destructive`.
    Destructive,
}

impl LabelTone {
    pub(crate) fn variable(self) -> &'static str {
        match self {
            LabelTone::Default => "--foreground",
            LabelTone::Muted => "--muted-foreground",
            LabelTone::Faint => "--faint-foreground",
            LabelTone::Accent => "--primary",
            LabelTone::Success => "--success",
            LabelTone::Warning => "--warning",
            LabelTone::Destructive => "--destructive",
        }
    }
}

/// A line of themed text.
///
/// It is a single text node with no box around it, so it adds no flex level. `style` is merged
/// over the tone's color, and is how a label is made bold, italic, or underlined.
#[component]
pub fn Label(
    text: String,
    #[prop(default)] tone: LabelTone,
    #[prop(default)] style: Style,
) -> View {
    let styled = derived(move || {
        let mut styled = Style::new();
        styled.color(Color::var(tone.get().variable()));
        styled.merge(&style.get());
        styled
    });
    view! { text(text.get()) { style: styled.get() } }
}
