//! The reactive runtime: a process-wide arena of signal, derived, and effect slots, plus
//! the push-pull graph that connects them.
//!
//! # Push, then pull
//!
//! A write pushes: it marks the writer's direct subscribers [`State::Dirty`] and everything
//! further down [`State::Check`], and queues the effects it reached. Running a queued effect
//! pulls: a `Check` node first refreshes its derived sources, in the order it read them, and
//! runs only if one of them recomputed to a value unequal to its old one. So a derived whose
//! inputs changed but whose value did not reruns nothing downstream.
//!
//! # Why one global lock
//!
//! Every slot lives in a single `RwLock`-guarded arena. A reactive graph is pointer-chasing
//! rather than shardable — an effect run touches whichever signals it happens to read — so a
//! per-slot lock would buy contention headroom the workload cannot use while making the
//! flush impossible to reason about. The invariant that keeps a single lock safe is the same
//! one the engine enforces around its `DashMap`: **user code never runs while the lock is
//! held.** Every operation that runs a closure — an effect body, a derived's compute, a
//! scope cleanup — takes what it needs under the lock, releases it, then runs the closure.
//!
//! # Handles never alias
//!
//! Slot ids come from a monotonic counter and are never reused, mirroring the engine's
//! `NodeId`. So a handle to a disposed slot is *inert*, not dangling: a write finds nothing
//! and is a silent no-op, a read logs and falls back. This is what makes an aborted task's
//! late write into a freed signal harmless.

use std::any::{Any, TypeId};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::mem;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, RwLock, RwLockWriteGuard};
use std::thread::ThreadId;

use tokio::task::JoinHandle;
use tuidom::catch_handler_panic;

use crate::lock::{rw_read, rw_write};

mod computed;
mod effects;
mod scope;
mod signal;

#[cfg(test)]
mod tests;

pub use computed::{Derived, derived};
pub use effects::effect;
pub use scope::{Scope, on_cleanup, provide_context, spawn, use_context};
pub use signal::{Signal, state};

/// A `Copy` handle identifying one slot in the runtime arena.
///
/// Allocated from a monotonic counter and never reused, so it cannot alias a later slot.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub(crate) struct SlotId(u64);

/// A `Copy` handle identifying an owner scope.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) struct ScopeId(u64);

/// What something created right now belongs to.
#[derive(Clone, Copy)]
pub(crate) enum Owner {
    /// An entered scope.
    Scope(ScopeId),
    /// The current run of an effect, whose scope is opened only if something is created in it.
    Effect(SlotId),
    /// Nothing, whatever is entered further out.
    Nothing,
}

/// A `Copy` handle identifying a session: one event task that off-task writes are routed to.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) struct SessionId(u64);

/// Type-erased signal, derived or context value. `Send + Sync` so a signal is safe to read and
/// write from any task, which the engine's `Send + Sync` listeners require. Shared, so a read
/// clones it out and runs its closure with the lock released.
pub(crate) type ArcAny = Arc<dyn Any + Send + Sync>;

/// A backstop against a runaway flush — an effect that writes a signal it depends on would
/// otherwise reschedule itself forever. When exceeded, the flush logs and bails rather than
/// hanging.
const MAX_EFFECT_RUNS_PER_FLUSH: usize = 100_000;

/// How often [`resolve_check`] refreshes sources that writes on other threads keep making stale
/// before it runs the node instead, so that a stream of writes cannot hold it there. A tracked
/// read of a derived gives up on a settled value after as many.
const MAX_CHECK_ROUNDS: usize = 8;

/// Set once the inline off-task warning in [`schedule`] has been logged, so it logs once.
static WARNED_INLINE_OFF_TASK: AtomicBool = AtomicBool::new(false);

/// How stale a derived or effect is. Ordered, so a mark only ever raises it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) enum State {
    /// Up to date.
    Clean,
    /// Something further up changed; whether this node's own sources did is not known until
    /// they are refreshed.
    Check,
    /// A source changed; the node has to run again.
    Dirty,
}

