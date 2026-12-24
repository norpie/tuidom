//! The keys [`List`](crate::List), [`Table`](crate::Table) and [`Tree`](crate::Tree) act on.

use tuidom::event::{KeyCode, KeyModifiers};
use tuidom_ui::{Derived, Signal, derived, use_context};

/// A key and the modifiers that must be held with it.
pub type KeyBinding = (KeyCode, KeyModifiers);

/// The keys a [`List`](crate::List), [`Table`](crate::Table) or [`Tree`](crate::Tree) acts on
/// while focused, each action bound to any number of keys.
///
/// Provide one with [`provide_context`](tuidom_ui::provide_context) to set the keys of every
/// collection mounted beneath, or pass one to a single collection's `keys` prop, which wins over
/// the context. Either is read once, when the collection mounts. The default binds the keys each
/// collection documents.
///
/// A binding matches a press holding exactly its modifiers, as [`FocusKeys`](tuidom::event::FocusKeys)
/// does, except that a [`KeyCode::Char`] binding ignores Shift: the letter's case already says
/// whether it was held, and terminals differ in whether they report it. A move bound to a
/// non-character key also matches with Shift added, when no binding matches the press exactly,
/// and then extends the marks as the collections document.
///
/// Up or Down at the first or last row is left unhandled, so focus moves on as it does from any
/// node; a key bound in both `down` and [`FocusKeys::down`](tuidom::event::FocusKeys::down) moves the
/// selection, then focus past the end.
///
/// Fields may be added, so end a literal in `..Default::default()` or another base.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListKeys {
    /// Move the selection a row up.
    pub up: Vec<KeyBinding>,
    /// Move the selection a row down.
    pub down: Vec<KeyBinding>,
    /// Move the selection up a screenful.
    pub page_up: Vec<KeyBinding>,
    /// Move the selection down a screenful.
    pub page_down: Vec<KeyBinding>,
    /// Move the selection up half a screenful.
    pub half_page_up: Vec<KeyBinding>,
    /// Move the selection down half a screenful.
    pub half_page_down: Vec<KeyBinding>,
    /// Move the selection to the first row.
    pub first: Vec<KeyBinding>,
    /// Move the selection to the last row.
    pub last: Vec<KeyBinding>,
    /// Call `on_activate` with the selection.
    pub activate: Vec<KeyBinding>,
    /// Mark or unmark the selected row.
    pub mark: Vec<KeyBinding>,
    /// Mark every row.
    pub mark_all: Vec<KeyBinding>,
    /// Clear the marks, taken only while something is marked.
    pub clear_marks: Vec<KeyBinding>,
    /// Sort a [`Table`](crate::Table) by its next sortable column.
    pub sort_next: Vec<KeyBinding>,
    /// Flip a [`Table`](crate::Table)'s sort direction.
    pub sort_flip: Vec<KeyBinding>,
    /// Scroll a [`Table`](crate::Table) a column left.
    pub scroll_left: Vec<KeyBinding>,
    /// Scroll a [`Table`](crate::Table) a column right.
    pub scroll_right: Vec<KeyBinding>,
    /// Expand a [`Tree`](crate::Tree)'s selected node, or move to its first child once expanded.
    pub expand: Vec<KeyBinding>,
    /// Collapse a [`Tree`](crate::Tree)'s selected node, or move to its parent once collapsed.
    pub collapse: Vec<KeyBinding>,
}

impl Default for ListKeys {
    fn default() -> Self {
        let plain = |code| vec![(code, KeyModifiers::empty())];
        ListKeys {
            up: plain(KeyCode::Up),
            down: plain(KeyCode::Down),
            page_up: plain(KeyCode::PageUp),
            page_down: plain(KeyCode::PageDown),
            half_page_up: Vec::new(),
            half_page_down: Vec::new(),
            first: plain(KeyCode::Home),
            last: plain(KeyCode::End),
            activate: plain(KeyCode::Enter),
            mark: plain(KeyCode::Char(' ')),
            mark_all: vec![(KeyCode::Char('a'), KeyModifiers::CONTROL)],
            clear_marks: plain(KeyCode::Esc),
            sort_next: plain(KeyCode::Char('s')),
            sort_flip: plain(KeyCode::Char('S')),
            scroll_left: plain(KeyCode::Left),
            scroll_right: plain(KeyCode::Right),
            expand: plain(KeyCode::Right),
            collapse: plain(KeyCode::Left),
        }
    }
}

