use std::collections::HashMap;
use std::hash::Hash;

use super::ErasedKey;

/// What a virtual list's keys did since they were last read.
pub(super) enum KeyChange {
    /// Every item kept its index: the old keys are the start of the new ones.
    Kept,
    /// Items moved. Each old index's new index, or `None` when its key is gone.
    Moved(Vec<Option<usize>>),
}

/// The keys of a virtual list's items, read through [`VirtualList::key`](super::VirtualList::key)
/// or, without one, the indices themselves.
pub(super) trait KeyTracker: Send + Sync {
    /// Read the keys of `count` items and say how they moved.
    fn refresh(&mut self, count: usize) -> KeyChange;
    /// The key of the item at `index`, as of the last refresh.
    fn key(&self, index: usize) -> ErasedKey;
}

/// An unkeyed list: an item is its index, so nothing ever moves.
pub(super) struct Indices;

impl KeyTracker for Indices {
    fn refresh(&mut self, _count: usize) -> KeyChange {
        KeyChange::Kept
    }

    fn key(&self, index: usize) -> ErasedKey {
        ErasedKey::new(index)
    }
}

/// A keyed list: every item's key, read in full on each refresh so a move anywhere is found.
pub(super) struct Keys<K, F> {
    key: F,
    keys: Vec<K>,
}

impl<K, F> Keys<K, F> {
    pub(super) fn new(key: F) -> Self {
        Self {
            key,
            keys: Vec::new(),
        }
    }
}

impl<K, F> KeyTracker for Keys<K, F>
where
    K: Eq + Hash + Clone + Send + Sync + 'static,
    F: Fn(usize) -> K + Send + Sync,
{
    fn refresh(&mut self, count: usize) -> KeyChange {
        let keys = (0..count).map(&self.key).collect::<Vec<_>>();
        let old = std::mem::replace(&mut self.keys, keys);
        if self.keys.starts_with(&old) {
            return KeyChange::Kept;
        }
        let new_index = self
            .keys
            .iter()
            .enumerate()
            .map(|(index, key)| (key, index))
            .collect::<HashMap<_, _>>();
        KeyChange::Moved(old.iter().map(|key| new_index.get(key).copied()).collect())
    }

    fn key(&self, index: usize) -> ErasedKey {
        match self.keys.get(index) {
            Some(key) => ErasedKey::new(key.clone()),
            None => ErasedKey::new(index),
        }
    }
}