/// What a slot holds. Signals store a value; deriveds and effects store a closure and a
/// [`State`].
pub(crate) enum Kind {
    /// A source of truth.
    Signal { value: ArcAny },
    /// A memoized computation, recomputed lazily on read when stale.
    Derived {
        value: Option<ArcAny>,
        compute: Arc<dyn Fn() -> ArcAny + Send + Sync>,
        /// The value type's `PartialEq`, comparing a recomputed value with the old one.
        eq: fn(&ArcAny, &ArcAny) -> bool,
        state: State,
    },
    /// A side effect, rerun on the event of a dependency change.
    Effect {
        run: Arc<dyn Fn() + Send + Sync>,
        state: State,
        /// Owns what the current run created, if it created anything.
        scope: Option<ScopeId>,
    },
}

impl Kind {
    fn state_mut(&mut self) -> Option<&mut State> {
        match self {
            Kind::Derived { state, .. } | Kind::Effect { state, .. } => Some(state),
            Kind::Signal { .. } => None,
        }
    }
}

/// The nodes one node read on its last run, in the order it first read them.
///
/// The order is what lets a `Check` refresh stop at the first source that changed: one read
/// early, such as a guard, is refreshed before the ones it guards.
#[derive(Default)]
pub(crate) struct Sources {
    set: HashSet<SlotId>,
    order: Vec<SlotId>,
}

impl Sources {
    fn insert(&mut self, id: SlotId) {
        if self.set.insert(id) {
            self.order.push(id);
        }
    }

    pub(crate) fn remove(&mut self, id: SlotId) {
        if self.set.remove(&id) {
            self.order.retain(|s| *s != id);
        }
    }

    pub(crate) fn take(&mut self) -> Vec<SlotId> {
        self.set.clear();
        std::mem::take(&mut self.order)
    }

    pub(crate) fn ordered(&self) -> &[SlotId] {
        &self.order
    }
}

/// One node in the reactive graph.
pub(crate) struct Node {
    pub kind: Kind,
    /// Nodes that depend on this one (empty for effects — nothing observes an effect).
    pub subscribers: HashSet<SlotId>,
    /// Nodes this one depends on, re-collected on every run (empty for signals).
    pub sources: Sources,
    /// The owner scope, if this node was created inside one.
    pub scope: Option<ScopeId>,
}

/// State a scope owns and frees on dispose.
struct ScopeData {
    parent: Option<ScopeId>,
    children: Vec<ScopeId>,
    nodes: Vec<SlotId>,
    cleanups: Vec<Box<dyn FnOnce() + Send + Sync>>,
    tasks: Vec<JoinHandle<()>>,
    /// Values provided to this scope's descendants, keyed by their concrete type. A
    /// descendant injects one by walking parent scopes to the nearest provider of that type.
    /// Dropped with the scope, so a provided value lives exactly as long as the subtree.
    contexts: HashMap<TypeId, ArcAny>,
    /// The session this scope's effects defer to when written off the event task. Copied from
    /// the parent at creation, so everything under a session's root scope inherits it.
    session: Option<SessionId>,
}

/// Where off-event-task writes for one session wait for its event task.
///
/// A reactive write made *off* the event task (a spawned task, a foreign thread) cannot run
/// effects there, so it deposits the dirtied effects in their session's mailbox and fires the
/// session's waker. Inside a [`batch`] both wait until the outermost one closes, so the event
/// task cannot drain half of what the batch woke. Writes on the event task never touch either;
/// they take the inline path through the thread-local [`PENDING`].
struct SessionData {
    mailbox: Vec<SlotId>,
    /// Asks the session's event task to call [`flush_session`] — in practice
    /// `Document::request_runtime_flush`. Called with the runtime lock released.
    waker: Arc<dyn Fn() + Send + Sync>,
    /// Set when a drain is already requested, so a burst of off-task writes wakes the event
    /// task once. Cleared when the drain begins.
    flush_requested: bool,
}