/// The keys a [`Suggestions`](crate::Suggestions) list acts on while it is open, each action bound
/// to any number of keys.
///
/// Provide one with [`provide_context`](tuidom_ui::provide_context) to set the keys of every
/// suggestions list mounted beneath, or pass one to a single list's `keys` prop, which wins over
/// the context. Either is read once, when the list mounts. Bindings match as
/// [`ListKeys`]'s do. A key bound to `choose` while nothing is highlighted is left to the input,
/// so Tab can choose a match and still move focus on when there is none.
///
/// Fields may be added, so end a literal in `..Default::default()` or another base.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuggestionKeys {
    /// Move the highlight to the previous enabled match.
    pub up: Vec<KeyBinding>,
    /// Move the highlight to the next enabled match.
    pub down: Vec<KeyBinding>,
    /// Call `on_select` with the highlighted item.
    pub choose: Vec<KeyBinding>,
    /// Call `on_dismiss`.
    pub dismiss: Vec<KeyBinding>,
}

impl Default for SuggestionKeys {
    fn default() -> Self {
        let plain = |code| vec![(code, KeyModifiers::empty())];
        SuggestionKeys {
            up: plain(KeyCode::Up),
            down: plain(KeyCode::Down),
            choose: plain(KeyCode::Enter),
            dismiss: plain(KeyCode::Esc),
        }
    }
}

/// A move of the selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Move {
    Up,
    Down,
    PageUp,
    PageDown,
    HalfPageUp,
    HalfPageDown,
    First,
    Last,
}

impl Move {
    /// Where this move takes a selection at `current` among rows `0..=last`, `page` rows to a
    /// screenful. `None` for Up or Down at an end, so focus moves on.
    pub(crate) fn apply(self, current: usize, last: usize, page: usize) -> Option<usize> {
        let half = (page / 2).max(1);
        match self {
            Move::Up => current.checked_sub(1),
            Move::Down => (current < last).then_some(current + 1),
            Move::PageUp => Some(current.saturating_sub(page)),
            Move::PageDown => Some((current + page).min(last)),
            Move::HalfPageUp => Some(current.saturating_sub(half)),
            Move::HalfPageDown => Some((current + half).min(last)),
            Move::First => Some(0),
            Move::Last => Some(last),
        }
    }
}

/// What a mark key does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MarkKey {
    Toggle,
    All,
    Clear,
}

impl ListKeys {
    /// The move `code` with `modifiers` is bound to, and whether it extends the marks: a press
    /// matching no move exactly, but one bound to a non-character key once Shift is taken away.
    pub(crate) fn movement(&self, code: KeyCode, modifiers: KeyModifiers) -> Option<(Move, bool)> {
        if let Some(found) = self.exact_move(code, modifiers) {
            return Some((found, false));
        }
        if modifiers.contains(KeyModifiers::SHIFT) && !matches!(code, KeyCode::Char(_)) {
            return self
                .exact_move(code, modifiers.without(KeyModifiers::SHIFT))
                .map(|found| (found, true));
        }
        None
    }

    fn exact_move(&self, code: KeyCode, modifiers: KeyModifiers) -> Option<Move> {
        [
            (&self.up, Move::Up),
            (&self.down, Move::Down),
            (&self.page_up, Move::PageUp),
            (&self.page_down, Move::PageDown),
            (&self.half_page_up, Move::HalfPageUp),
            (&self.half_page_down, Move::HalfPageDown),
            (&self.first, Move::First),
            (&self.last, Move::Last),
        ]
        .into_iter()
        .find(|(bindings, _)| matches(bindings, code, modifiers))
        .map(|(_, found)| found)
    }

