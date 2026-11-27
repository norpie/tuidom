//! Rows marked for a bulk action in a list, table or tree, apart from the one selected row.
//!
//! Rows are counted in the order they are shown, and a key names each one in the set the app
//! binds: an index for a list or table, an id for a tree.

use std::collections::HashSet;
use std::hash::Hash;

use tuidom::event::{KeyCode, KeyModifiers};
use tuidom::style::{Color, Style};
use tuidom_ui::{Signal, state};

/// Cells the mark column takes at the start of each row.
pub(crate) const GUTTER: u16 = 2;

/// The marks a collection was given, if any, and the Shift run extending them.
pub(crate) struct Marking<K: 'static> {
    marked: Signal<Option<Signal<HashSet<K>>>>,
    run: Signal<Option<Run<K>>>,
}

impl<K> Clone for Marking<K> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<K> Copy for Marking<K> {}

#[derive(Clone)]
struct Run<K> {
    /// The row the run started on.
    anchor: usize,
    /// The marks from before the run, which its range is added to.
    before: HashSet<K>,
}

impl<K: Clone + Eq + Hash + Send + Sync + 'static> Marking<K> {
    pub(crate) fn new(marked: Signal<Option<Signal<HashSet<K>>>>) -> Self {
        Marking {
            marked,
            run: state(None),
        }
    }

    pub(crate) fn enabled(&self) -> bool {
        self.marked.get().is_some()
    }

    pub(crate) fn is_marked(&self, key: &K) -> bool {
        self.marked
            .get()
            .is_some_and(|marked| marked.with(|marked| marked.contains(key)))
    }

    /// Space, Ctrl-A or Escape, when the collection's own keys did not take `code`. Returns
    /// whether it was taken. Ctrl-A adds every row in `all` to the marks, keeping any on rows not
    /// shown, and Escape is taken only while something is marked.
    pub(crate) fn key(
        &self,
        code: KeyCode,
        modifiers: KeyModifiers,
        current: Option<K>,
        all: impl FnOnce() -> Vec<K>,
    ) -> bool {
        let Some(marked) = self.marked.get() else {
            return false;
        };
        match code {
            KeyCode::Char(' ') if modifiers.is_empty() => {
                if let Some(key) = current {
                    toggle(marked, key);
                }
            }
            KeyCode::Char('a') if modifiers == KeyModifiers::CONTROL => {
                marked.update(|marked| marked.extend(all()));
            }
            KeyCode::Esc if marked.with(|marked| !marked.is_empty()) => {
                marked.set(HashSet::new());
            }
            _ => return false,
        }
        self.end_run();
        true
    }

    /// The cursor moved from row `from` to `to`. While `extend`, every row between where the run
    /// started and `to` is marked; otherwise the run ends.
    pub(crate) fn moved(
        &self,
        from: usize,
        to: usize,
        extend: bool,
        key_at: impl Fn(usize) -> Option<K>,
    ) {
        let Some(marked) = self.marked.get() else {
            return;
        };
        if !extend {
            self.end_run();
            return;
        }
        let run = self.run.get().unwrap_or_else(|| Run {
            anchor: from,
            before: marked.get(),
        });
        let mut next = run.before.clone();
        next.extend((run.anchor.min(to)..=run.anchor.max(to)).filter_map(key_at));
        marked.set(next);
        self.run.update(|current| *current = Some(run));
    }

    /// A click on row `to` while the cursor was on `from`: Ctrl marks or unmarks the row, and
    /// Shift extends the marks to it as a Shift move would.
    pub(crate) fn clicked(
        &self,
        from: usize,
        to: usize,
        modifiers: KeyModifiers,
        key_at: impl Fn(usize) -> Option<K>,
    ) {
        let Some(marked) = self.marked.get() else {
            return;
        };
        if modifiers.contains(KeyModifiers::SHIFT) {
            self.moved(from, to, true, key_at);
            return;
        }
        if modifiers.contains(KeyModifiers::CONTROL)
            && let Some(key) = key_at(to)
        {
            toggle(marked, key);
        }
        self.end_run();
    }

    /// Ends a Shift run, for a change that renumbers the rows under it.
    pub(crate) fn end_run(&self) {
        self.run.update(|run| *run = None);
    }
}

fn toggle<K: Eq + Hash + Send + Sync + 'static>(marked: Signal<HashSet<K>>, key: K) {
    marked.update(|marked| {
        if !marked.remove(&key) {
            marked.insert(key);
        }
    });
}

pub(crate) fn gutter(marked: bool) -> &'static str {
    if marked { "✓ " } else { "  " }
}

pub(crate) fn gutter_style() -> Style {
    let mut style = Style::new();
    style.color(Color::var("--primary"));
    style.flex_shrink(0.0);
    style
}
