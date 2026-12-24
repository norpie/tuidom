#[cfg(test)]
mod tests;

use tuidom::event::KeyCode;
use tuidom::style::{Color, FlexDirection, Style};
use tuidom_ui::{Callback, View, component, derived, node_ref, state, view};

use crate::inherit::inherited;
use crate::roving::focus_item;
use crate::theme::{FocusMark, use_shape};

/// The path to where the user is, `home › src › view`, with every part before the last a link:
/// a click on one, or Enter or Space while it is focused, calls `on_select` with its index.
///
/// The links are one tab stop, on the last of them, which is the place one level up. Each takes
/// focus on its own, so hovering one focuses it and the theme's focus mark is drawn on it. Left
/// and Right move focus along the links, falling through to spatial navigation at either end.
/// The links are drawn in `--muted-foreground` and the last part, where the user is, in
/// `--foreground`, with the separators in `--faint-foreground`.
///
/// `style` is merged over the row's own style.
#[component]
pub fn Breadcrumbs(
    items: Vec<String>,
    #[prop(default)] on_select: Callback<usize>,
    #[prop(default)] style: Style,
) -> View {
    let shape = use_shape();
    let focused = state(None::<usize>);
    let trail = node_ref();
    let on_select = state(on_select);
    let links = move || items.with(Vec::len).saturating_sub(1);
    let select = move |index: usize| {
        if let Some(on_select) = on_select.try_get() {
            on_select.call(index);
        }
    };
    let row = derived(move || {
        let mut row = Style::new();
        row.flex_direction(FlexDirection::Row);
        row.selectable(false);
        row.merge(&style.get());
        row
    });
    let part = move |index: usize| {
        let mut style = Style::new();
        if index == links() {
            style.color(Color::var("--foreground"));
            return style;
        }
        let mark = (focused.get() == Some(index)).then_some(shape.get().focus);
        style.color(Color::var(match mark {
            Some(FocusMark::Ring | FocusMark::Bar) => "--ring",
            Some(FocusMark::Reverse) => "--background",
            _ => "--muted-foreground",
        }));
        match mark {
            Some(FocusMark::Reverse) => style.background(Color::var("--foreground")),
            Some(FocusMark::Underline) => style.underline(true),
            _ => {}
        }
        style
    };

    view! {
        box {
            ref: trail,
            style: row.get(),
            on_key_press: move |ev| {
                let Some(current) = focused.get() else {
                    return;
                };
                let next = match ev.code {
                    KeyCode::Left if current > 0 => current - 1,
                    KeyCode::Right if current + 1 < links() => current + 1,
                    KeyCode::Enter | KeyCode::Char(' ') => {
                        select(current);
                        current
                    }
                    _ => return,
                };
                ev.prevent_default();
                ev.stop_propagation();
                focus_item(trail, next);
            },
            each i, name in items.get() key = (i, name.clone()) {
                if i > 0 {
                    text(" › ") { style: separator() }
                },
                box {
                    "item": i,
                    focusable: i < links(),
                    tab_stop: i + 1 == links(),
                    style: part(i),
                    on_focus: move |_| focused.set(Some(i)),
                    on_blur: move |_| focused.set(None),
                    on_click: move || {
                        if i < links() {
                            select(i);
                        }
                    },
                    text(name.clone()) { style: inherited() },
                }
            },
        }
    }
}

fn separator() -> Style {
    let mut style = Style::new();
    style.color(Color::var("--faint-foreground"));
    style
}