/// An `update` in progress on one signal.
#[derive(Clone, Copy)]
pub(crate) struct Updating {
    thread: ThreadId,
    /// Whether the value is out of its slot. Until it is, the update waits for the reads in
    /// progress to finish, and a thread inside one of them may still read and write the signal.
    taken: bool,
}

/// A derived's compute in progress.
pub(crate) struct Computing {
    thread: ThreadId,
    /// Whether another thread waits for it to end.
    awaited: bool,
}

/// The arena behind the runtime's lock.
pub(crate) struct Inner {
    nodes: HashMap<SlotId, Node>,
    scopes: HashMap<ScopeId, ScopeData>,
    sessions: HashMap<SessionId, SessionData>,
    /// Signals an `update` has claimed, and the thread running it. Other threads wait for the
    /// update to finish rather than read the placeholder left in the value's place.
    updating: HashMap<SlotId, Updating>,
    /// Deriveds being computed. Other threads wait for the compute to end rather than take the
    /// value it is about to replace for a current one.
    computing: HashMap<SlotId, Computing>,
    next_slot: u64,
    next_scope: u64,
    next_session: u64,
}

impl Inner {
    fn alloc(&mut self, kind: Kind) -> SlotId {
        let id = SlotId(self.next_slot);
        self.next_slot += 1;
        self.nodes.insert(
            id,
            Node {
                kind,
                subscribers: HashSet::new(),
                sources: Sources::default(),
                scope: None,
            },
        );
        id
    }
}

/// The runtime — a lock over the arena. Held privately; all access goes through [`rt`].
pub(crate) struct Runtime {
    inner: RwLock<Inner>,
}

impl Runtime {
    fn read(&self) -> std::sync::RwLockReadGuard<'_, Inner> {
        rw_read(&self.inner)
    }

    fn write(&self) -> std::sync::RwLockWriteGuard<'_, Inner> {
        rw_write(&self.inner)
    }
}

static RUNTIME: LazyLock<Runtime> = LazyLock::new(|| Runtime {
    inner: RwLock::new(Inner {
        nodes: HashMap::new(),
        scopes: HashMap::new(),
        sessions: HashMap::new(),
        updating: HashMap::new(),
        computing: HashMap::new(),
        next_slot: 0,
        next_scope: 0,
        next_session: 0,
    }),
});

/// The process-wide runtime.
fn rt() -> &'static Runtime {
    &RUNTIME
}

thread_local! {
    /// The reactive node currently running, whose reads become subscriptions.
    static OBSERVER: Cell<Option<SlotId>> = const { Cell::new(None) };
    /// The stack of owners, innermost last; a created node attaches to the top.
    static OWNERS: RefCell<Vec<Owner>> = const { RefCell::new(Vec::new()) };
    /// Batching depth. Above zero, writes accumulate in [`PENDING`] or [`HELD`] without
    /// flushing.
    static BATCH_DEPTH: Cell<usize> = const { Cell::new(0) };
    /// Effects dirtied by writes off the event task inside a batch, not yet routed.
    static HELD: RefCell<Vec<SlotId>> = const { RefCell::new(Vec::new()) };
    /// Effects dirtied since the last flush, awaiting a run.
    static PENDING: RefCell<Vec<SlotId>> = const { RefCell::new(Vec::new()) };
    /// True while a flush is in progress, so a write from inside an effect does not reenter.
    static FLUSHING: Cell<bool> = const { Cell::new(false) };
    /// True while this thread is inside a trusted event-task span — a listener handler, the
    /// mount and `on_mount` drain, or the deferred-flush drain. A write here flushes inline;
    /// a write with the flag unset (a spawned task, a foreign thread) defers each effect to its
    /// session's mailbox. Set only across a single synchronous span with no awaits, so task
    /// migration never observes it mid-span.
    ///
    /// The flag does not say *which* session's event task this is. If two sessions shared a
    /// signal, a write in one's listener would run the other's effects inline here. Only tests
    /// can have two sessions, since the engine allows one terminal per process, and checking the
    /// session on every inline write would tax the hottest path for a case apps cannot reach.
    static INLINE_FLUSH: Cell<bool> = const { Cell::new(false) };
}

