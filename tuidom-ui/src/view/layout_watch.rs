//! The post-frame watcher behind a ref's tracked reads.
//!
//! Layout, scroll, focus and an input's cursor and selection are engine state, not signals. The
//! engine requests a frame for every change to any of them, so a frame is where the watcher
//! sees it. Each document with a watched node gets one post-frame listener, which rereads
//! every watched node and writes the ref's signals in one batch. Writes of an unchanged value
//! are no-ops, so a frame that changed nothing reruns nothing.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::{LazyLock, Mutex};

use tuidom::event::ListenerHandle;
use tuidom::{Document, LayoutRect, LayoutView, NodeId, ScrollOffset};

use super::lock;
use crate::runtime::{Signal, batch, state, with_inline_flush};

/// The signals a watched node's reads subscribe to. Each is `None` while the ref is empty.
#[derive(Clone, Copy)]
pub(super) struct WatchedSignals {
    pub(super) layout: Signal<Option<LayoutView>>,
    pub(super) screen_rect: Signal<Option<LayoutRect>>,
    pub(super) visible_rect: Signal<Option<LayoutRect>>,
    pub(super) focused: Signal<Option<bool>>,
    pub(super) scroll_offset: Signal<Option<ScrollOffset>>,
    pub(super) cursor: Signal<Option<usize>>,
    pub(super) selection: Signal<Option<Range<usize>>>,
}

impl WatchedSignals {
    /// Empty signals, owned by the current scope.
    pub(super) fn new() -> Self {
        WatchedSignals {
            layout: state(None),
            screen_rect: state(None),
            visible_rect: state(None),
            focused: state(None),
            scroll_offset: state(None),
            cursor: state(None),
            selection: state(None),
        }
    }

    fn refresh(&self, doc: &Document, node: NodeId) {
        self.layout.set(layout_of(doc, node));
        self.screen_rect.set(doc.screen_rect(node));
        self.visible_rect.set(doc.visible_rect(node));
        self.focused.set(Some(is_focused(doc, node)));
        self.scroll_offset.set(Some(doc.scroll_offset(node)));
        // Quietly `None` for a node that is not an input.
        self.cursor.set(doc.input_cursor(node).ok());
        self.selection.set(doc.input_selection(node).ok().flatten());
    }

    pub(super) fn clear(&self) {
        self.layout.set(None);
        self.screen_rect.set(None);
        self.visible_rect.set(None);
        self.focused.set(None);
        self.scroll_offset.set(None);
        self.cursor.set(None);
        self.selection.set(None);
    }
}

pub(super) fn layout_of(doc: &Document, node: NodeId) -> Option<LayoutView> {
    doc.node(node).and_then(|view| view.layout)
}

pub(super) fn is_focused(doc: &Document, node: NodeId) -> bool {
    doc.focused() == Some(node)
}

struct Watcher {
    listener: ListenerHandle,
    nodes: HashMap<NodeId, WatchedSignals>,
}

/// Watchers by their document's root, which names the document. An element binds at most one
/// ref, so a node has at most one set of signals.
static WATCHERS: LazyLock<Mutex<HashMap<NodeId, Watcher>>> = LazyLock::new(Default::default);

/// Start watching `node`, filling `signals` from the engine. A node already watched is left
/// as it is.
pub(super) fn watch(doc: &Document, node: NodeId, signals: WatchedSignals) {
    let mut watchers = lock(&WATCHERS);
    let watcher = watchers.entry(doc.root()).or_insert_with(|| Watcher {
        listener: listen(doc),
        nodes: HashMap::new(),
    });
    if watcher.nodes.insert(node, signals).is_some() {
        return;
    }
    drop(watchers);
    signals.refresh(doc, node);
}

/// Stop watching `node`. The document's last watch removes its listener, which holds a clone
/// of the document.
pub(super) fn unwatch(doc: &Document, node: NodeId) {
    let mut watchers = lock(&WATCHERS);
    let Some(watcher) = watchers.get_mut(&doc.root()) else {
        return;
    };
    watcher.nodes.remove(&node);
    if watcher.nodes.is_empty()
        && let Some(watcher) = watchers.remove(&doc.root())
    {
        drop(watchers);
        doc.remove_listener(watcher.listener);
    }
}

fn listen(doc: &Document) -> ListenerHandle {
    let listening = doc.clone();
    doc.on_post_frame(move |_| {
        let doc = &listening;
        // Collected first: a write reruns effects, which may watch or unwatch.
        let watched: Vec<(NodeId, WatchedSignals)> = lock(&WATCHERS)
            .get(&doc.root())
            .map(|watcher| watcher.nodes.iter().map(|(n, s)| (*n, *s)).collect())
            .unwrap_or_default();
        with_inline_flush(|| {
            batch(|| {
                for (node, signals) in watched {
                    signals.refresh(doc, node);
                }
            })
        });
    })
}

#[cfg(test)]
pub(crate) fn watched_count(doc: &Document) -> usize {
    lock(&WATCHERS)
        .get(&doc.root())
        .map_or(0, |watcher| watcher.nodes.len())
}
