//! `Signal<T>` — a writable source of truth, and its read/write API.

use std::marker::PhantomData;
use std::ops::Deref;
use std::sync::{Condvar, Mutex};
use std::thread;

use super::{BoxAny, Inner, Kind, SlotId, insert, rt, schedule, track};

/// Signalled whenever an `update` puts its value back. The mutex guards nothing; a waiter
/// holds it from checking the `updating` mark until it sleeps, so the notify cannot fall into
/// the gap between them.
static UPDATE_DONE: Mutex<()> = Mutex::new(());
static UPDATE_CV: Condvar = Condvar::new();

/// Whether a thread other than this one has `id`'s value out for an `update`.
fn updated_elsewhere(w: &Inner, id: SlotId) -> bool {
    w.updating
        .get(&id)
        .is_some_and(|owner| *owner != thread::current().id())
}

/// Take the runtime lock with `acquire` once none of `ids` is being updated by another thread,
/// waiting for those updates to finish. The current thread's own update does not count: waiting
/// on it would never end, so a read from inside its closure sees the placeholder as before.
fn settled<G: Deref<Target = Inner>>(ids: &[SlotId], acquire: impl Fn() -> G) -> G {
    let guard = acquire();
    if !ids.iter().any(|id| updated_elsewhere(&guard, *id)) {
        return guard;
    }
    drop(guard);
    let mut done = UPDATE_DONE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    loop {
        let guard = acquire();
        if !ids.iter().any(|id| updated_elsewhere(&guard, *id)) {
            return guard;
        }
        drop(guard);
        done = UPDATE_CV
            .wait(done)
            .unwrap_or_else(|poisoned| poisoned.into_inner());
    }
}

/// Return an `update`'s value to its slot and wake whoever waits on it, returning the
/// signal's subscribers, or `None` if it was disposed meanwhile.
fn put_back(id: SlotId, value: BoxAny) -> Option<Vec<SlotId>> {
    let subs = {
        let mut w = rt().write();
        w.updating.remove(&id);
        match w.nodes.get_mut(&id) {
            Some(node) => match &mut node.kind {
                Kind::Signal { value: slot } => {
                    *slot = value;
                    Some(node.subscribers.iter().copied().collect::<Vec<_>>())
                }
                _ => None,
            },
            None => None,
        }
    };
    drop(
        UPDATE_DONE
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()),
    );
    UPDATE_CV.notify_all();
    subs
}

/// A `Copy`, `Send + Sync` handle to a reactive value.
///
/// The handle is an index, not the value — copying it is free, and it can be captured in as
/// many closures as needed without the `Arc::clone` prelude that dominates other Rust signal
/// libraries. The value lives in the runtime arena, keyed by this handle.
///
/// Reading inside a [`derived`](super::derived) or [`effect`](super::effect) subscribes that
/// computation to this signal automatically; writing reruns whatever subscribed.
///
/// Two handles are equal when they name the same signal, whatever its value, so a prop holding a
/// signal, such as an `Option<Signal<T>>`, can be kept in sync like any other.
pub struct Signal<T> {
    id: SlotId,
    // `fn() -> T` keeps the handle `Send + Sync + Copy` regardless of `T`, while still
    // carrying `T` for the typed API.
    _marker: PhantomData<fn() -> T>,
}

impl<T> Clone for Signal<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Signal<T> {}

impl<T> PartialEq for Signal<T> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl<T> Eq for Signal<T> {}

/// Create a writable signal holding `value`.
pub fn state<T: Send + Sync + 'static>(value: T) -> Signal<T> {
    let id = insert(Kind::Signal {
        value: Box::new(value),
    });
    Signal {
        id,
        _marker: PhantomData,
    }
}