/// Run `f` inside an inline-flush span, restoring the previous flag after — even on panic, so a
/// caught listener panic cannot leave the flag stuck on for the next write on this thread.
pub(crate) fn with_inline_flush<R>(f: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            INLINE_FLUSH.with(|f| f.set(self.0));
        }
    }

    let prev = INLINE_FLUSH.with(|f| f.replace(true));
    let _restore = Restore(prev);
    f()
}

/// Run an event handler on behalf of `scope`: what it creates belongs there, its writes flush
/// inline, and its reads subscribe nothing, whatever was running when the event was dispatched.
pub(crate) fn run_handler<R>(scope: Option<ScopeId>, f: impl FnOnce() -> R) -> R {
    let owner = scope.map_or(Owner::Nothing, Owner::Scope);
    with_inline_flush(|| untracked(|| with_owner(owner, f)))
}

/// Run code the runtime calls on an app's behalf, logging a panic instead of letting it unwind
/// into the runtime. `None` if it panicked. Call it with the runtime unlocked.
pub(crate) fn contain<R>(what: &str, f: impl FnOnce() -> R) -> Option<R> {
    let mut result = None;
    // Not `catch_unwind` alone: the engine's panic hook restores the terminal for a panic it
    // does not know will be caught.
    if catch_handler_panic(|| result = Some(f())) {
        tracing::error!("{what} panicked");
    }
    result
}

/// Run `f` with `owner` on top of the stack, restoring it after, even on panic.
fn with_owner<R>(owner: Owner, f: impl FnOnce() -> R) -> R {
    struct Exit;
    impl Drop for Exit {
        fn drop(&mut self) {
            OWNERS.with(|s| {
                s.borrow_mut().pop();
            });
        }
    }

    OWNERS.with(|s| s.borrow_mut().push(owner));
    let _exit = Exit;
    f()
}

fn current_owner() -> Owner {
    OWNERS.with(|s| s.borrow().last().copied().unwrap_or(Owner::Nothing))
}

/// The scope something created now should attach to, opening the running effect's if it has
/// none yet. Takes the runtime lock.
pub(crate) fn current_scope() -> Option<ScopeId> {
    match current_owner() {
        Owner::Scope(id) => Some(id),
        Owner::Effect(id) => run_scope(id),
        Owner::Nothing => None,
    }
}

/// The scope of `effect`'s current run, a child of the effect's own, or `None` if the effect or
/// its owner is gone. Read from the node each time: a run on another thread replaces the scope.
fn run_scope(effect: SlotId) -> Option<ScopeId> {
    let mut w = rt().write();
    if orphaned(&w, effect) {
        return None;
    }
    let node = w.nodes.get(&effect)?;
    let Kind::Effect { scope, .. } = &node.kind else {
        return None;
    };
    if scope.is_some() {
        return *scope;
    }
    let parent = node.scope;
    let opened = w.open_scope(parent, None);
    if let Some(Kind::Effect { scope, .. }) = w.nodes.get_mut(&effect).map(|n| &mut n.kind) {
        *scope = Some(opened);
    }
    Some(opened)
}

/// Create a node, attaching it to the current scope if one is open.
fn insert(kind: Kind) -> SlotId {
    let scope = current_scope();
    let mut w = rt().write();
    let id = w.alloc(kind);
    // A node created under a scope already disposed stays unowned, so `orphaned` doesn't take
    // a new effect for a dying one.
    if let Some(sid) = scope
        && let Some(s) = w.scopes.get_mut(&sid)
    {
        s.nodes.push(id);
        if let Some(n) = w.nodes.get_mut(&id) {
            n.scope = Some(sid);
        }
    }
    id
}

