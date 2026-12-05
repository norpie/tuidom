#[cfg(test)]
mod tests;

use tuidom::style::{Length, Style};
use tuidom_ui::{Callback, View, component, derived, node_ref, state, view};

use crate::button::{Button, ButtonProps, ButtonVariant};
use crate::popover::PopoverPlacement;
use crate::popup_list::{PopupList, PopupListProps, PopupRow, list_width};
use crate::theme::{Surface, use_shape};

/// One entry in a [`Menu`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MenuItem {
    /// The text shown for the item.
    pub label: String,
    /// A shortcut shown right-aligned after the label in `--muted-foreground`. It is only
    /// drawn; binding the key is up to the caller.
    pub hint: String,
    /// Draws the item muted, keeps the highlight off it, and makes it unchoosable.
    pub disabled: bool,
    /// Draws a line above the item. The line is not an entry, so it shifts no index.
    pub separated: bool,
    /// Draws `heading` in bold above the item, a blank line above it unless it opens the list.
    /// The heading is not an entry, so it shifts no index.
    pub heading: String,
}

impl MenuItem {
    /// An enabled item showing `label`, with no hint and no line above it.
    pub fn new(label: impl Into<String>) -> Self {
        MenuItem {
            label: label.into(),
            ..MenuItem::default()
        }
    }

    /// Shows `hint` after the label.
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = hint.into();
        self
    }

    /// Makes the item disabled.
    pub fn disabled(mut self) -> Self {
        self.disabled = true;
        self
    }

    /// Draws a line above the item.
    pub fn separated(mut self) -> Self {
        self.separated = true;
        self
    }

    /// Draws `heading` in bold above the item.
    pub fn heading(mut self, heading: impl Into<String>) -> Self {
        self.heading = heading.into();
        self
    }
}

/// A [`Button`] showing `label ▾`, which opens a list of `items` beside it, drawn over
/// everything else in `--popover`. The button and the list are as wide as the wider of the two,
/// and over a half-block button the list covers the bottom edge row, meeting the label.
/// Below is preferred; near the terminal edge the list may open above.
///
/// Pressing the button opens the list. While it is open it holds the keyboard: Up and Down, or
/// hovering, move a highlight in `--accent` over the enabled items, and Enter or Space, or a click on an item,
/// closes the list and calls `on_select` with the item's index in `items`. Escape or a press
/// anywhere outside closes it without selecting. Focus goes back to the button either way.
/// `variant` is the button's, [`Ghost`](ButtonVariant::Ghost) unless given; `disabled` keeps the
/// menu closed and mutes the button. `style` is merged over the button's own style. A `width`
/// in it narrower than the list leaves the button as wide as the list; a `min_width` replaces
/// that floor.
#[component]
pub fn Menu(
    label: String,
    items: Vec<MenuItem>,
    #[prop(default)] on_select: Callback<usize>,
    #[prop(default = ButtonVariant::Ghost)] variant: ButtonVariant,
    #[prop(default)] disabled: bool,
    #[prop(default)] style: Style,
) -> View {
    let shape = use_shape();
    let open = state(false);
    let trigger = node_ref();
    let on_select = state(on_select);
    // A half-block button's bottom row is half empty; the list covers it to meet the label.
    let lift = move || u16::from(shape.get().button == Surface::HalfBlock);
    let text = move || format!("{} ▾", label.get());
    // The button is at least as wide as its list, so the two line up.
    let button_style = derived(move || {
        let mut button = Style::new();
        button.min_width(Length::Cells(list_width(&rows(&items.get()), &shape.get())));
        button.merge(&style.get());
        button
    });

    view! {
        box {
            ref: trigger,
            Button {
                label: text(),
                variant: variant.get(),
                disabled: disabled.get(),
                style: button_style.get(),
                on_press: move |_| {
                    if !items.get().is_empty() {
                        open.set(true);
                    }
                },
            },
            if open.get() {
                PopupList {
                    rows: rows(&items.get()),
                    placement: trigger.node().map(PopoverPlacement::Below),
                    lift: lift(),
                    on_choose: move |index| {
                        open.set(false);
                        if let Some(on_select) = on_select.try_get() {
                            on_select.call(index);
                        }
                    },
                    on_close: move |_| open.set(false),
                }
            },
        }
    }
}

pub(crate) fn rows(items: &[MenuItem]) -> Vec<PopupRow> {
    items
        .iter()
        .map(|item| PopupRow {
            label: item.label.clone(),
            detail: if item.hint.is_empty() {
                String::new()
            } else {
                format!("  {}", item.hint)
            },
            muted_detail: true,
            disabled: item.disabled,
            separated: item.separated,
            heading: item.heading.clone(),
        })
        .collect()
}
