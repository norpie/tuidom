#[cfg(test)]
mod tests;

use tuidom::event::{KeyCode, KeyModifiers};
use tuidom::style::Style;
use tuidom_ui::{Children, Signal, View, component, derived, node_ref, state, view};
use unicode_width::UnicodeWidthStr;

use crate::field::{FieldLook, FieldText, field_column};
use crate::filtered_list::{FilteredList, FilteredListProps};
use crate::popover::{Popover, PopoverPlacement, PopoverProps};
use crate::popup_list::{PopupRow, muted, padded};
use crate::theme::use_shape;

/// The most matches the open list shows at once before it scrolls.
const MAX_ROWS: u16 = 8;

/// A field showing the selected option, which opens a list of `options` filtered by typing:
/// `selected` is the index into `options`, read and written, and `None` until something is
/// picked.
///
/// A click, or Enter, Space or Down while focused, opens the list below the field, flipping above
/// when that shows more. Typing a character into the closed field opens it with that character
/// already typed. The open list holds the keyboard: typing filters the options, best match first,
/// Up and Down or hovering move the highlight, and Enter or a click picks the highlighted option
/// and closes the list. Escape or a press outside closes it without changing the selection. Until
/// something is typed, the highlight starts on the selection. The list shows eight options at a
/// time and scrolls past that, and is at least as wide as the field.
///
/// The field is framed like a [`TextInput`](crate::TextInput) and is as wide as the widest option
/// or `placeholder`, which it shows in `--muted-foreground` while nothing is selected. `label`,
/// when set, is drawn in bold above the field, and a click on it focuses the field. `description`
/// and `error` are drawn below it as a [`TextInput`](crate::TextInput)'s are. `disabled` keeps it
/// closed and mutes it and its label.
///
/// `style` is merged over the field's frame.
#[component]
pub fn Combobox(
    options: Vec<String>,
    selected: Signal<Option<usize>>,
    #[prop(default)] label: String,
    #[prop(default)] description: String,
    #[prop(default)] error: String,
    #[prop(default)] placeholder: String,
    #[prop(default)] disabled: bool,
    #[prop(default)] style: Style,
) -> View {
    let shape = use_shape();
    let focused = state(false);
    let open = state(false);
    let typed = state(String::new());
    let trigger = node_ref();

    let look = derived(move || FieldLook {
        disabled: disabled.get(),
        focused: focused.get(),
        invalid: !error.with(String::is_empty),
        shape: shape.get(),
    });
    let frame = derived(move || {
        let mut frame = look.get().frame();
        frame.selectable(false);
        frame.merge(&style.get());
        frame
    });
    let widest = derived(move || {
        let widest = options.get().iter().map(|o| o.width()).max().unwrap_or(0);
        widest.max(placeholder.with(|p| p.width()))
    });
    let current = derived(move || {
        selected
            .get()
            .and_then(|i| options.with(|options| options.get(i).cloned()))
    });
    let shown = derived(move || {
        let text = current.get().unwrap_or_else(|| placeholder.get());
        padded(&text, widest.get())
    });
    let text_style = derived(move || match current.get() {
        Some(_) => look.get().text(),
        None => muted(),
    });
    let field_width = move || trigger.screen_rect().map_or(0, |rect| rect.width);

    let show = move |query: String| {
        if !options.with(Vec::is_empty) {
            typed.set(query);
            open.set(true);
        }
    };

    let field = Children::new(move || {
        view! {
            box {
                ref: trigger,
                focusable: true,
                disabled: disabled.get(),
                style: frame.get(),
                on_focus: move |_| focused.set(true),
                on_blur: move |_| focused.set(false),
                on_click: move |_| show(String::new()),
                on_key_press: move |ev| {
                    match ev.code {
                        KeyCode::Enter | KeyCode::Char(' ') | KeyCode::Down => show(String::new()),
                        KeyCode::Char(c)
                            if !ev.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                        {
                            show(c.to_string());
                        }
                        _ => return,
                    }
                    ev.prevent_default();
                    ev.stop_propagation();
                },
                text(shown.get()) { style: text_style.get() },
                text(" ▾") { style: muted() },
                if open.get() {
                    Popover {
                        placement: trigger.node().map(PopoverPlacement::Below).unwrap_or_default(),
                        on_dismiss: move |_| open.set(false),
                        FilteredList {
                            rows: rows(&options.get(), selected.get()),
                            initial_query: typed.get(),
                            initial: selected.get(),
                            max_rows: Some(MAX_ROWS),
                            min_width: field_width(),
                            on_choose: move |index| {
                                selected.set(Some(index));
                                open.set(false);
                            },
                        },
                    }
                },
            }
        }
    });
    field_column(
        FieldText {
            label,
            description,
            error,
        },
        disabled,
        trigger,
        Style::new(),
        field,
    )
}

/// The options as list rows, with a check beside the selected one.
fn rows(options: &[String], selected: Option<usize>) -> Vec<PopupRow> {
    options
        .iter()
        .enumerate()
        .map(|(i, option)| PopupRow {
            label: option.clone(),
            detail: if Some(i) == selected { " ✓" } else { "  " }.to_string(),
            ..PopupRow::default()
        })
        .collect()
}
