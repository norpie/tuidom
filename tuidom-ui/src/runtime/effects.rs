//! `effect` — a side effect that reruns when its reactive dependencies change.

use std::cell::RefCell;
use std::sync::Arc;

use super::{
    BATCH_DEPTH, Kind, Owner, PENDING, SlotId, State, contain, detach_sources, flush, insert,
    orphaned, resolve_check, rt, scope::dispose_scope, with_observer, with_owner,
};

thread_local! {
    /// The effects whose bodies are running on this thread, innermost last, each with whether a
    /// run of it was asked for meanwhile.
    static RUNNING: RefCell<Vec<(SlotId, bool)>> = const { RefCell::new(Vec::new()) };
}

/// An entry of [`RUNNING`]. Dropping it queues the effect again if a run was asked for: it is
/// still marked stale, so no later write would queue it.
struct Running(SlotId);

impl Running {
    fn enter(id: SlotId) -> Running {
        RUNNING.with(|r| r.borrow_mut().push((id, false)));
        Running(id)
    }

    fn rerun(&self) -> bool {
        RUNNING.with(|r| r.borrow().last().is_some_and(|(_, rerun)| *rerun))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if self.rerun() {
            PENDING.with(|p| p.borrow_mut().push(self.0));
        }
        RUNNING.with(|r| {
            r.borrow_mut().pop();
        });
    }
}

/// Whether `id` is running on this thread, in which case it is noted to run again.
fn defer_if_running(id: SlotId) -> bool {
    RUNNING.with(|r| {
        let mut r = r.borrow_mut();
        let running = r.iter_mut().find(|(running, _)| *running == id);
        running.map(|(_, rerun)| *rerun = true).is_some()
    })
}

/// Register a side effect. It runs once immediately — tracking whatever signals and deriveds
/// it reads — and reruns whenever any of them changes.
///
/// Dependencies are discovered by reading, not declared, and re-collected on every run: an
/// effect that stops reading a signal (because a branch changed) stops depending on it.
///
/// The effect is owned by the current [`Scope`](super::Scope), if one is open, and stops
/// when that scope is disposed.
///
/// Each run has a scope of its own: the signals, effects, cleanups, context and tasks a run
/// creates are disposed before the next run, and with the effect. An effect that writes what it
/// reads runs again after the current run ends, never inside it.
///
/// A panic in a run is logged and caught. The effect stays subscribed to what that run read
/// before the panic, and runs again when one of those changes.
pub fn effect<F: Fn() + Send + Sync + 'static>(f: F) {
    let run: Arc<dyn Fn() + Send + Sync> = Arc::new(f);
    let id = insert(Kind::Effect {
        run,
        state: State::Dirty,
        scope: None,
    });
    run_effect(id);
}

/// Run one stale effect: settle a `Check` by refreshing the deriveds it read, then, if it is
/// `Dirty`, detach its old dependencies, dispose what its last run created, install it as the
/// observer and owner, and invoke its body with the lock released so the body's reads re-track
/// and its writes can flush.
pub(super) fn run_effect(id: SlotId) {
    if defer_if_running(id) {
        return;
    }
    if orphaned(&rt().read(), id) || resolve_check(id) != Some(State::Dirty) {
        return;
    }
    let (run, last_scope) = {
        let mut w = rt().write();
        if orphaned(&w, id) {
            return;
        }
        let taken = {
            let Some(node) = w.nodes.get_mut(&id) else {
                return;
            };
            match &mut node.kind {
                Kind::Effect { run, state, scope } if *state == State::Dirty => {
                    *state = State::Clean;
                    (run.clone(), scope.take())
                }
                _ => return,
            }
        };
        detach_sources(&mut w, id);
        taken
    };

    if let Some(last_scope) = last_scope {
        dispose_scope(last_scope);
        // A cleanup may have disposed the effect.
        let r = rt().read();
        if !r.nodes.contains_key(&id) || orphaned(&r, id) {
            return;
        }
    }

    let running = Running::enter(id);
    with_owner(Owner::Effect(id), || {
        with_observer(Some(id), || contain("an effect", move || (run)()))
    });
    let rerun = running.rerun();
    drop(running);
    if rerun && BATCH_DEPTH.with(|d| d.get()) == 0 {
        flush();
    }
}
