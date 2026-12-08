//! `effect` — a side effect that reruns when its reactive dependencies change.

use std::sync::Arc;

use super::{
    Kind, SlotId, State, detach_sources, insert, orphaned, resolve_check, rt, with_observer,
};

/// Register a side effect. It runs once immediately — tracking whatever signals and deriveds
/// it reads — and reruns whenever any of them changes.
///
/// Dependencies are discovered by reading, not declared, and re-collected on every run: an
/// effect that stops reading a signal (because a branch changed) stops depending on it.
///
/// The effect is owned by the current [`Scope`](super::Scope), if one is open, and stops
/// when that scope is disposed.
pub fn effect<F: Fn() + Send + Sync + 'static>(f: F) {
    let run: Arc<dyn Fn() + Send + Sync> = Arc::new(f);
    let id = insert(Kind::Effect {
        run,
        state: State::Dirty,
    });
    run_effect(id);
}

/// Run one stale effect: settle a `Check` by refreshing the deriveds it read, then, if it is
/// `Dirty`, detach its old dependencies, install it as the observer, and invoke its body with
/// the lock released so the body's reads re-track and its writes can flush.
pub(super) fn run_effect(id: SlotId) {
    if orphaned(&rt().read(), id) || resolve_check(id) != Some(State::Dirty) {
        return;
    }
    let run = {
        let mut w = rt().write();
        if orphaned(&w, id) {
            return;
        }
        let run = {
            let Some(node) = w.nodes.get_mut(&id) else {
                return;
            };
            match &mut node.kind {
                Kind::Effect { run, state } if *state == State::Dirty => {
                    *state = State::Clean;
                    run.clone()
                }
                _ => return,
            }
        };
        detach_sources(&mut w, id);
        run
    };

    with_observer(Some(id), || (run)());
}
