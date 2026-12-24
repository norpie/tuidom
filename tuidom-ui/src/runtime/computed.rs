//! `Derived<T>` — a memoized computation over other reactive values.

use std::fmt;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

use super::{
    ArcAny, Computing, Inner, Kind, MAX_CHECK_ROUNDS, Owner, SlotId, State, contain,
    detach_sources, insert, mark_subscribers_changed, resolve_check, rt, track, track_in, tracking,
    untracked, with_observer, with_owner,
};

/// Signalled when a compute another thread waits for ends. A waiter holds the mutex from before
/// it marks the compute as awaited until it sleeps, and the compute passes through it before
/// notifying, so the notification cannot fall in between.
static COMPUTE_DONE: Mutex<()> = Mutex::new(());
static COMPUTE_CV: Condvar = Condvar::new();

/// A `Copy`, `Send + Sync` handle to a memoized computation.
///
/// A derived recomputes lazily: it stays stale after a dependency changes and recomputes on
/// the next read, not on the write. A recompute that yields a value equal to the old one keeps
/// the old one and reruns nothing that reads the derived. Reading it subscribes the running computation to the
/// derived itself — never to the derived's own dependencies — so a change confined to one
/// input propagates at the derived's granularity.
///
/// One thread computes a derived at a time, and a read on another thread waits for it to
/// finish. Two threads can therefore deadlock if each computes a derived, or updates a signal,
/// that the other's compute closure reads; keep such nesting to a consistent order across
/// threads. A derived read from inside its own compute, on the same thread, does not wait: it
/// sees the value it had.
///
/// Two handles are equal when they name the same derived, whatever its value, so a prop holding a
/// derived, such as an `Option<Derived<T>>`, can be kept in sync like any other.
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

impl<T> PartialEq for Derived<T> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl<T> Eq for Derived<T> {}

impl<T> Hash for Derived<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

impl<T> fmt::Debug for Derived<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Derived({})", self.id.0)
    }
}

/// Create a memoized derived value from a computation over other signals and deriveds.
///
/// The closure is not run now — it runs on the first read, and again after any dependency it
/// read has changed. Readers rerun only when a recompute yields a value unequal to the old one,
/// which is what the `PartialEq` bound is for.
///
/// What the closure creates belongs to the scope the derived was created in, not to one compute
/// or to whoever reads it, since an equal recompute keeps the old value and the handles in it.
///
/// `T`'s `PartialEq` must not read or write signals. A derived compares with the runtime
/// unlocked, but the same value in a signal is compared under its lock.
///
/// A panic in the closure or the comparison is logged and caught. The derived keeps its old
/// value and computes again when something it read before the panic changes. One that has never
/// had a value computes again on each read, and has none meanwhile.
#[must_use = "a derived computes only when read through the returned handle"]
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
///
/// While another thread computes `id`, waits for it to finish first.
pub(super) fn ensure_fresh(id: SlotId) {
    let (compute, owner, outermost) = loop {
        wait_for_compute(id);
        let computed = {
            let guard = rt().read();
            match guard.nodes.get(&id).map(|n| &n.kind) {
                Some(Kind::Derived { value, state, .. }) => {
                    value.is_some() && *state != State::Dirty
                }
                _ => return,
            }
        };
        if computed && resolve_check(id) != Some(State::Dirty) {
            if computing_elsewhere(&rt().read(), id) {
                continue;
            }
            return;
        }

        // Detach old sources and mark it clean before recomputing, so reads during the compute
        // rebuild the source set from scratch and a write racing in marks it stale again.
        let mut w = rt().write();
        if computing_elsewhere(&w, id) {
            continue;
        }
        let Some(node) = w.nodes.get_mut(&id) else {
            return;
        };
        let owner = node.scope.map_or(Owner::Nothing, Owner::Scope);
        let Kind::Derived {
            value,
            compute,
            state,
            ..
        } = &mut node.kind
        else {
            return;
        };
        if value.is_some() && *state != State::Dirty {
            continue;
        }
        *state = State::Clean;
        let compute = compute.clone();
        detach_sources(&mut w, id);
        let outermost = !w.computing.contains_key(&id);
        if outermost {
            let thread = thread::current().id();
            let awaited = false;
            w.computing.insert(id, Computing { thread, awaited });
        }
        break (compute, owner, outermost);
    };
    let claim = outermost.then(|| Claim(id));

    // A panic leaves the old value, `Clean` and subscribed to what it read before it.
    let computed = contain("a derived", || {
        with_owner(owner, || with_observer(Some(id), || (compute)()))
    });
    let Some(new) = computed else {
        return;
    };

    // Compared with the lock released, since `PartialEq` is user code. The claim keeps other
    // threads from replacing the old value meanwhile.
    let previous = match rt().read().nodes.get(&id).map(|n| &n.kind) {
        Some(Kind::Derived { value, eq, .. }) => Some((value.clone(), *eq)),
        _ => None,
    };
    let changed = previous.as_ref().is_some_and(|(old, eq)| {
        old.as_ref().is_none_or(|old| {
            contain("a derived's comparison", || untracked(|| !eq(old, &new))).unwrap_or(false)
        })
    });

    let mut discard = Some(new);
    if changed {
        let mut w = rt().write();
        if let Some(Kind::Derived { value, .. }) = w.nodes.get_mut(&id).map(|n| &mut n.kind) {
            std::mem::swap(value, &mut discard);
            mark_subscribers_changed(&mut w, id);
        }
    }
    drop(claim);
    // Whichever value lost, dropped with the lock released.
    drop(previous);
    drop(discard);
}

