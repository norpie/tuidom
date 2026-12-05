#[cfg(test)]
mod tests;

use tuidom::style::{FlexDirection, Length, Style};
use tuidom_ui::{Callback, Signal, View, component, derived, node_ref, state, view};

use crate::filtered_list::{FilteredList, FilteredListProps};
use crate::menu::{MenuItem, rows};
use crate::modal::{Modal, ModalProps};

/// The rows of commands the palette shows at once before it scrolls.
const VISIBLE_ROWS: u16 = 10;

/// A [`Modal`] listing `commands`, filtered by typing, while `open` is true.
///
/// Opening it focuses an empty filter input. Typing filters the commands, best match first, and
/// hints are drawn right-aligned and muted as in a [`Menu`](crate::Menu). Up and Down or hovering
/// move the highlight, and Enter or a click on an enabled command closes the palette and calls
/// `on_select` with the command's index in `commands`. Escape or a press outside closes it without
/// one. Focus goes back to where it was either way. `placeholder` shows while the query is empty.
///
/// A command with a [`heading`](MenuItem::heading) starts a group, shown while the query is
/// empty, and an `esc` hint sits at the end of the input row.
///
/// The palette keeps its size as matches narrow, so its input stays put: 60 columns, and room for
/// ten commands, scrolling past that. `style` is merged over the box holding the input and list,
/// and can size it differently.
#[component]
pub fn CommandPalette(
    open: Signal<bool>,
    commands: Vec<MenuItem>,
    #[prop(default)] on_select: Callback<usize>,
    #[prop(default)] placeholder: String,
    #[prop(default)] style: Style,
) -> View {
    let on_select = state(on_select);
    let content = node_ref();
    let width = state(0u16);
    let frame = derived(move || {
        let mut frame = content_style();
        frame.merge(&style.get());
        frame
    });

    view! {
        Modal {
            open: open,
            box {
                ref: content,
                style: frame.get(),
                on_size_change: move || width.set(content.screen_rect().map_or(0, |rect| rect.width)),
                FilteredList {
                    rows: rows(&commands.get()),
                    placeholder: placeholder.get(),
                    hint: "esc".to_string(),
                    max_rows: Some(VISIBLE_ROWS),
                    min_width: width.get(),
                    framed: false,
                    on_choose: move |index| {
                        open.set(false);
                        if let Some(on_select) = on_select.try_get() {
                            on_select.call(index);
                        }
                    },
                },
            },
        }
    }
}

/// Wide enough for most commands, and tall enough for the input, the blank row under it, and the
/// visible rows.
fn content_style() -> Style {
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.width(Length::Cells(60));
    style.height(Length::Cells(VISIBLE_ROWS + 2));
    style
}