/// Whether `id`'s owner scope is being disposed: unlinked, with its slots not yet freed. Such an
/// effect never runs again.
fn orphaned(w: &Inner, id: SlotId) -> bool {
    w.nodes
        .get(&id)
        .and_then(|n| n.scope)
        .is_some_and(|scope| !w.scopes.contains_key(&scope))
}

/// Run `f` so the signals and deriveds it reads subscribe nothing: a read inside an effect,
/// derived or dynamic block that should not rerun it when the value changes.
pub fn untracked<R>(f: impl FnOnce() -> R) -> R {
    with_observer(None, f)
}

/// Run `f` with `observer` as the node whose reads subscribe, restoring the previous one after,
/// even on panic, so a caught panic cannot leave later reads subscribing a node that stopped.
fn with_observer<R>(observer: Option<SlotId>, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<SlotId>);
    impl Drop for Restore {
        fn drop(&mut self) {
            OBSERVER.with(|o| o.set(self.0));
        }
    }

    let _restore = Restore(OBSERVER.with(|o| o.replace(observer)));
    f()
}

/// Whether a read right now would subscribe a running effect or derived.
pub(crate) fn tracking() -> bool {
    OBSERVER.with(|o| o.get().is_some())
}

/// Register the currently running observer, if any, as a subscriber of `source`.
///
/// The edge is bidirectional: `source` gains a subscriber and the observer gains a source,
/// so a later run can detach the observer from everything it read last time.
fn track(source: SlotId) {
    if tracking() {
        track_in(&mut rt().write(), source);
    }
}

/// [`track`] for a caller holding the runtime lock.
fn track_in(w: &mut Inner, source: SlotId) {
    let Some(observer) = OBSERVER.with(|o| o.get()) else {
        return;
    };
    if observer == source {
        return;
    }
    if let Some(n) = w.nodes.get_mut(&source) {
        n.subscribers.insert(observer);
    }
    if let Some(n) = w.nodes.get_mut(&observer) {
        n.sources.insert(source);
    }
}

/// Mark `roots`, the subscribers of a changed signal, [`State::Dirty`] and every node further
/// downstream [`State::Check`], collecting the effects among them into `pending`. Pure graph
/// mutation — safe to run under the lock.
///
/// An effect is pushed to `pending` exactly once per stale cycle, when it leaves `Clean`. The
/// walk stops below any node that was already stale, since everything under it already is.
fn mark_dirty(w: &mut Inner, roots: Vec<SlotId>, pending: &mut Vec<SlotId>) {
    let mut stack: Vec<(SlotId, State)> = roots.into_iter().map(|id| (id, State::Dirty)).collect();
    while let Some((id, mark)) = stack.pop() {
        let Some(node) = w.nodes.get_mut(&id) else {
            continue;
        };
        let is_effect = matches!(node.kind, Kind::Effect { .. });
        let Some(state) = node.kind.state_mut() else {
            continue; // a signal is never a subscriber
        };
        if *state >= mark {
            continue;
        }
        let was = std::mem::replace(state, mark);
        if was != State::Clean {
            continue;
        }
        if is_effect {
            pending.push(id);
            continue; // nothing observes an effect
        }
        stack.extend(node.subscribers.iter().map(|sub| (*sub, State::Check)));
    }
}

/// Move `id`'s subscribers that are waiting on a check to [`State::Dirty`], after `id`
/// recomputed to a new value. A `Clean` subscriber is left alone: it is the one reading `id`
/// right now, or it has read the new value already.
fn mark_subscribers_changed(w: &mut Inner, id: SlotId) {
    let subs: Vec<SlotId> = match w.nodes.get(&id) {
        Some(n) => n.subscribers.iter().copied().collect(),
        None => return,
    };
    for sub in subs {
        if let Some(state) = w.nodes.get_mut(&sub).and_then(|n| n.kind.state_mut())
            && *state == State::Check
        {
            *state = State::Dirty;
        }
    }
}

