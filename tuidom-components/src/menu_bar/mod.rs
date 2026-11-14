#[cfg(test)]
mod tests;

use tuidom::event::KeyCode;
use tuidom::style::{AlignItems, Color, EdgeInsets, Length, Style};
use tuidom_ui::{Callback, View, component, derived, fragment, node_ref, state, view};
use unicode_width::UnicodeWidthStr;

use crate::menu::{MenuItem, rows};
use crate::popup_list::{Close, PopupList, PopupListProps, Sideways, list_width};
use crate::roving::{ITEM, focus_item, item_node};
use crate::theme::{Density, FocusMark, Shape, use_shape};

/// One menu in a [`MenuBar`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MenuBarMenu {
    /// The text shown on the menu's trigger.
    pub label: String,
    /// The entries its list shows.
    pub items: Vec<MenuItem>,
    /// Mutes the trigger and keeps it from taking focus or opening.
    pub disabled: bool,
}

impl MenuBarMenu {
    /// An enabled menu showing `label` and opening `items`.
    pub fn new(label: impl Into<String>, items: Vec<MenuItem>) -> Self {
        MenuBarMenu {
            label: label.into(),
            items,
            disabled: false,
        }
    }

    /// Makes the menu disabled.
    pub fn disabled(mut self) -> Self {
        self.disabled = true;
        self
    }
}

/// A row of `menus`, each a trigger that opens its items in a list below it, drawn over
/// everything else in `--popover`. Each trigger is at least as wide as its list, so the list lines
/// up with it and never covers the next trigger.
///
/// The row is a single tab stop, on the trigger focused last. Left and Right move between
/// triggers, falling through to spatial navigation at the first and last. Down, Enter or Space,
/// or a click, opens the focused menu. While a menu is open, Left and Right close it and open the
/// next one, wrapping at the ends, and hovering or pressing another trigger opens its menu
/// instead. The list otherwise works as a [`Menu`](crate::Menu)'s does.
/// Choosing an item calls `on_select` with the menu's index in `menus` and the item's in its
/// items. Closing the list, by choosing, Escape, or a press outside, focuses its trigger.
///
/// A disabled menu is muted and skipped, and a menu with no items never opens. `style` is merged
/// over the row's own style.
#[component]
pub fn MenuBar(
    menus: Vec<MenuBarMenu>,
    #[prop(default)] on_select: Callback<(usize, usize)>,
    #[prop(default)] style: Style,
) -> View {
    let shape = use_shape();
    let open = state(None::<usize>);
    let focused = state(None::<usize>);
    let last_focused = state(0usize);
    let row = node_ref();
    let on_select = state(on_select);

    let focusable = move |i: usize| menus.get().get(i).is_some_and(|menu| !menu.disabled);
    let openable = move |i: usize| {
        menus
            .get()
            .get(i)
            .is_some_and(|menu| !menu.disabled && !menu.items.is_empty())
    };
    let show = move |i: usize| {
        if openable(i) {
            open.set(Some(i));
        }
    };
    let close = move |i: usize| {
        open.set(None);
        focus_item(row, i);
    };
    let neighbour = move |from: usize, side: Sideways| {
        let count = menus.get().len();
        (1..count)
            .map(|step| match side {
                Sideways::Left => (from + count - step) % count,
                Sideways::Right => (from + step) % count,
            })
            .find(|&i| openable(i))
    };
    // The menu whose trigger is under the pointer: the hit, or the ancestor of it, that is a
    // child of the row.
    let trigger_at = move |x: i32, y: i32| {
        let (doc, row) = (row.document()?, row.node()?);
        let mut node = doc.node_at(x, y)?;
        loop {
            let parent = doc.get_parent(node)?;
            if parent == row {
                return doc
                    .get_attr(node, ITEM)
                    .ok()
                    .flatten()?
                    .parse::<usize>()
                    .ok();
            }
            node = parent;
        }
    };
    let tab_stop = derived(move || {
        let stop = last_focused.get();
        if focusable(stop) {
            Some(stop)
        } else {
            (0..menus.get().len()).find(|&i| focusable(i))
        }
    });
    let frame = derived(move || {
        let mut frame = Style::new();
        frame.selectable(false);
        // A taller row would otherwise stretch the triggers, and the list anchors to a trigger's
        // bottom edge.
        frame.align_items(AlignItems::FlexStart);
        frame.merge(&style.get());
        frame
    });
    let trigger = move |i: usize, disabled: bool| {
        let menu = menus.get().get(i).cloned().unwrap_or_default();
        TriggerLook {
            open: open.get() == Some(i),
            focused: focused.get() == Some(i),
            disabled,
            label_width: u16::try_from(menu.label.width()).unwrap_or(u16::MAX),
            list_width: list_width(&rows(&menu.items), &shape.get()),
            shape: shape.get(),
        }
    };

    view! {
        box {
            ref: row,
            style: frame.get(),
            on_key_press: move |ev| {
                let Some(current) = focused.get() else {
                    return;
                };
                let count = menus.get().len();
                let target = match ev.code {
                    KeyCode::Left => (0..current).rev().find(|&i| focusable(i)),
                    KeyCode::Right => (current + 1..count).find(|&i| focusable(i)),
                    KeyCode::Down | KeyCode::Enter | KeyCode::Char(' ') => {
                        show(current);
                        Some(current)
                    }
                    _ => return,
                };
                let Some(target) = target else {
                    return;
                };
                ev.prevent_default();
                ev.stop_propagation();
                if target != current {
                    focus_item(row, target);
                }
            },
            each i, menu in menus.get() key = (i, menu.label.clone(), menu.disabled) {
                box {
                    item: i,
                    focusable: !menu.disabled,
                    tab_stop: tab_stop.get() == Some(i),
                    style: trigger(i, menu.disabled).frame(),
                    on_focus: move |_| {
                        focused.set(Some(i));
                        last_focused.set(i);
                    },
                    on_blur: move |_| focused.set(None),
                    on_click: move || show(i),
                    text(menu.label.clone()) { style: trigger(i, menu.disabled).label() },
                }
            },
            match open.get() {
                Some(menu) => portal {
                    PopupList {
                        rows: rows(&menus.get().get(menu).map(|m| m.items.clone()).unwrap_or_default()),
                        anchor: item_node(row, menu),
                        on_choose: move |index| {
                            close(menu);
                            if let Some(on_select) = on_select.try_get() {
                                on_select.call((menu, index));
                            }
                        },
                        on_close: move |reason| match reason {
                            Close::PressOutside { x, y } => match trigger_at(x, y) {
                                Some(other) if other != menu && openable(other) => open.set(Some(other)),
                                _ => close(menu),
                            },
                            Close::Escape => close(menu),
                        },
                        on_hover_outside: move |(x, y)| {
                            if let Some(other) = trigger_at(x, y)
                                && other != menu
                                && openable(other)
                            {
                                open.set(Some(other));
                            }
                        },
                        on_sideways: move |side| {
                            if let Some(next) = neighbour(menu, side) {
                                open.set(Some(next));
                            }
                        },
                    }
                },
                None => { fragment(Vec::new()) },
            },
        }
    }
}

