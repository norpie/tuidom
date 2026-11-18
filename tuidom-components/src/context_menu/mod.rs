#[cfg(test)]
mod tests;

use tuidom::NodeId;
use tuidom::event::{KeyCode, KeyModifiers, MouseButton};
use tuidom::style::Style;
use tuidom_ui::{Callback, Children, View, component, fragment, state, use_document, view};

use crate::menu::{MenuItem, rows};
use crate::popover::PopoverPlacement;
use crate::popup_list::{PopupList, PopupListProps};

/// `children`, with a list of `items` opened over everything else by a right press inside them.
///
/// The list opens with its top-left corner at the pressed cell, flipping where it does not fit.
/// Shift+F10, or the Menu key where the terminal reports it, opens it below the focused node
/// inside `children` instead. `on_open` is called first with the pressed or focused node, so the
/// caller can set `items` for what was pressed; with no items nothing opens. The innermost
/// context menu takes the press, so one nested in another opens alone.
///
/// The list behaves as [`Menu`](crate::Menu)'s: Up and Down or hovering move the highlight, and
/// Enter, Space or a click closes it and calls `on_select` with the item's index. Escape or a
/// press outside closes it without one, and focus returns to where it was. A right press outside
/// it goes on to what is under the pointer, so it reopens there when that is inside a context
/// menu, this one included.
///
/// A right press on selected text keeps the selection, so an item can act on it. A child that
/// stops propagation of a mouse down keeps the menu from opening. `style` is the wrapper box's.
#[component]
pub fn ContextMenu(
    items: Vec<MenuItem>,
    #[prop(default)] on_select: Callback<usize>,
    #[prop(default)] on_open: Callback<NodeId>,
    #[prop(default)] style: Style,
    children: Children,
) -> View {
    let at = state(None::<(i32, i32)>);
    let on_select = state(on_select);
    let on_open = state(on_open);
    let doc = use_document();
    let open = move |node: NodeId, x: i32, y: i32| {
        if let Some(on_open) = on_open.try_get() {
            on_open.call(node);
        }
        if !items.get().is_empty() {
            at.set(Some((x, y)));
        }
    };

    view! {
        box {
            style: style.get(),
            on_mouse_down: move |ev| {
                if ev.button == MouseButton::Right {
                    ev.stop_propagation();
                    open(ev.target(), ev.x, ev.y);
                }
            },
            on_key_press: move |ev| {
                let shift_f10 = ev.code == KeyCode::F(10) && ev.modifiers == KeyModifiers::SHIFT;
                if !shift_f10 && ev.code != KeyCode::Menu {
                    return;
                }
                let node = ev.target();
                let Some(rect) = doc.as_ref().and_then(|doc| doc.screen_rect(node)) else {
                    return;
                };
                ev.prevent_default();
                ev.stop_propagation();
                open(node, rect.x, rect.y + i32::from(rect.height));
            },
            { children },
            match at.get() {
                Some((x, y)) => PopupList {
                    rows: rows(&items.get()),
                    placement: Some(PopoverPlacement::Cell { x, y }),
                    pass_through: vec![MouseButton::Right],
                    on_choose: move |index| {
                        at.set(None);
                        if let Some(on_select) = on_select.try_get() {
                            on_select.call(index);
                        }
                    },
                    on_close: move |_| at.set(None),
                },
                None => { fragment(Vec::new()) },
            },
        }
    }
}
