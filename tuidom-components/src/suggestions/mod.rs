#[cfg(test)]
mod tests;

use tuidom::NodeId;
use tuidom::event::{KeyEvent, ListenerHandle};
use tuidom_ui::{
    Callback, NodeRef, Signal, View, component, derived, effect, on_cleanup, state, untracked,
    use_document, view,
};

use crate::fuzzy::{rank, rank_with_hints};
use crate::keys::{SuggestionKeys, matches, resolve_suggestion_keys};
use crate::menu::MenuItem;
use crate::popover::{Popover, PopoverPlacement};
use crate::popup_list::{DetailAlign, ListBody, PopupRow, first_enabled, step_highlight};

/// What the `hint` of a [`Suggestions`] item is, which decides where it is drawn and whether it
/// is searched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum SuggestionHints {
    /// Short text such as a key binding, right-aligned and not searched.
    #[default]
    Shortcuts,
    /// A description, in a column of its own at the left, after the labels. Searched as well, as
    /// a weaker match than any label: see [`rank_with_hints`](crate::fuzzy::rank_with_hints).
    Descriptions,
}

/// A list of the `items` `query` matches, best match first, floating below `anchor` while `open`,
/// for an input the app owns: a command menu under a text area, completions under a field.
///
/// Focus stays where it is. While the list is open, Up and Down pressed in `input` move the
/// highlight over the enabled matches, Enter calls `on_select` with the highlighted item's index
/// in `items`, and Escape calls `on_dismiss`; each is taken from the input, which sees none of
/// them. These are the defaults: `keys`, or a [`SuggestionKeys`] provided by an enclosing
/// component, binds others, Tab to choose for instance. Other keys reach the input as usual, so
/// typing goes on changing the query, and the highlight goes back to the first match whenever it
/// changes. Enter with nothing matched is left to the input. The pointer moving over a row
/// highlights it, and a click picks it.
///
/// `highlight` binds the highlighted item, as its index in `items` and `None` for none. The list
/// writes it whenever the highlight moves, by key, pointer or the reset on a query change, and
/// follows the app's writes to it. An index that is not an enabled match shows no highlight, and
/// the choose key is then left to the input. A bound value that names an enabled match when the
/// list mounts is kept instead of the reset to the first match.
///
/// An empty query shows every item in order, with its line above it where `separated`; a
/// query ranks them as [`fuzzy::rank`](crate::fuzzy::rank) does and drops the lines. Each item's
/// `hint` is drawn after its label, two spaces away, as `hints` says: [`SuggestionHints::Shortcuts`], the
/// default, right-aligns it and leaves it out of the search, and [`SuggestionHints::Descriptions`] starts
/// every hint at one column and ranks an item whose label does not match but whose hint does
/// after every label match. Each row is one line, a hint's line breaks becoming spaces. "No
/// matches" shows when nothing matches, and past `max_rows` rows, eight unless given, the list
/// scrolls. The list opens below the anchor, or above it when there is more room there, and is at
/// least as wide as the anchor, and never wider than the screen or `max_width`; a label or hint
/// that does not fit is cut and ends in `…`.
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
    on_select: Callback<usize>,
    #[prop(default)] on_dismiss: Callback<()>,
    #[prop(default)] keys: Option<SuggestionKeys>,
    #[prop(default)] highlight: Option<Signal<Option<usize>>>,
    #[prop(default)] hints: SuggestionHints,
    #[prop(default)] max_width: Option<u16>,
) -> View {
    let keys = resolve_suggestion_keys(keys);
    let on_select = state(on_select);
    let on_dismiss = state(on_dismiss);
    let order = derived(move || {
        let items = items.get();
        match hints.get() {
            SuggestionHints::Shortcuts => {
                rank(&query.get(), items.iter().map(|item| item.label.as_str()))
            }
            SuggestionHints::Descriptions => rank_with_hints(
                &query.get(),
                items
                    .iter()
                    .map(|item| (item.label.as_str(), item.hint.as_str())),
            ),
        }
    });
    let shown = derived(move || {
        let items = items.get();
        let filtering = !query.with(String::is_empty);
        order
            .get()
            .into_iter()
            .map(|i| PopupRow {
                label: items[i].label.clone(),
                detail: if items[i].hint.is_empty() {
                    String::new()
                } else {
                    format!("  {}", items[i].hint)
                },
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
    // `row` is the highlighted row among the shown ones; `bound` holds an index into `items`.
    let row = state(None);
    let mounted = state(false);
    // The last bound value that named no enabled match, which `row` shows as none: not to be
    // written back over the app's value.
    let foreign = state(None::<usize>);
    let row_of = move |item: usize| {
        let at = order.get().iter().position(|&i| i == item)?;
        shown
            .with(|rows| rows.get(at).is_some_and(|r| !r.disabled))
            .then_some(at)
    };
    effect(move || {
        let rows = shown.get();
        if !untracked(|| mounted.get()) {
            mounted.set(true);
            let bound = untracked(|| highlight.get().and_then(|bound| bound.get()));
            if let Some(item) = bound {
                let at = untracked(|| row_of(item));
                foreign.set(at.is_none().then_some(item));
                row.set(at);
                return;
            }
        }
        row.set(first_enabled(&rows, 0));
    });
    effect(move || {
        let Some(bound) = highlight.get() else {
            return;
        };
        let item = row
            .get()
            .and_then(|at| order.with(|order| order.get(at).copied()));
        let current = untracked(|| bound.get());
        if item == current || (item.is_none() && current == untracked(|| foreign.get())) {
            return;
        }
        foreign.set(None);
        bound.set(item);
    });
    effect(move || {
        let Some(bound) = highlight.get() else {
            return;
        };
        let item = bound.get();
        let at = untracked(|| item.and_then(row_of));
        foreign.set(match (item, at) {
            (Some(item), None) => Some(item),
            _ => None,
        });
        if untracked(|| row.get()) != at {
            row.set(at);
        }
    });

    let choose = move |index: usize| {
        let original = order.with(|order| order.get(index).copied());
        if let (Some(original), Some(callback)) = (original, on_select.try_get()) {
            callback.call(original);
        }
    };
    let on_key = move |ev: &mut KeyEvent| {
        if !open.get() {
            return;
        }
        let keys = keys.get();
        if matches(&keys.up, ev.code, ev.modifiers) {
            step_highlight(&shown.get(), row, false);
        } else if matches(&keys.down, ev.code, ev.modifiers) {
            step_highlight(&shown.get(), row, true);
        } else if matches(&keys.choose, ev.code, ev.modifiers) {
            let enabled =
                |i: &usize| shown.with(|rows| rows.get(*i).is_some_and(|row| !row.disabled));
            let Some(index) = row.get().filter(enabled) else {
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
    {
        let doc = doc.clone();
        on_cleanup(move || {
            if let (Some(doc), Some((_, handle))) = (doc.as_ref(), listening.try_get().flatten()) {
                doc.remove_listener(handle);
            }
        });
    }

    // The screen width, kept by the resize listener and read from the root's layout until one
    // arrives. Reading the anchor's rect makes it fill in after the first layout.
    let resized = state(None::<u16>);
    let resize_listener = doc
        .as_ref()
        .map(|doc| doc.on_resize(move |ev| resized.set(Some(ev.width))));
    {
        let doc = doc.clone();
        on_cleanup(move || {
            if let (Some(doc), Some(handle)) = (doc.as_ref(), resize_listener) {
                doc.remove_listener(handle);
            }
        });
    }
    let list_max_width = derived(move || {
        let _ = anchor.screen_rect();
        let screen = resized.get().or_else(|| {
            let doc = doc.as_ref()?;
            doc.screen_rect(doc.root()).map(|rect| rect.width)
        });
        match (screen, max_width.get()) {
            (Some(screen), Some(max)) => Some(screen.min(max)),
            (screen, max) => screen.or(max),
        }
    });

    view! {
        match anchor.node().filter(|_| open.get()) {
            Some(node) => Popover {
                placement: PopoverPlacement::Below(node),
                trap_focus: false,
                ListBody {
                    rows: shown.get(),
                    highlight: row,
                    min_width: anchor.screen_rect().map_or(0, |rect| rect.width),
                    max_width: list_max_width.get(),
                    detail_align: match hints.get() {
                        SuggestionHints::Shortcuts => DetailAlign::Right,
                        SuggestionHints::Descriptions => DetailAlign::Left,
                    },
                    max_rows: Some(max_rows.get()),
                    filtered: true,
                    keep_focus: true,
                    empty: "No matches",
                    on_choose: Callback::new(choose),
                },
            },
            None => {},
        }
    }
}
