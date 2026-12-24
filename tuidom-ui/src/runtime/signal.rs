//! `Signal<T>` — a writable source of truth, and its read/write API.

use std::cell::RefCell;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;
use std::mem;
use std::ops::Deref;
use std::sync::atomic::{AtomicUsize, Ordering, fence};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

use super::{ArcAny, Inner, Kind, Node, SlotId, Updating, insert, rt, schedule, track};

/// Signalled whenever an `update` puts its value back. The mutex guards nothing; a waiter
/// holds it from checking the `updating` mark until it sleeps, so the notify cannot fall into
/// the gap between them.
static UPDATE_DONE: Mutex<()> = Mutex::new(());
static UPDATE_CV: Condvar = Condvar::new();

/// Signalled when a read of a signal ends while an `update` waits for reads to end. The same
/// discipline as [`UPDATE_DONE`].
static READ_DONE: Mutex<()> = Mutex::new(());
static READ_CV: Condvar = Condvar::new();
/// How many updates are waiting for reads to end, so a read ending with none waiting skips the
/// notify.
static READ_WAITERS: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// The signals this thread is inside a `with` closure of, innermost last.
    static READING: RefCell<Vec<SlotId>> = const { RefCell::new(Vec::new()) };
}

fn reading_here(id: SlotId) -> bool {
    READING.with(|r| r.borrow().contains(&id))
}

/// Whether a read or write of `id` on this thread has to wait for another thread's update.
///
/// Not while that update waits for this thread's own read of `id` to end: waiting here would
/// never end either, and the value is still in its slot. The current thread's own update does
/// not count for the same reason, so a read from inside its closure sees the placeholder.
fn blocked(w: &Inner, id: SlotId) -> bool {
    w.updating
        .get(&id)
        .is_some_and(|u| u.thread != thread::current().id() && (u.taken || !reading_here(id)))
}

/// Take the runtime lock with `acquire` once none of `ids` is [`blocked`], waiting for the
/// updates in the way to finish.
fn settled<G: Deref<Target = Inner>>(ids: &[SlotId], acquire: impl Fn() -> G) -> G {
    let guard = acquire();
    if !ids.iter().any(|id| blocked(&guard, *id)) {
        return guard;
    }
    drop(guard);
    let mut done = UPDATE_DONE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    loop {
        let guard = acquire();
        if !ids.iter().any(|id| blocked(&guard, *id)) {
            return guard;
        }
        drop(guard);
        done = UPDATE_CV
            .wait(done)
            .unwrap_or_else(|poisoned| poisoned.into_inner());
    }
}

fn notify_update_done() {
    drop(
        UPDATE_DONE
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()),
    );
    UPDATE_CV.notify_all();
}

/// Return an `update`'s value to its slot and wake whoever waits on it, returning the
/// signal's subscribers, or `None` if it was disposed meanwhile.
fn put_back(id: SlotId, value: ArcAny) -> Option<Vec<SlotId>> {
    // What a `set` from inside the update left in the slot, or the value of a disposed signal.
    let discard;
    let subs = {
        let mut w = rt().write();
        w.updating.remove(&id);
        match w.nodes.get_mut(&id) {
            Some(Node {
                kind: Kind::Signal { value: slot },
                subscribers,
                ..
            }) => {
                discard = mem::replace(slot, value);
                Some(subscribers.iter().copied().collect::<Vec<_>>())
            }
            _ => {
                discard = value;
                None
            }
        }
    };
    drop(discard);
    notify_update_done();
    subs
}

/// Wait until no read holds `id`'s value, then take it out of its slot, leaving a placeholder,
/// and mark the update as having taken it. `None`, with the claim dropped, if the signal was
/// disposed meanwhile.
fn take_unshared(id: SlotId) -> Option<ArcAny> {
    let mut done = READ_DONE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    READ_WAITERS.fetch_add(1, Ordering::SeqCst);
    // Pairs with the fence in `Read::drop`: either the read sees this waiter and notifies, or
    // this check sees its clone gone.
    fence(Ordering::SeqCst);
    let taken = loop {
        {
            let mut w = rt().write();
            match w.nodes.get_mut(&id).map(|n| &mut n.kind) {
                Some(Kind::Signal { value }) => {
                    if Arc::get_mut(value).is_some() {
                        let placeholder: ArcAny = Arc::new(());
                        let taken = mem::replace(value, placeholder);
                        if let Some(u) = w.updating.get_mut(&id) {
                            u.taken = true;
                        }
                        break Some(taken);
                    }
                }
                _ => {
                    w.updating.remove(&id);
                    break None;
                }
            }
        }
        done = READ_CV
            .wait(done)
            .unwrap_or_else(|poisoned| poisoned.into_inner());
    };
    READ_WAITERS.fetch_sub(1, Ordering::SeqCst);
    drop(done);
    if taken.is_none() {
        notify_update_done();
    }
    taken
}

