#[cfg(test)]
mod tests;

use tuidom::style::{Color, FlexDirection, FlexGap, FlexWrap, JustifyContent, Length, Style};
use tuidom_ui::{Signal, View, component, derived, view};
use unicode_width::UnicodeWidthStr;

use crate::modal::Modal;
use crate::scrollable::Scrollable;

/// A titled group of the keys a [`KeyHelp`] lists.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct KeyGroup {
    title: String,
    keys: Vec<(String, String)>,
}

impl KeyGroup {
    /// A group under `title` with no keys yet.
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            keys: Vec::new(),
        }
    }

    /// Adds a line for `key` and what it does, after the ones already there.
    pub fn key(mut self, key: impl Into<String>, label: impl Into<String>) -> Self {
        self.keys.push((key.into(), label.into()));
        self
    }
}

/// A [`Modal`] listing an app's keys while `open` is true: each of `groups` is a title over
/// lines of a key and its description, keys right-aligned in a column of their own, as a
/// [`KeyHint`](crate::KeyHint) draws them in bold `--foreground`.
///
/// The groups flow into as many columns as fit the screen, and the list scrolls when they
/// still do not fit. Escape or a press outside closes it. Binding a key that opens it, `?` say,
/// is up to the app.
///
/// `style` is merged over the modal panel's style.
#[component]
pub fn KeyHelp(
    open: Signal<bool>,
    groups: Vec<KeyGroup>,
    #[prop(default = "Keys".to_string())] title: String,
    #[prop(default)] style: Style,
) -> View {
    let panel = derived(move || {
        let mut panel = Style::new();
        panel.min_height(Length::Cells(0));
        panel.merge(&style.get());
        panel
    });
    view! {
        Modal {
            open: open,
            title: title.get(),
            style: panel.get(),
            Scrollable {
                style: list(),
                each i, group in groups.get() key = (i, group.clone()) {
                    { column(group.clone()) }
                },
            },
        }
    }
}

fn column(KeyGroup { title, keys }: KeyGroup) -> View {
    let width = keys
        .iter()
        .map(|(key, _)| UnicodeWidthStr::width(key.as_str()))
        .max()
        .unwrap_or(0);
    let width = u16::try_from(width).unwrap_or(u16::MAX);
    view! {
        box {
            style: group(),
            text(title.clone()) { style: bold() },
            each i, line in keys.clone() key = (i, line.clone()) {
                box {
                    box {
                        style: key_cell(width),
                        text(line.0.clone()) { style: key_style() },
                    },
                    text(format!("  {}", line.1)) { style: description() },
                }
            },
        }
    }
}

fn list() -> Style {
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Row);
    style.flex_wrap(FlexWrap::Wrap);
    style.gap(FlexGap::new(1, 4));
    style.min_height(Length::Cells(0));
    style
}

fn group() -> Style {
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.flex_shrink(0.0);
    style
}

fn key_cell(width: u16) -> Style {
    let mut style = Style::new();
    style.width(Length::Cells(width));
    style.flex_shrink(0.0);
    style.justify_content(JustifyContent::FlexEnd);
    style
}

fn bold() -> Style {
    let mut style = Style::new();
    style.bold(true);
    style
}

fn key_style() -> Style {
    let mut style = Style::new();
    style.color(Color::var("--foreground"));
    style.bold(true);
    style
}

fn description() -> Style {
    let mut style = Style::new();
    style.color(Color::var("--muted-foreground"));
    style
}
