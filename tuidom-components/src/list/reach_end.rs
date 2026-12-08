use std::sync::{Arc, Mutex, PoisonError};

use tuidom::{Document, NodeId};
use tuidom_ui::{Callback, Signal, effect, on_cleanup, on_mount, untracked, use_document};

/// Calls `on_reach_end` when the rows below the view of the scroll container `container` gives
/// once mounted are `within` or fewer, rows being `stride` cells tall and `count` of them.
///
/// It fires once per approach: again only after the view has left that range or `count` has
/// changed. It is checked whenever the container scrolls or changes size and whenever `count`,
/// `within` or `stride` changes, so a wheel or Page key that leaves the selection alone counts.
pub(crate) fn watch_reach_end<C, S>(
    container: C,
    count: Signal<usize>,
    stride: S,
    within: Signal<usize>,
    on_reach_end: Callback<()>,
) where
    C: Fn() -> Option<NodeId> + 'static,
    S: Fn() -> u16 + Copy + Send + Sync + 'static,
{
    // The count the callback last fired at, `None` while it is armed.
    let fired = Arc::new(Mutex::new(None::<usize>));
    let check = move |doc: &Document, node: NodeId| {
        let count = count.get();
        let stride = u64::from(stride().max(1));
        let within = u64::try_from(within.get()).unwrap_or(u64::MAX);
        let Some(layout) = doc.get_node(node).and_then(|node| node.layout) else {
            return;
        };
        let seen = u64::from(doc.scroll_offset(node).y) + u64::from(layout.scrollport.height);
        let content = u64::try_from(count)
            .unwrap_or(u64::MAX)
            .saturating_mul(stride);
        let near = count > 0 && content.saturating_sub(seen) <= within.saturating_mul(stride);
        {
            let mut fired = fired.lock().unwrap_or_else(PoisonError::into_inner);
            if !near {
                *fired = None;
                return;
            }
            if *fired == Some(count) {
                return;
            }
            *fired = Some(count);
        }
        untracked(|| on_reach_end.call(()));
    };

    on_mount(move || {
        let (Some(doc), Some(node)) = (use_document(), container()) else {
            return;
        };
        let scrolled = {
            let (listening, check) = (doc.clone(), check.clone());
            doc.on_scroll(node, move |_| check(&listening, node))
        };
        let sized = {
            let (listening, check) = (doc.clone(), check.clone());
            doc.on_size_change(node, move |_| check(&listening, node))
        };
        for handle in [scrolled, sized] {
            match handle {
                Ok(handle) => {
                    let doc = doc.clone();
                    on_cleanup(move || {
                        doc.remove_listener(handle);
                    });
                }
                Err(err) => tracing::warn!(?node, "cannot watch for the end of a list: {err}"),
            }
        }
        effect(move || check(&doc, node));
    });
}
