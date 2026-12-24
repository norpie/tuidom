//! The document's text selection, for components. Selection is engine state, so these hooks
//! listen on the document and stop when the calling scope is disposed.

use tuidom::SelectionPoint;
use tuidom::event::SelectionEndEvent;

use super::use_document;
use crate::runtime::{
    Derived, current_scope, derived, on_cleanup, run_handler, state, with_inline_flush,
};

/// The document's text selection, as a document-ordered pair, or `None` when nothing is
/// selected.
///
/// It follows every change the engine reports, from drag moves to clearing and pruning, and
/// stops when the calling scope is disposed. Called outside a mount, where there is no
/// document, it stays `None`. Read-only: clear the selection through the document with
/// [`clear_selection`](tuidom::Document::clear_selection).
pub fn use_selection() -> Derived<Option<(SelectionPoint, SelectionPoint)>> {
    let doc = use_document();
    let selection = state(doc.as_ref().and_then(|doc| doc.selection()));
    if let Some(doc) = doc {
        let handle = doc.on_selection_change(move |event| {
            let next = event.selection;
            with_inline_flush(|| selection.set(next));
        });
        on_cleanup(move || {
            doc.remove_listener(handle);
        });
    }
    derived(move || selection.get())
}

/// Run `handler` each time a selection drag is released with text selected, until the calling
/// scope is disposed. See [`on_selection_end`](tuidom::Document::on_selection_end).
///
/// `handler` runs in the calling scope, as an element's handlers run in the element's.
///
/// Called outside a mount, where there is no document, it does nothing.
pub fn on_selection_end<F>(handler: F)
where
    F: Fn(&mut SelectionEndEvent) + Send + Sync + 'static,
{
    let Some(doc) = use_document() else {
        tracing::warn!("on_selection_end outside a mount; ignored");
        return;
    };
    let scope = current_scope();
    let handle = doc.on_selection_end(move |event| run_handler(scope, || handler(event)));
    on_cleanup(move || {
        doc.remove_listener(handle);
    });
}
