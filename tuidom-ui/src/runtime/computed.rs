//! `Derived<T>` — a memoized computation over other reactive values.

use std::marker::PhantomData;
use std::sync::Arc;

use super::{
    ArcAny, Kind, SlotId, State, detach_sources, insert, mark_subscribers_changed, resolve_check,
    rt, track, with_observer,
};

/// A `Copy`, `Send + Sync` handle to a memoized computation.
///
/// A derived recomputes lazily: it stays stale after a dependency changes and recomputes on
/// the next read, not on the write. A recompute that yields a value equal to the old one keeps
/// the old one and reruns nothing that reads the derived. Reading it subscribes the running computation to the
/// derived itself — never to the derived's own dependencies — so a change confined to one
/// input propagates at the derived's granularity.
pub struct Derived<T> {
    id: SlotId,
    _marker: PhantomData<fn() -> T>,
}

impl<T> Clone for Derived<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Derived<T> {}

/// Create a memoized derived value from a computation over other signals and deriveds.
///
/// The closure is not run now — it runs on the first read, and again after any dependency it
/// read has changed. Readers rerun only when a recompute yields a value unequal to the old one,
/// which is what the `PartialEq` bound is for.
pub fn derived<T, F>(compute: F) -> Derived<T>
where
    T: PartialEq + Send + Sync + 'static,
    F: Fn() -> T + Send + Sync + 'static,
{
    let compute: Arc<dyn Fn() -> ArcAny + Send + Sync> =
        Arc::new(move || Arc::new(compute()) as ArcAny);
    let id = insert(Kind::Derived {
        value: None,
        compute,
        eq: boxed_eq::<T>,
        state: State::Dirty,
    });
    Derived {
        id,
        _marker: PhantomData,
    }
}

fn boxed_eq<T: PartialEq + 'static>(a: &ArcAny, b: &ArcAny) -> bool {
    match (a.downcast_ref::<T>(), b.downcast_ref::<T>()) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

/// Bring `id` up to date: settle a `Check` by refreshing its sources, and recompute if that or a
/// direct write left it `Dirty`, or it has never been computed. Runs the compute closure with
/// the lock released and with `id` installed as the observer, so its reads become its fresh
/// source set. A new value unequal to the old one moves the subscribers waiting on a check to
/// `Dirty`; an equal one is dropped, keeping the old.
pub(super) fn ensure_fresh(id: SlotId) {
    let computed = {
        let guard = rt().read();
        match guard.nodes.get(&id).map(|n| &n.kind) {
            Some(Kind::Derived { value, state, .. }) => value.is_some() && *state != State::Dirty,
            _ => return,
        }
    };
    if computed && resolve_check(id) != Some(State::Dirty) {
        return;
    }

    // Detach old sources and mark it clean before recomputing, so reads during the compute
    // rebuild the source set from scratch and a write racing in marks it stale again.
    let compute = {
        let mut w = rt().write();
        let Some(node) = w.nodes.get_mut(&id) else {
            return;
        };
        let Kind::Derived { compute, state, .. } = &mut node.kind else {
            return;
        };
        *state = State::Clean;
        let compute = compute.clone();
        detach_sources(&mut w, id);
        compute
    };

    let new = with_observer(Some(id), || (compute)());

    // The comparison runs under the lock, as `Signal::set`'s does: a `PartialEq` must not
    // touch a signal.
    let mut w = rt().write();
    let mut discard = Some(new);
    let mut changed = false;
    if let Some(Kind::Derived { value, eq, .. }) = w.nodes.get_mut(&id).map(|n| &mut n.kind)
        && let Some(new) = &discard
        && value.as_ref().is_none_or(|old| !eq(old, new))
    {
        std::mem::swap(value, &mut discard);
        changed = true;
    }
    if changed {
        mark_subscribers_changed(&mut w, id);
    }
    drop(w);
    // Whichever value lost, dropped with the lock released.
    drop(discard);
}

impl<T: 'static> Derived<T> {
    /// Read via a projection without cloning, returning `None` if the derived has been
    /// disposed.
    ///
    /// The projection runs with the runtime unlocked, on the value the derived held when the
    /// read began, so it may read and write signals and deriveds, this one included.
    pub fn try_with<R>(&self, f: impl FnOnce(&T) -> R) -> Option<R> {
        let value = self.read()?;
        value.downcast_ref::<T>().map(f)
    }

    /// Subscribe the running computation, recompute if stale, and clone the value out, or
    /// `None` if the derived has been disposed.
    fn read(&self) -> Option<ArcAny> {
        track(self.id);
        ensure_fresh(self.id);
        let guard = rt().read();
        match guard.nodes.get(&self.id).map(|n| &n.kind) {
            Some(Kind::Derived {
                value: Some(value), ..
            }) => Some(value.clone()),
            _ => None,
        }
    }

    /// Clone the current value, or `None` if the derived has been disposed.
    pub fn try_get(&self) -> Option<T>
    where
        T: Clone,
    {
        self.try_with(T::clone)
    }
}

impl<T: Default + 'static> Derived<T> {
    /// Recompute if stale, then read via a projection without cloning the whole value,
    /// subscribing the running computation to this derived.
    ///
    /// If the derived has been disposed the closure sees `T::default()` and a warning is
    /// logged. The closure may touch signals, as in [`try_with`](Self::try_with).
    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        if let Some(value) = self.read()
            && let Some(v) = value.downcast_ref::<T>()
        {
            return f(v);
        }
        tracing::warn!("read of a disposed derived; falling back to Default");
        f(&T::default())
    }
}

impl<T: Clone + Default + 'static> Derived<T> {
    /// Recompute if stale, then clone the value, subscribing the running computation to this
    /// derived. Falls back to `T::default()` (and logs) if it has been disposed.
    pub fn get(&self) -> T {
        self.with(T::clone)
    }
}
