#[cfg(test)]
mod tests;

use tuidom::event::KeyCode;
use tuidom::style::{Color, EdgeInsets, FlexDirection, Style};
use tuidom_ui::{NodeRef, Signal, View, component, derived, state, view};

use crate::autofocus::focus_on_mount;
use crate::inherit::inherited;
use crate::theme::{FocusMark, use_shape};

/// Page numbers for `pages` pages, `‹ 1 … 4 5 6 … 20 ›`, with `page` the index of the current
/// one, read and written. The numbers shown are 1-based; `page` counts from 0.
///
/// The first page, the last, and the pages either side of the current one are shown, with `…`
/// for any run of more than one page left out between them. The current page is filled with
/// `--primary`. A click on a number or an arrow moves there. The control is one tab stop, and
/// while it is focused the theme's focus mark is drawn on the current page; Left and Right move
/// a page, falling through to spatial navigation at the first and last, and Home and End move to
/// either end. `page` past the end is shown as the last page.
///
/// `disabled` blocks focus and paging, mutes every number, fills the current one with `--border`
/// and draws both arrows as ones that cannot move.
///
/// `focus_ref` is bound to the row, for the app to focus or read. `autofocus` focuses it once it
/// is mounted, unless disabled or without pages then.
///
/// `style` is merged over the row's own style.
#[component]
pub fn Pagination(
    pages: usize,
    page: Signal<usize>,
    #[prop(default)] disabled: bool,
    #[prop(default)] focus_ref: NodeRef,
    #[prop(default)] autofocus: bool,
    #[prop(default)] style: Style,
) -> View {
    focus_on_mount(focus_ref, autofocus, Some(disabled));
    let shape = use_shape();
    let focused = state(false);
    let last = move || pages.get().saturating_sub(1);
    let current = move || page.get().min(last());
    let slots = derived(move || slots(current(), pages.get()));
    let row = derived(move || {
        let mut row = Style::new();
        row.flex_direction(FlexDirection::Row);
        row.selectable(false);
        row.merge(&style.get());
        row
    });
    let number = move |index: usize| {
        let mut style = padded();
        if index != current() {
            style.color(Color::var("--muted-foreground"));
            return style;
        }
        if disabled.get() {
            style.background(Color::var("--border"));
            style.color(Color::var("--muted-foreground"));
            return style;
        }
        let mark = focused.get().then_some(shape.get().focus);
        let (fill, text) = match mark {
            Some(FocusMark::Ring | FocusMark::Bar) => ("--ring", "--background"),
            Some(FocusMark::Reverse) => ("--foreground", "--background"),
            _ => ("--primary", "--primary-foreground"),
        };
        style.background(Color::var(fill));
        style.color(Color::var(text));
        if mark == Some(FocusMark::Underline) {
            style.underline(true);
        }
        style
    };
    let arrow = move |enabled: bool| {
        let mut style = padded();
        style.color(Color::var(if enabled && !disabled.get() {
            "--foreground"
        } else {
            "--border"
        }));
        style
    };
    let go = move |index: usize| {
        if pages.get() > 0 {
            page.set(index.min(last()));
        }
    };

    view! {
        box {
            ref: focus_ref,
            focusable: pages.get() > 0,
            disabled: disabled.get(),
            style: row.get(),
            on_focus: move |_| focused.set(true),
            on_blur: move |_| focused.set(false),
            on_key_press: move |ev| {
                if pages.get() == 0 {
                    return;
                }
                let at = current();
                let next = match ev.code {
                    KeyCode::Left if at > 0 => at - 1,
                    KeyCode::Right if at < last() => at + 1,
                    KeyCode::Home => 0,
                    KeyCode::End => last(),
                    _ => return,
                };
                ev.prevent_default();
                ev.stop_propagation();
                go(next);
            },
            box {
                style: arrow(current() > 0),
                on_click: move || go(current().saturating_sub(1)),
                text("‹") { style: inherited() },
            },
            each i, slot in slots.get() key = (i, slot) {
                match slot {
                    Slot::Page(index) => box {
                        style: number(index),
                        on_click: move || go(index),
                        text((index + 1).to_string()) { style: inherited() },
                    },
                    Slot::Gap => box {
                        style: arrow(false),
                        text("…") { style: inherited() },
                    },
                }
            },
            box {
                style: arrow(current() < last()),
                on_click: move || go(current() + 1),
                text("›") { style: inherited() },
            },
        }
    }
}

/// One place in the row of numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Slot {
    /// A page, by index.
    Page(usize),
    /// Pages left out.
    Gap,
}

/// The first and last of `pages`, and those either side of `current`, with a gap for any run of
/// more than one page between them; a run of one is shown, since `…` would take as much room.
fn slots(current: usize, pages: usize) -> Vec<Slot> {
    let Some(last) = pages.checked_sub(1) else {
        return Vec::new();
    };
    let mut shown = vec![0, current.saturating_sub(1), current, current + 1, last];
    shown.retain(|&index| index <= last);
    shown.sort_unstable();
    shown.dedup();
    let mut slots = Vec::new();
    for (n, &index) in shown.iter().enumerate() {
        if let Some(&before) = n.checked_sub(1).and_then(|n| shown.get(n)) {
            match index - before {
                2 => slots.push(Slot::Page(before + 1)),
                gap if gap > 2 => slots.push(Slot::Gap),
                _ => {}
            }
        }
        slots.push(Slot::Page(index));
    }
    slots
}

fn padded() -> Style {
    let mut style = Style::new();
    style.padding(EdgeInsets::symmetric(1, 0));
    style
}