/// Whether a thread other than this one is computing `id`.
pub(super) fn computing_elsewhere(w: &Inner, id: SlotId) -> bool {
    w.computing
        .get(&id)
        .is_some_and(|c| c.thread != thread::current().id())
}

/// Wait until no other thread is computing `id`.
fn wait_for_compute(id: SlotId) {
    if !computing_elsewhere(&rt().read(), id) {
        return;
    }
    let mut done = COMPUTE_DONE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    loop {
        {
            let mut w = rt().write();
            match w.computing.get_mut(&id) {
                Some(c) if c.thread != thread::current().id() => c.awaited = true,
                _ => return,
            }
        }
        done = COMPUTE_CV
            .wait(done)
            .unwrap_or_else(|poisoned| poisoned.into_inner());
    }
}

/// This thread's mark that it is computing a derived, removed however the compute ends.
struct Claim(SlotId);

impl Drop for Claim {
    fn drop(&mut self) {
        let removed = rt().write().computing.remove(&self.0);
        if removed.is_some_and(|c| c.awaited) {
            drop(
                COMPUTE_DONE
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner()),
            );
            COMPUTE_CV.notify_all();
        }
    }
}

impl<T: 'static> Derived<T> {
    /// Read via a projection without cloning, returning `None` if the derived has been
    /// disposed, or has no value because its compute panicked.
    ///
    /// The projection runs with the runtime unlocked, on the value the derived held when the
    /// read began, so it may read and write signals and deriveds, this one included.
    pub fn try_with<R>(&self, f: impl FnOnce(&T) -> R) -> Option<R> {
        let value = self.read()?;
        value.downcast_ref::<T>().map(f)
    }

    /// Subscribe the running computation, recompute if stale, and clone the value out, or
    /// `None` if there is none.
    ///
    /// Subscribes under the lock that finds the value settled. Were the reader subscribed before
    /// the compute, a write from another thread during it would mark the reader stale, and the
    /// compute's new value would then rerun it although that is the value it goes on to read.
    fn read(&self) -> Option<ArcAny> {
        if tracking() {
            for _ in 0..MAX_CHECK_ROUNDS {
                ensure_fresh(self.id);
                let mut w = rt().write();
                let value = match w.nodes.get(&self.id).map(|n| &n.kind) {
                    Some(Kind::Derived { value, state, .. }) => {
                        if *state != State::Clean || computing_elsewhere(&w, self.id) {
                            continue;
                        }
                        value.clone()
                    }
                    _ => return None,
                };
                track_in(&mut w, self.id);
                return value;
            }
        }
        // Subscribed first here, so that a write after the refresh still reaches the reader.
        track(self.id);
        self.read_untracked()
    }

    /// Recompute if stale and clone the value out, subscribing nothing.
    fn read_untracked(&self) -> Option<ArcAny> {
        ensure_fresh(self.id);
        let guard = rt().read();
        match guard.nodes.get(&self.id).map(|n| &n.kind) {
            Some(Kind::Derived {
                value: Some(value), ..
            }) => Some(value.clone()),
            _ => None,
        }
    }

    /// Clone the current value, or `None` as [`try_with`](Self::try_with) does.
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
    /// If the derived has no value, as when [`try_with`](Self::try_with) returns `None`, the
    /// closure sees `T::default()` and a warning is logged. The closure may touch signals, as in
    /// [`try_with`](Self::try_with).
    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        Self::project(self.read(), f)
    }

    /// [`with`](Self::with) without subscribing the running computation to this derived.
    ///
    /// A stale derived still recomputes, and signals the closure reads subscribe as usual.
    pub fn with_untracked<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        Self::project(self.read_untracked(), f)
    }

    fn project<R>(value: Option<ArcAny>, f: impl FnOnce(&T) -> R) -> R {
        if let Some(value) = value
            && let Some(v) = value.downcast_ref::<T>()
        {
            return f(v);
        }
        tracing::warn!("read of a derived with no value; falling back to Default");
        f(&T::default())
    }
}

impl<T: Clone + Default + 'static> Derived<T> {
    /// Recompute if stale, then clone the value, subscribing the running computation to this
    /// derived. Falls back to `T::default()` (and logs) if it has no value.
    pub fn get(&self) -> T {
        self.with(T::clone)
    }

    /// [`get`](Self::get) without subscribing the running computation to this derived.
    pub fn get_untracked(&self) -> T {
        self.with_untracked(T::clone)
    }
}
