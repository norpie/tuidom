#[cfg(test)]
mod tests;

use tuidom::spans::{Span, SpanStyle};
use tuidom::style::{Color, Style};
use tuidom_ui::{View, component, dyn_spans};

use crate::label::LabelTone;

/// One entry of a [`FactLine`]: its text and the tone it is drawn in.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Fact {
    /// The text shown.
    pub text: String,
    /// The tone the text is drawn in.
    pub tone: LabelTone,
    /// Further pieces drawn after `text`, each in its own tone.
    pub parts: Vec<(String, LabelTone)>,
}

impl Fact {
    /// A fact in [`LabelTone::Muted`], which most are.
    pub fn new(text: impl Into<String>) -> Self {
        Fact {
            text: text.into(),
            tone: LabelTone::Muted,
            parts: Vec::new(),
        }
    }

    /// Draw the fact in `tone`.
    pub fn tone(mut self, tone: LabelTone) -> Self {
        self.tone = tone;
        self
    }

    /// Draw `text` in `tone` after the fact's text and its earlier parts.
    pub fn part(mut self, text: impl Into<String>, tone: LabelTone) -> Self {
        self.parts.push((text.into(), tone));
        self
    }

    fn is_empty(&self) -> bool {
        self.text.is_empty() && self.parts.iter().all(|(text, _)| text.is_empty())
    }
}

/// A row of facts separated by a faint `·`, such as `Build · Big Pickle · 2.3s`.
///
/// It is one text node, so it adds no flex level and can go anywhere a label can, such as a
/// [`TextArea`](crate::TextArea) footer. Facts with no text, parts included, are left out, with their
/// separator. `style` is merged over the node's own.
#[component]
pub fn FactLine(facts: Vec<Fact>, #[prop(default)] style: Style) -> View {
    dyn_spans(move || {
        let mut out = Vec::new();
        for fact in facts.get().iter().filter(|fact| !fact.is_empty()) {
            if !out.is_empty() {
                out.push(Span::new(
                    " \u{b7} ",
                    SpanStyle::default().color(Color::var(LabelTone::Faint.variable())),
                ));
            }
            let pieces = std::iter::once((&fact.text, fact.tone))
                .chain(fact.parts.iter().map(|(text, tone)| (text, *tone)));
            for (text, tone) in pieces.filter(|(text, _)| !text.is_empty()) {
                out.push(Span::new(
                    text.clone(),
                    SpanStyle::default().color(Color::var(tone.variable())),
                ));
            }
        }
        out
    })
    .dyn_style(move || style.get())
    .into()
}
