//! The focus a component's `autofocus` prop asks for. It is taken once, from `on_mount`, when
//! the component has been placed and so is inside any focus trap around it; later changes of the
//! prop do nothing. A disabled component makes no attempt.

#[cfg(test)]
mod tests;

use tuidom_ui::{NodeRef, Signal, on_mount};

use crate::roving::{focus_item, item_node};

/// [`focus_on_mount`] for a control that focuses its items one by one: focuses the item of
/// `container` that `index` gives then, or nothing when there is no such item.
pub(crate) fn focus_item_on_mount(
    container: NodeRef,
    index: impl FnOnce() -> usize + 'static,
    autofocus: Signal<bool>,
    disabled: Signal<bool>,
) {
    on_mount(move || {
        if !autofocus.get() || disabled.get() {
            return;
        }
        let index = index();
        if item_node(container, index).is_some() {
            focus_item(container, index);
        }
    });
}

/// Focus `target` once mounted if `autofocus` holds then and `disabled` does not.
pub(crate) fn focus_on_mount(
    target: NodeRef,
    autofocus: Signal<bool>,
    disabled: Option<Signal<bool>>,
) {
    on_mount(move || {
        if !autofocus.get() || disabled.is_some_and(|disabled| disabled.get()) {
            return;
        }
        // A control with nothing to do, such as a pagination of no pages, is not focusable
        // either, and the engine would log the refusal.
        let focusable = target
            .document()
            .zip(target.node())
            .is_some_and(|(doc, node)| doc.is_focusable(node).unwrap_or(false));
        if focusable {
            target.focus();
        }
    });
}