/// `id`'s state, or `None` if it is gone or a signal.
fn state_of(w: &Inner, id: SlotId) -> Option<State> {
    match &w.nodes.get(&id)?.kind {
        Kind::Derived { state, .. } | Kind::Effect { state, .. } => Some(*state),
        Kind::Signal { .. } => None,
    }
}

/// Settle a node in [`State::Check`]: refresh its sources in read order until one of them,
/// having changed, marks it `Dirty`. Returns its state after: `Dirty` if it has to run, else
/// `Clean`, which it is then set to. Runs computes, so call it with the lock released.
fn resolve_check(id: SlotId) -> Option<State> {
    let sources: Vec<SlotId> = {
        let r = rt().read();
        let state = state_of(&r, id)?;
        if state != State::Check {
            return Some(state);
        }
        r.nodes.get(&id)?.sources.ordered().to_vec()
    };
    for round in 1..=MAX_CHECK_ROUNDS {
        for src in &sources {
            computed::ensure_fresh(*src);
            if state_of(&rt().read(), id)? == State::Dirty {
                return Some(State::Dirty);
            }
        }
        let mut w = rt().write();
        // A write on another thread can make a source stale again after its refresh above. Its
        // mark found this node in `Check` already and went no further, so settling it `Clean`
        // would lose that write for good. The sources are refreshed again instead, since the
        // write may leave their values equal. The same goes for a source another thread has
        // begun to compute, which is `Clean` before it has its new value.
        let restaled = sources.iter().any(|src| {
            computed::computing_elsewhere(&w, *src)
                || state_of(&w, *src).is_some_and(|state| state != State::Clean)
        });
        let state = w.nodes.get_mut(&id).and_then(|n| n.kind.state_mut())?;
        if *state == State::Check {
            if restaled && round < MAX_CHECK_ROUNDS {
                continue;
            }
            *state = if restaled { State::Dirty } else { State::Clean };
        }
        return Some(*state);
    }
    state_of(&rt().read(), id)
}

/// Dirty the subscribers of a changed signal, then flush inline or defer to session mailboxes.
///
/// Inside an inline span, effects are dirtied into the thread-local `PENDING` and flushed unless
/// a batch is open. Outside one, the dirtied effects are [`route`]d, so that one with a session
/// never runs on the writing task; inside a batch they are held in [`HELD`] until it closes.
fn schedule(roots: Vec<SlotId>) {
    if INLINE_FLUSH.with(|f| f.get()) {
        {
            let mut w = rt().write();
            PENDING.with(|p| mark_dirty(&mut w, roots, &mut p.borrow_mut()));
        }
        if BATCH_DEPTH.with(|d| d.get()) == 0 {
            flush();
        }
        return;
    }

    let mut w = rt().write();
    let mut dirtied = Vec::new();
    mark_dirty(&mut w, roots, &mut dirtied);
    if BATCH_DEPTH.with(|d| d.get()) > 0 {
        HELD.with(|h| h.borrow_mut().extend(dirtied));
        return;
    }
    route(w, dirtied);
    flush();
}

/// Hand on effects dirtied off the event task, consuming the runtime lock. Each one with a
/// session goes to that session's mailbox, and each such session is woken once, with the lock
/// released. One with no session has no event task to defer to, and goes to [`PENDING`] for the
/// caller to flush on the writing thread.
fn route(mut w: RwLockWriteGuard<'_, Inner>, dirtied: Vec<SlotId>) {
    let mut wakers = Vec::new();
    let mut inline = Vec::new();
    for id in dirtied {
        // A batch holds effects across code that may have disposed them.
        if !w.nodes.contains_key(&id) || orphaned(&w, id) {
            continue;
        }
        let session = session_of(&w, id).and_then(|sid| w.sessions.get_mut(&sid));
        match session {
            Some(session) => {
                session.mailbox.push(id);
                if !session.flush_requested {
                    session.flush_requested = true;
                    wakers.push(session.waker.clone());
                }
            }
            None => inline.push(id),
        }
    }
    // With no session registered this is plain reactive use, where running inline is the only
    // option. Inside an app it means the writer's thread runs view code, inside whatever locks
    // the writer holds.
    let to_warn = (!inline.is_empty()
        && !w.sessions.is_empty()
        && !WARNED_INLINE_OFF_TASK.swap(true, Ordering::Relaxed))
    .then_some(inline.len());
    drop(w);
    PENDING.with(|p| p.borrow_mut().extend(inline));
    if let Some(effects) = to_warn {
        tracing::warn!(
            "a write off the event task is running {effects} effect(s) with no session inline on \
             the writing thread; effects created outside the app's scope tree (a plain `mount`, \
             `Scope::new`, or no scope open, as in a spawned task) do this"
        );
    }
    for waker in wakers {
        // Contained, since a batch unwinding from a panic calls this from a drop.
        contain("a session waker", || waker());
    }
}

