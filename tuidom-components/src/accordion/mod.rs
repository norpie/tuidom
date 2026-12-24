#[cfg(test)]
mod tests;

use std::collections::HashSet;

use tuidom::event::KeyCode;
use tuidom::style::{Color, EdgeInsets, FlexDirection, Style};
use tuidom_ui::{Callback, Signal, View, component, derived, fragment, node_ref, state, view};

use crate::inherit::inherited;
use crate::roving::focus_item;
use crate::theme::{FocusMark, use_shape};

/// A column of `sections`, each a title that opens or closes the content under it: `open` holds
/// the indices of the open sections, read and written, and `content` builds section `i`'s content
/// when it opens.
///
/// A section's content is mounted only while it is open, so closing one drops whatever state its
/// nodes held, as switching away from a tab does; keep anything that must survive in signals
/// outside it. Given `single`, opening a section closes the others.
///
/// Each title is drawn `▸ Title`, or `▾ Title` while open. The titles are one tab stop, on the one
/// focused last, and each takes focus on its own, so hovering one focuses it and the theme's focus
/// mark is drawn on it. Up and Down move between titles, falling through to spatial navigation at
/// the first and last, and Enter, Space or a click opens or closes a section.
///
/// `style` is merged over the column's own style.
#[component]
pub fn Accordion(
    sections: Vec<String>,
    open: Signal<HashSet<usize>>,
    content: Callback<usize, View>,
    #[prop(default)] single: bool,
    #[prop(default)] style: Style,
) -> View {
    let shape = use_shape();
    let focused = state(None::<usize>);
    let stop = state(0_usize);
    let column_ref = node_ref();
    let content = state(content);
    let column = derived(move || {
        let mut column = Style::new();
        column.flex_direction(FlexDirection::Column);
        column.merge(&style.get());
        column
    });
    let toggle = move |index: usize| {
        let single = single.get();
        open.update(|open| {
            if !open.remove(&index) {
                if single {
                    open.clear();
                }
                open.insert(index);
            }
        });
    };
    let title = move |index: usize| {
        let mut style = Style::new();
        style.selectable(false);
        let mark = (focused.get() == Some(index)).then_some(shape.get().focus);
        match mark {
            Some(FocusMark::Reverse) => {
                style.background(Color::var("--foreground"));
                style.color(Color::var("--background"));
            }
            Some(FocusMark::Ring | FocusMark::Bar) => style.color(Color::var("--ring")),
            Some(FocusMark::Underline) => style.underline(true),
            None => {}
        }
        style
    };
    let section = move |index: usize| {
        content
            .try_get()
            .map_or_else(|| fragment([]), |content| content.call(index))
    };

    view! {
        box {
            ref: column_ref,
            style: column.get(),
            on_key_press: move |ev| {
                let Some(current) = focused.get() else {
                    return;
                };
                let last = sections.with(Vec::len).saturating_sub(1);
                match ev.code {
                    KeyCode::Up if current > 0 => focus_item(column_ref, current - 1),
                    KeyCode::Down if current < last => focus_item(column_ref, current + 1),
                    KeyCode::Enter | KeyCode::Char(' ') => toggle(current),
                    _ => return,
                }
                ev.prevent_default();
                ev.stop_propagation();
            },
            each i, name in sections.get() key = (i, name.clone()) {
                box {
                    "item": i,
                    focusable: true,
                    tab_stop: stop.get() == i,
                    style: title(i),
                    on_focus: move |_| {
                        focused.set(Some(i));
                        stop.set(i);
                    },
                    on_blur: move |_| focused.set(None),
                    on_click: move || toggle(i),
                    text(if open.with(|open| open.contains(&i)) { "▾ " } else { "▸ " }) {
                        style: marker()
                    },
                    text(name.clone()) { style: bold() },
                },
                if open.with(|open| open.contains(&i)) {
                    box {
                        style: body(),
                        { section(i) }
                    }
                }
            },
        }
    }
}

fn marker() -> Style {
    let mut style = Style::new();
    style.color(Color::var("--muted-foreground"));
    style
}

fn bold() -> Style {
    let mut style = inherited();
    style.bold(true);
    style
}

fn body() -> Style {
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.padding(EdgeInsets::new(0, 0, 1, 2));
    style
}
