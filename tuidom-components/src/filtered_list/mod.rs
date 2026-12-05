#[cfg(test)]
mod tests;

use tuidom::event::{KeyCode, KeyModifiers};
use tuidom::style::{Color, FlexDirection, Length, Position, Style};
use tuidom_ui::{Callback, View, component, derived, effect, node_ref, state, untracked, view};

use crate::fuzzy::rank;
use crate::popup_list::{
    ListBody, ListBodyProps, PopupRow, blank_line, first_enabled, list_width, muted, row_style,
    separator, step_highlight,
};
use crate::theme::use_shape;

/// A filter input above the `rows` its query matches, best match first, in a [`ListBody`].
///
/// The query starts as `initial_query`, and `placeholder` shows while it is empty. Each change
/// to it moves the highlight to the first enabled match, or while it is empty to `initial`, an
/// index into `rows`, when that row is enabled. Up and Down in the input move the
/// highlight while the input keeps focus, and Enter picks the highlighted match; a pick calls
/// `on_choose` with the row's index in `rows`. A row hovered into focus keeps the rows' own keys,
/// but a character, Space or Backspace there edits the query and gives the input focus back.
/// Separators show only while the query is empty, and "No matches" when nothing matches. The list
/// is at least `min_width` columns wide and as wide as its widest row, matched or not. `framed`
/// is passed on to the list.
///
/// `hint` is drawn after the input in `--muted-foreground`, ending where the rows' details end.
/// Under `framed: false` a blank row, not a line, separates the input from the rows; a caller
/// fixing the list's height leaves a row for it.
#[component]
pub(crate) fn FilteredList(
    rows: Vec<PopupRow>,
    #[prop(default)] initial_query: String,
    #[prop(default)] placeholder: String,
    #[prop(default)] hint: String,
    initial: Option<usize>,
    max_rows: Option<u16>,
    #[prop(default)] min_width: u16,
    #[prop(default = true)] framed: bool,
    on_choose: Callback<usize>,
) -> View {
    let shape = use_shape();
    let on_choose = state(on_choose);
    let query = state(untracked(|| initial_query.get()));
    let input = node_ref();

    let order = derived(move || {
        let rows = rows.get();
        rank(&query.get(), rows.iter().map(|row| row.label.as_str()))
    });
    let shown = derived(move || {
        let rows = rows.get();
        let filtering = !query.with(String::is_empty);
        order
            .get()
            .into_iter()
            .map(|i| PopupRow {
                separated: rows[i].separated && !filtering,
                heading: if filtering {
                    String::new()
                } else {
                    rows[i].heading.clone()
                },
                ..rows[i].clone()
            })
            .collect::<Vec<_>>()
    });
    let highlight = state(None);
    effect(move || {
        let start = initial
            .get()
            .filter(|_| query.with(String::is_empty))
            .and_then(|initial| order.with(|order| order.iter().position(|&i| i == initial)));
        highlight.set(first_enabled(&shown.get(), start.unwrap_or(0)));
    });
    let width = derived(move || min_width.get().max(list_width(&rows.get(), &shape.get())));

    let choose = move |index: usize| {
        let original = order.with(|order| order.get(index).copied());
        if let (Some(original), Some(callback)) = (original, on_choose.try_get()) {
            callback.call(original);
        }
    };
    let refocus = move || {
        input.focus();
        input.set_cursor(query.with(String::len));
    };

    view! {
        box {
            on_key_press: move |ev| {
                if Some(ev.target()) == input.node()
                    || ev.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
                {
                    return;
                }
                match ev.code {
                    KeyCode::Char(c) => query.update(|query| query.push(c)),
                    KeyCode::Backspace => query.update(|query| {
                        query.pop();
                    }),
                    _ => return,
                }
                ev.prevent_default();
                ev.stop_propagation();
                refocus();
            },
            ListBody {
                rows: shown.get(),
                highlight: highlight,
                min_width: width.get(),
                max_rows: max_rows.get(),
                filtered: true,
                framed: framed.get(),
                empty: "No matches".to_string(),
                on_choose: Callback::new(choose),
                header: view! {
                    box {
                        style: column(),
                        box {
                            style: row_style(false, &shape.get()),
                            box {
                                style: line(),
                                if query.with(String::is_empty) {
                                    text(placeholder.get()) { style: muted() }
                                },
                                input {
                                    ref: input,
                                    bind_value: query,
                                    style: input_style(),
                                    on_key_press: move |ev| {
                                        match ev.code {
                                            KeyCode::Up | KeyCode::Down => {
                                                step_highlight(&shown.get(), highlight, ev.code == KeyCode::Down);
                                            }
                                            KeyCode::Enter => {
                                                let enabled = |i: &usize| {
                                                    shown.with(|rows| rows.get(*i).is_some_and(|row| !row.disabled))
                                                };
                                                if let Some(index) = highlight.get().filter(enabled) {
                                                    choose(index);
                                                }
                                            }
                                            _ => return,
                                        }
                                        ev.prevent_default();
                                        ev.stop_propagation();
                                    },
                                },
                            },
                            if !hint.with(String::is_empty) {
                                text(hint.get()) { style: hint_style() }
                            },
                        },
                        if framed.get() {
                            box { style: separator(&shape.get()) }
                        } else {
                            box { style: blank_line() }
                        },
                    }
                },
            },
        }
    }
}

fn hint_style() -> Style {
    let mut style = muted();
    style.flex_shrink(0.0);
    style
}

fn column() -> Style {
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style
}

/// The one-row strip holding the placeholder and, laid over it, the input.
fn line() -> Style {
    let mut style = Style::new();
    style.flex_grow(1.0);
    style.height(Length::Cells(1));
    style
}

/// Out of flow, so a long query scrolls instead of widening the list, and an empty one paints
/// nothing over the placeholder beneath it.
fn input_style() -> Style {
    let mut style = Style::new();
    style.position(Position::Absolute { x: 0, y: 0 });
    style.width(Length::Percent(100.0));
    style.height(Length::Cells(1));
    style.color(Color::var("--popover-foreground"));
    style
}