/// The session an effect defers to: its owner scope's.
fn session_of(w: &Inner, id: SlotId) -> Option<SessionId> {
    let scope = w.nodes.get(&id)?.scope?;
    w.scopes.get(&scope)?.session
}

/// Register a session whose off-task writes wake `waker`, returning its id. Scopes opened with
/// [`Scope::for_session`] and their descendants route to it.
pub(crate) fn register_session(waker: Arc<dyn Fn() + Send + Sync>) -> SessionId {
    let mut w = rt().write();
    let id = SessionId(w.next_session);
    w.next_session += 1;
    w.sessions.insert(
        id,
        SessionData {
            mailbox: Vec::new(),
            waker,
            flush_requested: false,
        },
    );
    id
}

/// Remove a session, dropping its waker and any undrained work. Effects still pointing at it
/// fall back to flushing inline. Removing a session twice is a no-op.
pub(crate) fn remove_session(id: SessionId) {
    let removed = rt().write().sessions.remove(&id);
    // The waker may hold a document clone; drop it with the lock released.
    drop(removed);
}

/// Drain one session's mailbox and run its deferred effects. Called on the session's event task.
///
/// The gate is cleared *before* the drain so a write that races in after it wakes the event task
/// again rather than being lost. The drain runs under an inline span, so an effect's cascading
/// writes stay inline instead of bouncing back through the mailbox. A removed session drains
/// nothing.
pub(crate) fn flush_session(id: SessionId) {
    let batch = {
        let mut w = rt().write();
        let Some(session) = w.sessions.get_mut(&id) else {
            return;
        };
        session.flush_requested = false;
        std::mem::take(&mut session.mailbox)
    };
    if batch.is_empty() {
        return;
    }
    with_inline_flush(|| {
        // The effects are already marked stale; running them settles them.
        PENDING.with(|p| p.borrow_mut().extend(batch));
        flush();
    });
}

/// Run every pending effect, at most once each per cycle and oldest first, until the queue
/// drains.
///
/// A single guard against reentrancy: a write from inside an effect adds to [`PENDING`] and
/// is picked up by the loop below rather than starting a nested flush.
fn flush() {
    /// Clears [`FLUSHING`] however the flush ends. On a panic, the effects of the batch that
    /// had not run yet go back to [`PENDING`]: they are still marked dirty, so no later write
    /// would queue them again.
    struct Flushing(std::vec::IntoIter<SlotId>);
    impl Drop for Flushing {
        fn drop(&mut self) {
            let rest: Vec<SlotId> = self.0.by_ref().collect();
            if !rest.is_empty() {
                PENDING.with(|p| p.borrow_mut().extend(rest));
            }
            FLUSHING.with(|f| f.set(false));
        }
    }

    if FLUSHING.with(|f| f.replace(true)) {
        return;
    }
    let mut flushing = Flushing(Vec::new().into_iter());

    // One span per flush covers every effect it reruns, including those a cascading write
    // schedules mid-flush — so the flush reads as a single unit of work correlated against
    // the write that opened it, rather than a flat stream of rerun events.
    let _span = tracing::debug_span!("flush").entered();

    let mut runs = 0usize;
    loop {
        let mut batch: Vec<SlotId> = PENDING.with(|p| std::mem::take(&mut *p.borrow_mut()));
        if batch.is_empty() {
            break;
        }
        // Slot ids count up, so this reruns effects in the order they were created: an
        // ancestor's bindings before those of the nodes mounted inside it.
        batch.sort_unstable();
        flushing.0 = batch.into_iter();
        while let Some(id) = flushing.0.next() {
            runs += 1;
            if runs > MAX_EFFECT_RUNS_PER_FLUSH {
                tracing::error!(
                    "reactive flush exceeded {MAX_EFFECT_RUNS_PER_FLUSH} effect runs; \
                     dropping the rest — a signal is almost certainly driving a cycle"
                );
                let mut dropped: Vec<SlotId> = flushing.0.by_ref().collect();
                dropped.extend(PENDING.with(|p| std::mem::take(&mut *p.borrow_mut())));
                abandon(dropped);
                return;
            }
            tracing::trace!(effect = id.0, "rerun");
            effects::run_effect(id);
        }
    }
}