impl<T: 'static> Signal<T> {
    /// Read via a projection without cloning the whole value, returning `None` if the signal
    /// has been disposed.
    ///
    /// The closure runs while the arena's read lock is held, so it **must not read or write
    /// any signal** — doing so reenters the single runtime lock and deadlocks. Keep it to a
    /// pure projection of the value.
    pub fn try_with<R>(&self, f: impl FnOnce(&T) -> R) -> Option<R> {
        track(self.id);
        let guard = settled(&[self.id], || rt().read());
        match guard.nodes.get(&self.id).map(|n| &n.kind) {
            Some(Kind::Signal { value }) => value.downcast_ref::<T>().map(f),
            _ => None,
        }
    }

    /// Clone the current value, or `None` if the signal has been disposed.
    pub fn try_get(&self) -> Option<T>
    where
        T: Clone,
    {
        self.try_with(T::clone)
    }
}

impl<T: Default + 'static> Signal<T> {
    /// Read via a projection without cloning the whole value.
    ///
    /// If the signal has been disposed the closure sees `T::default()` and a warning is
    /// logged. The same lock discipline as [`try_with`](Self::try_with) applies: the closure
    /// must not touch any signal.
    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        track(self.id);
        let guard = settled(&[self.id], || rt().read());
        if let Some(Kind::Signal { value }) = guard.nodes.get(&self.id).map(|n| &n.kind)
            && let Some(v) = value.downcast_ref::<T>()
        {
            return f(v);
        }
        drop(guard);
        tracing::warn!("read of a disposed signal; falling back to Default");
        f(&T::default())
    }
}

impl<T: Clone + Default + 'static> Signal<T> {
    /// Clone the current value, subscribing the running computation to this signal.
    ///
    /// Falls back to `T::default()` (and logs) if the signal has been disposed.
    pub fn get(&self) -> T {
        self.with(T::clone)
    }
}

impl<T: PartialEq + Send + Sync + 'static> Signal<T> {
    /// Replace the value, rerunning subscribers — unless the new value is equal to the old,
    /// in which case nothing happens at all (no write, no rerun), mirroring the engine's
    /// `set_text_content`.
    ///
    /// A `set` on a disposed signal is a silent no-op.
    pub fn set(&self, value: T) {
        let subs = {
            let mut w = settled(&[self.id], || rt().write());
            match w.nodes.get_mut(&self.id) {
                Some(node) => match &mut node.kind {
                    Kind::Signal { value: slot } => {
                        let unchanged = slot.downcast_ref::<T>().is_some_and(|cur| *cur == value);
                        if unchanged {
                            None
                        } else {
                            let boxed: BoxAny = Box::new(value);
                            *slot = boxed;
                            Some(node.subscribers.iter().copied().collect::<Vec<_>>())
                        }
                    }
                    _ => None,
                },
                None => None,
            }
        };
        if let Some(subs) = subs {
            schedule(subs);
        }
    }
}

impl<T: 'static> Signal<T> {
    /// Move `source`'s value into this signal, leaving this signal's old value in `source`, and
    /// rerun this signal's subscribers. Nothing moves when `unchanged` says the two values are
    /// the same, or when either signal has been disposed. `source`'s subscribers are not rerun.
    pub(crate) fn take_from(&self, source: Signal<T>, unchanged: impl FnOnce(&T, &T) -> bool) {
        let subs = {
            let mut w = settled(&[source.id, self.id], || rt().write());
            let incoming = match w.nodes.get_mut(&source.id).map(|n| &mut n.kind) {
                Some(Kind::Signal { value }) => {
                    let placeholder: BoxAny = Box::new(());
                    std::mem::replace(value, placeholder)
                }
                _ => return,
            };
            let (returned, subs) = match w.nodes.get_mut(&self.id) {
                Some(node) => match &mut node.kind {
                    Kind::Signal { value } => {
                        let same = match (value.downcast_ref::<T>(), incoming.downcast_ref::<T>()) {
                            (Some(current), Some(next)) => unchanged(current, next),
                            _ => true,
                        };
                        if same {
                            (incoming, None)
                        } else {
                            let old = std::mem::replace(value, incoming);
                            (
                                old,
                                Some(node.subscribers.iter().copied().collect::<Vec<_>>()),
                            )
                        }
                    }
                    _ => (incoming, None),
                },
                None => (incoming, None),
            };
            if let Some(Kind::Signal { value }) = w.nodes.get_mut(&source.id).map(|n| &mut n.kind) {
                *value = returned;
            }
            subs
        };
        if let Some(subs) = subs {
            schedule(subs);
        }
    }
}