/// A read of a signal in progress: a clone of its value, with the signal marked as read on
/// this thread until it is dropped.
struct Read {
    id: SlotId,
    value: Option<ArcAny>,
}

impl Read {
    fn new(id: SlotId, value: ArcAny) -> Self {
        READING.with(|r| r.borrow_mut().push(id));
        Self {
            id,
            value: Some(value),
        }
    }

    fn get<T: 'static>(&self) -> Option<&T> {
        self.value.as_ref()?.downcast_ref::<T>()
    }
}

impl Drop for Read {
    fn drop(&mut self) {
        drop(self.value.take());
        READING.with(|r| {
            let mut r = r.borrow_mut();
            if let Some(i) = r.iter().rposition(|id| *id == self.id) {
                r.remove(i);
            }
        });
        fence(Ordering::SeqCst);
        if READ_WAITERS.load(Ordering::SeqCst) > 0 {
            drop(
                READ_DONE
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner()),
            );
            READ_CV.notify_all();
        }
    }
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

impl<T> Hash for Signal<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

impl<T> fmt::Debug for Signal<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Signal({})", self.id.0)
    }
}

/// Create a writable signal holding `value`.
///
/// If `T` is `PartialEq`, its `eq` must not read or write signals:
/// [`set`](Signal::set) compares under the runtime's lock.
#[must_use = "the signal is reachable only through the returned handle"]
pub fn state<T: Send + Sync + 'static>(value: T) -> Signal<T> {
    let id = insert(Kind::Signal {
        value: Arc::new(value),
    });
    Signal {
        id,
        _marker: PhantomData,
    }
}

impl<T> Signal<T> {
    /// Subscribe the running computation and clone the value out, or `None` if the signal has
    /// been disposed.
    fn read(&self) -> Option<Read> {
        track(self.id);
        self.read_untracked()
    }

    fn read_untracked(&self) -> Option<Read> {
        let value = {
            let guard = settled(&[self.id], || rt().read());
            match guard.nodes.get(&self.id).map(|n| &n.kind) {
                Some(Kind::Signal { value }) => value.clone(),
                _ => return None,
            }
        };
        Some(Read::new(self.id, value))
    }
}

impl<T: 'static> Signal<T> {
    /// Read via a projection without cloning the whole value, returning `None` if the signal
    /// has been disposed.
    ///
    /// The closure runs with the runtime unlocked, on the value as it was when the read began,
    /// so it may read and write signals, this one included. Only an
    /// [`update`](Self::update) of this signal from inside the closure cannot run.
    pub fn try_with<R>(&self, f: impl FnOnce(&T) -> R) -> Option<R> {
        let read = self.read()?;
        read.get::<T>().map(f)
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
    /// logged. The closure may touch other signals, as in [`try_with`](Self::try_with).
    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        Self::project(self.read(), f)
    }

    /// [`with`](Self::with) without subscribing the running computation to this signal.
    ///
    /// Signals the closure reads subscribe as usual.
    pub fn with_untracked<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        Self::project(self.read_untracked(), f)
    }

    fn project<R>(read: Option<Read>, f: impl FnOnce(&T) -> R) -> R {
        if let Some(read) = read
            && let Some(v) = read.get::<T>()
        {
            return f(v);
        }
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

    /// [`get`](Self::get) without subscribing the running computation to this signal.
    pub fn get_untracked(&self) -> T {
        self.with_untracked(T::clone)
    }
}