    /// The mark key `code` with `modifiers` is bound to.
    pub(crate) fn mark_key(&self, code: KeyCode, modifiers: KeyModifiers) -> Option<MarkKey> {
        [
            (&self.mark, MarkKey::Toggle),
            (&self.mark_all, MarkKey::All),
            (&self.clear_marks, MarkKey::Clear),
        ]
        .into_iter()
        .find(|(bindings, _)| matches(bindings, code, modifiers))
        .map(|(_, found)| found)
    }
}

/// Whether any of `bindings` matches a press of `code` with `modifiers`.
pub(crate) fn matches(bindings: &[KeyBinding], code: KeyCode, modifiers: KeyModifiers) -> bool {
    bindings.iter().any(|&(bound, held)| {
        bound == code
            && match code {
                KeyCode::Char(_) => {
                    held.without(KeyModifiers::SHIFT) == modifiers.without(KeyModifiers::SHIFT)
                }
                _ => held == modifiers,
            }
    })
}

/// The keys a collection acts on: its `keys` prop, else the nearest provided [`ListKeys`], else
/// the default. Called in the component body, where the context is in scope.
pub(crate) fn resolve(prop: Signal<Option<ListKeys>>) -> Derived<ListKeys> {
    let provided = use_context::<ListKeys>().unwrap_or_default();
    derived(move || prop.get().unwrap_or_else(|| provided.clone()))
}

/// The keys a suggestions list acts on: its `keys` prop, else the nearest provided
/// [`SuggestionKeys`], else the default. Called in the component body, where the context is in
/// scope.
pub(crate) fn resolve_suggestion_keys(
    prop: Signal<Option<SuggestionKeys>>,
) -> Derived<SuggestionKeys> {
    let provided = use_context::<SuggestionKeys>().unwrap_or_default();
    derived(move || prop.get().unwrap_or_else(|| provided.clone()))
}

#[cfg(test)]
mod tests {
    use tuidom::event::{KeyCode, KeyModifiers};

    use super::{ListKeys, MarkKey, Move};

    const SHIFT: KeyModifiers = KeyModifiers::SHIFT;
    const CONTROL: KeyModifiers = KeyModifiers::CONTROL;

    fn plain() -> KeyModifiers {
        KeyModifiers::empty()
    }

    #[test]
    fn a_binding_needs_exactly_its_modifiers() {
        let keys = ListKeys::default();
        assert_eq!(
            keys.movement(KeyCode::Down, plain()),
            Some((Move::Down, false))
        );
        assert_eq!(keys.movement(KeyCode::Down, CONTROL), None);
        assert_eq!(
            keys.mark_key(KeyCode::Char('a'), CONTROL),
            Some(MarkKey::All)
        );
        assert_eq!(keys.mark_key(KeyCode::Char('a'), plain()), None);
    }

    #[test]
    fn a_character_binding_ignores_shift() {
        let keys = ListKeys {
            last: vec![(KeyCode::Char('G'), plain())],
            ..ListKeys::default()
        };
        assert_eq!(
            keys.movement(KeyCode::Char('G'), SHIFT),
            Some((Move::Last, false))
        );
        assert_eq!(
            keys.movement(KeyCode::Char('G'), plain()),
            Some((Move::Last, false))
        );
        assert_eq!(keys.movement(KeyCode::Char('g'), plain()), None);
    }

    #[test]
    fn shift_on_a_move_extends_unless_a_binding_takes_it_exactly() {
        let keys = ListKeys::default();
        assert_eq!(keys.movement(KeyCode::End, SHIFT), Some((Move::Last, true)));

        let keys = ListKeys {
            first: vec![(KeyCode::End, SHIFT)],
            ..ListKeys::default()
        };
        assert_eq!(
            keys.movement(KeyCode::End, SHIFT),
            Some((Move::First, false))
        );
    }

    #[test]
    fn half_a_page_is_at_least_a_row() {
        assert_eq!(Move::HalfPageDown.apply(0, 20, 5), Some(2));
        assert_eq!(Move::HalfPageDown.apply(0, 20, 1), Some(1));
        assert_eq!(Move::HalfPageUp.apply(1, 20, 6), Some(0));
        assert_eq!(Move::Down.apply(20, 20, 5), None);
    }
}
