#[cfg(test)]
mod tests;

use tuidom::NodeId;
use tuidom::event::{KeyEvent, ListenerHandle};
use tuidom_ui::{
    Callback, NodeRef, View, component, derived, effect, fragment, on_cleanup, state, untracked,
    use_document, view,
};

use crate::fuzzy::rank;
use crate::keys::{SuggestionKeys, matches, resolve_suggestion_keys};
use crate::menu::MenuItem;
use crate::popover::{Popover, PopoverPlacement, PopoverProps};
use crate::popup_list::{ListBody, ListBodyProps, PopupRow, first_enabled, step_highlight};

/// A list of the `items` `query` matches, best match first, floating below `anchor` while `open`,
/// for an input the app owns: a command menu under a text area, completions under a field.
///
/// Focus stays where it is. While the list is open, Up and Down pressed in `input` move the
/// highlight over the enabled matches, Enter calls `on_choose` with the highlighted item's index
/// in `items`, and Escape calls `on_dismiss`; each is taken from the input, which sees none of
/// them. These are the defaults: `keys`, or a [`SuggestionKeys`] provided by an enclosing
/// component, binds others, Tab to choose for instance. Other keys reach the input as usual, so typing goes on changing the query, and the
/// highlight goes back to the first match whenever it changes. Enter with nothing matched is
/// left to the input. The pointer moving over a row highlights it, and a click picks it.
///
/// An empty query shows every item in order, with its line above it where `separated`; a
/// query ranks them as [`fuzzy::rank`](crate::fuzzy::rank) does and drops the lines. Each item's
/// `hint` is drawn after its label. "No matches" shows when nothing matches, and past `max_rows`
/// rows, eight unless given, the list scrolls. The list opens below the anchor, or above it when
/// there is more room there, and is at least as wide as the anchor.
///
/// Opening and closing are the app's: `open` decides, and the list does not close itself when a
/// row is picked or Escape is pressed.
#[component]
pub fn Suggestions(
    items: Vec<MenuItem>,
    query: String,
    open: bool,
    anchor: NodeRef,
    input: NodeRef,
    #[prop(default = 8)] max_rows: u16,
    on_choose: Callback<usize>,
    #[prop(default)] on_dismiss: Callback<()>,
    #[prop(default)] keys: Option<SuggestionKeys>,
) -> View {
    let keys = resolve_suggestion_keys(keys);
    let on_choose = state(on_choose);
    let on_dismiss = state(on_dismiss);
    let order = derived(move || {
        let items = items.get();
        rank(&query.get(), items.iter().map(|item| item.label.as_str()))
    });
    let shown = derived(move || {
        let items = items.get();
        let filtering = !query.with(String::is_empty);
        order
            .get()
            .into_iter()
            .map(|i| PopupRow {
                label: items[i].label.clone(),
                detail: items[i].hint.clone(),
                muted_detail: true,
                disabled: items[i].disabled,
                separated: items[i].separated && !filtering,
                heading: if filtering {
                    String::new()
                } else {
                    items[i].heading.clone()
                },
            })
            .collect::<Vec<_>>()
    });
    let highlight = state(None);
    effect(move || highlight.set(first_enabled(&shown.get(), 0)));

    let choose = move |index: usize| {
        let original = order.with(|order| order.get(index).copied());
        if let (Some(original), Some(callback)) = (original, on_choose.try_get()) {
            callback.call(original);
        }
    };
    let on_key = move |ev: &mut KeyEvent| {
        if !open.get() {
            return;
        }
        let keys = keys.get();
        if matches(&keys.up, ev.code, ev.modifiers) {
            step_highlight(&shown.get(), highlight, false);
        } else if matches(&keys.down, ev.code, ev.modifiers) {
            step_highlight(&shown.get(), highlight, true);
        } else if matches(&keys.choose, ev.code, ev.modifiers) {
            let enabled =
                |i: &usize| shown.with(|rows| rows.get(*i).is_some_and(|row| !row.disabled));
            let Some(index) = highlight.get().filter(enabled) else {
                return;
            };
            choose(index);
        } else if matches(&keys.dismiss, ev.code, ev.modifiers) {
            if let Some(callback) = on_dismiss.try_get() {
                callback.call(());
            }
        } else {
            return;
        }
        ev.prevent_default();
        ev.stop_propagation();
    };

    // The input is the app's, so its key listener is added here and moved along if the ref is
    // bound to another node.
    let doc = use_document();
    let listening = state(None::<(NodeId, ListenerHandle)>);
    {
        let doc = doc.clone();
        effect(move || {
            let node = input.node();
            let current = untracked(|| listening.get());
            if current.map(|(bound, _)| bound) == node {
                return;
            }
            let Some(doc) = doc.as_ref() else {
                return;
            };
            if let Some((_, handle)) = current {
                doc.remove_listener(handle);
            }
            let added = node.and_then(|node| match doc.on_key_press(node, on_key) {
                Ok(handle) => Some((node, handle)),
                Err(err) => {
                    tracing::warn!(?node, "suggestions cannot listen on their input: {err}");
                    None
                }
            });
            listening.set(added);
        });
    }
    on_cleanup(move || {
        if let (Some(doc), Some((_, handle))) = (doc.as_ref(), listening.try_get().flatten()) {
            doc.remove_listener(handle);
        }
    });

    view! {
        match anchor.node().filter(|_| open.get()) {
            Some(node) => Popover {
                placement: PopoverPlacement::Below(node),
                trap_focus: false,
                ListBody {
                    rows: shown.get(),
                    highlight: highlight,
                    min_width: anchor.screen_rect().map_or(0, |rect| rect.width),
                    max_rows: Some(max_rows.get()),
                    filtered: true,
                    keep_focus: true,
                    empty: "No matches".to_string(),
                    on_choose: Callback::new(choose),
                },
            },
            None => { fragment(Vec::new()) },
        }
    }
}