impl<T: PartialEq + Send + Sync + 'static> Signal<T> {
    /// Replace the value, rerunning subscribers — unless the new value is equal to the old,
    /// in which case nothing happens at all (no write, no rerun), mirroring the engine's
    /// `set_text_content`.
    ///
    /// A read in progress keeps the value it began with. A `set` on a disposed signal is a
    /// silent no-op.
    ///
    /// The values are compared under the runtime's lock, so `T`'s `PartialEq` must not read or
    /// write signals: it would deadlock.
    pub fn set(&self, value: T) {
        let (subs, old) = {
            let mut w = settled(&[self.id], || rt().write());
            match w.nodes.get_mut(&self.id) {
                Some(node) => match &mut node.kind {
                    Kind::Signal { value: slot } => {
                        let unchanged = slot.downcast_ref::<T>().is_some_and(|cur| *cur == value);
                        if unchanged {
                            (None, None)
                        } else {
                            let old = mem::replace(slot, Arc::new(value));
                            (
                                Some(node.subscribers.iter().copied().collect::<Vec<_>>()),
                                Some(old),
                            )
                        }
                    }
                    _ => (None, None),
                },
                None => (None, None),
            }
        };
        drop(old);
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
            // A second handle to the value, so it stays in `source` until it has been compared:
            // an unwind out of `unchanged` then drops no value under the lock.
            let incoming = match w.nodes.get(&source.id).map(|n| &n.kind) {
                Some(Kind::Signal { value }) => value.clone(),
                _ => return,
            };
            let Some(node) = w.nodes.get_mut(&self.id) else {
                return;
            };
            let Kind::Signal { value } = &mut node.kind else {
                return;
            };
            let same = match (value.downcast_ref::<T>(), incoming.downcast_ref::<T>()) {
                (Some(current), Some(next)) => unchanged(current, next),
                _ => true,
            };
            if same {
                return;
            }
            let old = mem::replace(value, incoming);
            let subs: Vec<SlotId> = node.subscribers.iter().copied().collect();
            if let Some(Kind::Signal { value }) = w.nodes.get_mut(&source.id).map(|n| &mut n.kind) {
                *value = old;
            }
            subs
        };
        schedule(subs);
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
    /// The value is mutated where it is, so the update first waits for reads of this signal in
    /// progress on other threads to end; reads that begin after it, and writes, wait for it to
    /// finish, so concurrent updates all apply, one after another. Two threads can therefore
    /// deadlock if each updates a signal while it is reading, or its update closure touches,
    /// the one the other is updating; keep such nesting to a consistent order across threads.
    /// The same signal read or written from inside its own closure, on the same thread, does not
    /// wait: it sees the value as disposed. An update from inside a read of this same signal on
    /// the same thread could never have the value, so it logs an error and does nothing.
    pub fn update(&self, f: impl FnOnce(&mut T)) {
        if reading_here(self.id) {
            tracing::error!(
                "update of a signal from inside its own `with` on the same thread; ignored, \
                 since the read holds the value"
            );
            return;
        }
        let claimed = {
            let mut w = settled(&[self.id], || rt().write());
            let ours = w
                .updating
                .get(&self.id)
                .is_some_and(|u| u.thread == thread::current().id());
            let live = matches!(
                w.nodes.get(&self.id).map(|n| &n.kind),
                Some(Kind::Signal { value }) if value.is::<T>()
            );
            if live && !ours {
                w.updating.insert(
                    self.id,
                    Updating {
                        thread: thread::current().id(),
                        taken: false,
                    },
                );
            }
            live && !ours
        };
        let taken = if claimed {
            take_unshared(self.id)
        } else {
            None
        };
        let Some(value) = taken else {
            tracing::warn!("update on a disposed signal; ignored");
            return;
        };

        // A panicking closure still gets its value put back, as far as it got, so the signal
        // keeps holding a `T`. Subscribers are not told, since that would run them mid-unwind.
        let mut taken = PutBack {
            id: self.id,
            value: Some(value),
        };
        if let Some(value) = taken
            .value
            .as_mut()
            .and_then(Arc::get_mut)
            .and_then(|v| v.downcast_mut::<T>())
        {
            f(value);
        }
        let Some(value) = taken.value.take() else {
            return;
        };
        if let Some(subs) = put_back(self.id, value) {
            schedule(subs);
        }
    }
}

/// The value [`Signal::update`] took out, returned to its slot if the closure unwinds.
struct PutBack {
    id: SlotId,
    value: Option<ArcAny>,
}

impl Drop for PutBack {
    fn drop(&mut self) {
        if let Some(value) = self.value.take() {
            put_back(self.id, value);
        }
    }
}