impl<T: Send + Sync + 'static> Signal<T> {
    /// Mutate the value in place, then rerun subscribers.
    ///
    /// Unlike [`set`](Self::set) there is no equality skip — a mutation is assumed to change
    /// the value, since the old one is never cloned to compare. The closure runs with the
    /// lock released, so it may read other signals; a mutation on a disposed signal is a
    /// silent no-op.
    ///
    /// While the closure runs, another thread's read or write of this signal waits for it to
    /// finish, so concurrent updates all apply, one after another. Two threads can therefore
    /// deadlock if each updates a signal while its closure touches the one the other is
    /// updating; keep closures that read other signals to a consistent order across threads.
    /// The same signal read or written from inside its own closure, on the same thread, does not
    /// wait: it sees the value as disposed.
    pub fn update(&self, f: impl FnOnce(&mut T)) {
        // Take the value out under the lock, mutate it unlocked, then put it back — so the
        // user closure never runs while the runtime lock is held.
        let taken: Option<Box<T>> = {
            let mut w = settled(&[self.id], || rt().write());
            let taken = match w.nodes.get_mut(&self.id) {
                Some(node) => match &mut node.kind {
                    Kind::Signal { value } => {
                        let placeholder: BoxAny = Box::new(());
                        let old = std::mem::replace(value, placeholder);
                        old.downcast::<T>().ok()
                    }
                    _ => None,
                },
                None => None,
            };
            if taken.is_some() {
                w.updating.insert(self.id, thread::current().id());
            }
            taken
        };

        let Some(boxed) = taken else {
            tracing::warn!("update on a disposed signal; ignored");
            return;
        };
        // A panicking closure still gets its value put back, as far as it got, so the signal
        // keeps holding a `T`. Subscribers are not told, since that would run them mid-unwind.
        let mut taken = PutBack {
            id: self.id,
            value: Some(boxed),
        };
        if let Some(value) = taken.value.as_mut() {
            f(value);
        }
        let Some(boxed) = taken.value.take() else {
            return;
        };
        if let Some(subs) = put_back(self.id, boxed) {
            schedule(subs);
        }
    }
}

/// The value [`Signal::update`] took out, returned to its slot if the closure unwinds.
struct PutBack<T: Send + Sync + 'static> {
    id: SlotId,
    value: Option<Box<T>>,
}

impl<T: Send + Sync + 'static> Drop for PutBack<T> {
    fn drop(&mut self) {
        if let Some(boxed) = self.value.take() {
            put_back(self.id, boxed);
        }
    }
}

macro_rules! op_assign {
    ($assign:ident, $method:ident, $op_trait:ident, $op:tt) => {
        impl<T> ::core::ops::$assign<T> for Signal<T>
        where
            T: ::core::ops::$op_trait<Output = T> + Clone + PartialEq + Send + Sync + 'static,
        {
            fn $method(&mut self, rhs: T) {
                if let Some(cur) = self.try_get() {
                    self.set(cur $op rhs);
                }
            }
        }
    };
}

op_assign!(AddAssign, add_assign, Add, +);
op_assign!(SubAssign, sub_assign, Sub, -);
op_assign!(MulAssign, mul_assign, Mul, *);
op_assign!(DivAssign, div_assign, Div, /);
op_assign!(RemAssign, rem_assign, Rem, %);
op_assign!(BitAndAssign, bitand_assign, BitAnd, &);
op_assign!(BitOrAssign, bitor_assign, BitOr, |);
op_assign!(BitXorAssign, bitxor_assign, BitXor, ^);