/// Leave the graph consistent after the run limit drops `effects` unrun. They are set `Clean`
/// so a later write queues them again, and the stale deriveds they read are refreshed: a write
/// stops at a derived that is already stale, so it would never reach them through one.
fn abandon(effects: Vec<SlotId>) {
    let stale: Vec<SlotId> = {
        let mut w = rt().write();
        let mut sources = Vec::new();
        for id in effects {
            let Some(node) = w.nodes.get_mut(&id) else {
                continue;
            };
            if let Kind::Effect { state, .. } = &mut node.kind {
                *state = State::Clean;
            }
            sources.extend(node.sources.ordered().iter().copied());
        }
        sources.retain(|id| {
            matches!(
                w.nodes.get(id).map(|n| &n.kind),
                Some(Kind::Derived { state, .. }) if *state != State::Clean
            )
        });
        sources
    };
    for id in stale {
        computed::ensure_fresh(id);
    }
}

/// Group writes so their effects flush once, when the outermost batch closes.
///
/// Nesting is by depth: only the outermost `batch` triggers the flush. That holds off the event
/// task too, where the effects are handed to it only once the batch has closed. The values
/// themselves change at once, so an effect that runs meanwhile for another reason sees the
/// writes made so far. One the batch has woken waits for it to close, even when a listener
/// writes something it reads, so slow work goes before the batch rather than inside it.
///
/// A panic inside the closure still restores the depth (via the guard) but does not flush a
/// half-finished batch. What the batch woke is still handed on, and runs with a later flush.
pub fn batch<R>(f: impl FnOnce() -> R) -> R {
    struct DepthGuard;
    impl Drop for DepthGuard {
        fn drop(&mut self) {
            let depth = BATCH_DEPTH.with(|d| {
                d.set(d.get().saturating_sub(1));
                d.get()
            });
            if depth == 0 {
                // Here rather than after `f`, so that a panic does not strand them: they are
                // marked stale, and no later write would queue them.
                let held = HELD.with(|h| mem::take(&mut *h.borrow_mut()));
                if !held.is_empty() {
                    route(rt().write(), held);
                }
            }
        }
    }

    BATCH_DEPTH.with(|d| d.set(d.get() + 1));
    let guard = DepthGuard;
    let result = f();
    drop(guard); // decrement before the flush so it sees depth zero

    if BATCH_DEPTH.with(|d| d.get()) == 0 {
        flush();
    }
    result
}

/// Detach `id` from every source it currently reads, so a rerun can re-collect a fresh set.
///
/// Returns with `id`'s `sources` emptied and removed from each former source's `subscribers`.
/// Must be called under the write lock.
fn detach_sources(w: &mut Inner, id: SlotId) {
    let sources: Vec<SlotId> = match w.nodes.get_mut(&id) {
        Some(n) => n.sources.take(),
        None => return,
    };
    for src in sources {
        if let Some(s) = w.nodes.get_mut(&src) {
            s.subscribers.remove(&id);
        }
    }
}