#[derive(Clone, Default)]
struct TriggerLook {
    open: bool,
    focused: bool,
    disabled: bool,
    label_width: u16,
    /// The width of the trigger's list, which the trigger stretches to so the two line up and the
    /// next trigger starts past the list.
    list_width: u16,
    shape: Shape,
}

impl TriggerLook {
    fn mark(&self) -> Option<FocusMark> {
        self.focused.then_some(self.shape.focus)
    }

    fn frame(&self) -> Style {
        let mut style = Style::new();
        let padding = match self.shape.density {
            Density::Compact => 1,
            Density::Comfortable => 2,
        };
        style.padding(EdgeInsets::symmetric(padding, 0));
        let own = self.label_width.saturating_add(2 * padding);
        style.width(Length::Cells(own.max(self.list_width)));
        match self.mark() {
            _ if self.open => style.background(Color::var("--accent")),
            Some(FocusMark::Ring) => style.background(Color::var("--accent")),
            Some(FocusMark::Reverse) => style.background(Color::var("--foreground")),
            _ => {}
        }
        style
    }

    fn label(&self) -> Style {
        let mut style = Style::new();
        let color = if self.disabled {
            "--muted-foreground"
        } else {
            match self.mark() {
                _ if self.open => "--accent-foreground",
                Some(FocusMark::Ring) => "--accent-foreground",
                Some(FocusMark::Reverse) => "--background",
                _ => "--foreground",
            }
        };
        style.color(Color::var(color));
        if self.mark() == Some(FocusMark::Underline) {
            style.underline(true);
        }
        style
    }
}
