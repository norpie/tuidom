//! `Scope` — an owner that frees the signals, effects, cleanups, and tasks created inside it.

use std::any::TypeId;
use std::collections::HashMap;
use std::fmt;
use std::future::Future;
use std::mem;
use std::sync::Arc;

use tokio::runtime::Handle;
use tokio::task::JoinHandle;

use super::{
    ArcAny, Inner, Kind, Node, Owner, ScopeData, ScopeId, SessionId, SlotId, contain,
    current_owner, current_scope, rt, untracked, with_owner,
};

/// An ownership boundary for reactive state.
///
/// Signals, deriveds, and effects created while a scope is entered ([`run`](Scope::run))
/// belong to it. Disposing the scope frees them, runs its cleanups in reverse registration
/// order, and aborts its spawned tasks — innermost child scopes first. A handle to a freed
/// signal is inert, not dangling, so a task that writes just after disposal is a silent
/// no-op rather than a fault.
///
/// Dropping the handle does not dispose the scope. What it owns lives until its parent is
/// disposed, and for a root scope as long as the process.
#[must_use = "dropping a Scope does not dispose it, so what it owns stays alive"]
pub struct Scope {
    id: ScopeId,
}

impl fmt::Debug for Scope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Scope({})", self.id.0)
    }
}

impl Scope {
    /// Open a root scope, owning nothing until code runs inside [`run`](Scope::run).
    pub fn new() -> Scope {
        Scope {
            id: create_scope(None, None),
        }
    }

    /// Open a child of the current scope, or a root scope when none is open.
    ///
    /// This gives code that runs later, such as an event handler, a scope with a lifetime of its
    /// own: open it in a component body, [`run`](Scope::run) what has to be freed or replaced
    /// before the component goes inside it, and [`dispose`](Scope::dispose) it then. Disposing
    /// the scope it was opened in disposes it too.
    pub fn nested() -> Scope {
        Scope {
            id: create_scope(current_scope(), None),
        }
    }

    /// Open a root scope whose effects, and those of every scope beneath it, defer off-task
    /// writes to `session`.
    pub(crate) fn for_session(session: SessionId) -> Scope {
        Scope {
            id: create_scope(None, Some(session)),
        }
    }

    /// Open a child scope. Disposing this scope disposes the child; disposing the parent
    /// disposes it too.
    pub fn child(&self) -> Scope {
        Scope::child_of(self.id)
    }

    /// Open a child of the scope `parent` names, for callers that hold an owner's id rather than
    /// its handle — a dynamic block's effect, which outlives the borrow of the scope it was
    /// built under.
    pub(crate) fn child_of(parent: ScopeId) -> Scope {
        Scope {
            id: create_scope(Some(parent), None),
        }
    }

    pub(crate) fn id(&self) -> ScopeId {
        self.id
    }

    #[cfg(test)]
    pub(crate) fn child_count(&self) -> usize {
        rt().read()
            .scopes
            .get(&self.id)
            .map_or(0, |data| data.children.len())
    }

    #[cfg(test)]
    pub(crate) fn task_count(&self) -> usize {
        rt().read()
            .scopes
            .get(&self.id)
            .map_or(0, |data| data.tasks.len())
    }

    /// Run `f` with this scope entered, so reactive nodes it creates are owned here.
    pub fn run<R>(&self, f: impl FnOnce() -> R) -> R {
        with_owner(Owner::Scope(self.id), f)
    }

    /// Register a callback to run when this scope is disposed. Callbacks run in reverse
    /// order, after child scopes' cleanups and before this scope's nodes are freed, so a
    /// cleanup can still read the signals it owns.
    pub fn on_cleanup(&self, f: impl FnOnce() + Send + Sync + 'static) {
        let mut w = rt().write();
        if let Some(data) = w.scopes.get_mut(&self.id) {
            data.cleanups.push(Box::new(f));
        }
    }

    /// Spawn a task the scope owns. Its `JoinHandle` is aborted on dispose, so an unmounted
    /// component stops working rather than burning CPU on stale writes.
    ///
    /// Outside a Tokio runtime the task is dropped unrun, with a warning.
    pub fn spawn<F>(&self, future: F)
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let Some(handle) = spawn_on_runtime(future) else {
            return;
        };
        own_task(self.id, handle);
    }

    /// Dispose the scope: free its nodes, run its cleanups, and abort its tasks.
    ///
    /// Its effects, and those of every scope beneath it, stop before any cleanup runs, so a
    /// write made during disposal, from any thread, reruns none of them.
    pub fn dispose(self) {
        dispose_scope(self.id);
    }
}

impl Default for Scope {
    fn default() -> Self {
        Scope::new()
    }
}

/// Provide a value to the current scope's descendants, so any of them can [`use_context`] it
/// without a prop threaded through every layer in between.
///
/// The value is keyed by its concrete type `T` — you provide a `Theme` and inject a
/// `Theme` — so a scope holds at most one value per type. Providing the same type again in a
/// nested scope *shadows* the outer one for that subtree, standard context semantics. The value
/// is dropped when its scope is disposed, living exactly as long as the subtree that owns it.
/// Inside an effect the scope is the current run's, so the value lasts until the next run.
///
/// Called with no scope open, this is a no-op: nothing could ever inject the value, so it is
/// logged and dropped rather than leaked to no owner.
pub fn provide_context<T: Send + Sync + 'static>(value: T) {
    let Some(sid) = current_scope() else {
        tracing::debug!("provide_context called with no scope open; value dropped");
        return;
    };
    let value = Arc::new(value) as ArcAny;
    let mut w = rt().write();
    let unused = match w.scopes.get_mut(&sid) {
        Some(data) => data.contexts.insert(TypeId::of::<T>(), value),
        None => Some(value),
    };
    drop(w);
    drop(unused);
}

/// Inject the nearest `T` a surrounding scope [`provide_context`]-ed, cloning it out, or `None`
/// if no ancestor provides one.
///
/// Resolution walks from the current scope rootward through parent links and stops at the first
/// scope holding a `T`, so a nearer provider shadows a farther one. An absent context is
/// `None`, never a panic — the caller decides what a missing value means.
///
/// The value is cloned with the runtime unlocked, so its `Clone` may read signals.
pub fn use_context<T: Clone + 'static>() -> Option<T> {
    let key = TypeId::of::<T>();
    let provided = {
        let w = rt().read();
        let mut sid = lookup_scope(&w)?;
        loop {
            let data = w.scopes.get(&sid)?;
            if let Some(value) = data.contexts.get(&key) {
                break value.clone();
            }
            sid = data.parent?;
        }
    };
    provided.downcast_ref::<T>().cloned()
}

/// The scope a context lookup starts at. Unlike [`current_scope`], it opens none.
fn lookup_scope(w: &Inner) -> Option<ScopeId> {
    match current_owner() {
        Owner::Scope(id) => Some(id),
        Owner::Effect(id) => {
            let node = w.nodes.get(&id)?;
            match node.kind {
                Kind::Effect {
                    scope: Some(run), ..
                } => Some(run),
                _ => node.scope,
            }
        }
        Owner::Nothing => None,
    }
}

/// Register `f` to run when the current owner scope is disposed — the ambient-scope form of
/// [`Scope::on_cleanup`], for calling inside a component body where the scope is implicit (the
/// same way [`state`](super::state) and [`effect`](super::effect) find their scope).
///
/// Cleanups run in reverse registration order, after child scopes' cleanups and before this
/// scope's nodes are freed. Inside an effect the scope is the current run's, so `f` runs before
/// the next run. With no scope open this is a logged no-op: nothing would own the callback, so it
/// could never run.
///
/// A cleanup itself runs with no scope open, and its reads subscribe nothing. A panic in one is
/// logged and caught, and the others still run.
pub fn on_cleanup(f: impl FnOnce() + Send + Sync + 'static) {
    let Some(sid) = current_scope() else {
        tracing::debug!("on_cleanup called with no scope open; callback dropped");
        return;
    };
    let mut w = rt().write();
    if let Some(data) = w.scopes.get_mut(&sid) {
        data.cleanups.push(Box::new(f));
    }
}

/// Spawn a task owned by the current scope — the ambient-scope form of [`Scope::spawn`], for
/// calling inside a component body where the scope is implicit (the same way [`on_cleanup`] and
/// [`state`](super::state) find their scope).
///
/// The task's `JoinHandle` is aborted when the scope is disposed, so an unmounted component's
/// background work stops rather than writing into freed signals. This is how the resource pattern
/// is written by hand — the framework ships no resource type; a task plus a tri-state signal is
/// the whole of it:
///
/// ```no_run
/// # use tuidom_ui::{spawn, state};
/// # type Data = String;
/// # async fn fetch() -> Data { Data::new() }
/// #[derive(Clone, Default, PartialEq)]
/// enum Resource {
///     #[default]
///     Loading,
///     Ready(Data),
/// }
///
/// let resource = state(Resource::Loading);
/// spawn(async move {
///     let data = fetch().await;            // the background work
///     resource.set(Resource::Ready(data)); // off-task write: reaches the DOM on the next flush
/// });
/// // render from `resource`; unmounting the component aborts the task mid-flight.
/// ```
///
/// Inside an effect the scope is the current run's, so the next run aborts the task. In an event
/// handler it is the scope the element is mounted in, so the task outlives the handler and is
/// aborted when that scope ends; once the handler has unmounted its own element the scope has
/// ended, and the task runs detached.
///
/// With no scope open the task is still spawned so its work is not silently lost, but detached —
/// nothing will abort it — which is logged, since an un-owned task outliving its intended lifetime
/// is the surprising case. Prefer calling it where a scope is entered.
///
/// Requires a Tokio runtime, like [`Scope::spawn`]: outside one the task is dropped unrun, with
/// a warning.
pub fn spawn<F>(future: F)
where
    F: Future<Output = ()> + Send + 'static,
{
    let Some(handle) = spawn_on_runtime(future) else {
        return;
    };
    let Some(sid) = current_scope() else {
        tracing::debug!("spawn called with no scope open; task detached and will not be aborted");
        return;
    };
    own_task(sid, handle);
}

fn own_task(scope: ScopeId, handle: JoinHandle<()>) {
    let mut w = rt().write();
    if let Some(data) = w.scopes.get_mut(&scope) {
        let finished = push_task(&mut data.tasks, handle);
        drop(w);
        drop(finished);
        return;
    }
    drop(w);
    tracing::debug!("spawn called in an ended scope; task detached");
}

/// Push `task`, first taking out the finished ones if the list is about to grow, and returning
/// them. It still grows when more than half are running, so pushes stay amortised constant.
fn push_task(tasks: &mut Vec<JoinHandle<()>>, task: JoinHandle<()>) -> Vec<JoinHandle<()>> {
    let mut finished = Vec::new();
    let capacity = tasks.capacity();
    if tasks.len() == capacity {
        finished.extend(tasks.extract_if(.., |task| task.is_finished()));
        if tasks.len() > capacity / 2 {
            tasks.reserve(capacity);
        }
    }
    tasks.push(task);
    finished
}

/// Spawn `future` on the current Tokio runtime. `tokio::spawn` panics without one, so this checks
/// first and drops the task instead.
fn spawn_on_runtime<F>(future: F) -> Option<JoinHandle<()>>
where
    F: Future<Output = ()> + Send + 'static,
{
    match Handle::try_current() {
        Ok(handle) => Some(handle.spawn(future)),
        Err(_) => {
            tracing::warn!("spawn called outside a Tokio runtime; task dropped");
            None
        }
    }
}

/// Open a scope under `parent`, inheriting the parent's session unless `session` names one.
fn create_scope(parent: Option<ScopeId>, session: Option<SessionId>) -> ScopeId {
    rt().write().open_scope(parent, session)
}

impl Inner {
    pub(super) fn open_scope(
        &mut self,
        parent: Option<ScopeId>,
        session: Option<SessionId>,
    ) -> ScopeId {
        let id = ScopeId(self.next_scope);
        self.next_scope += 1;
        let session = session.or_else(|| parent.and_then(|p| self.scopes.get(&p)?.session));
        self.scopes.insert(
            id,
            ScopeData {
                parent,
                children: Vec::new(),
                nodes: Vec::new(),
                cleanups: Vec::new(),
                tasks: Vec::new(),
                contexts: HashMap::new(),
                session,
            },
        );
        if let Some(p) = parent
            && let Some(pd) = self.scopes.get_mut(&p)
        {
            pd.children.push(id);
        }
        id
    }
}

pub(super) fn dispose_scope(id: ScopeId) {
    // Unlink the whole subtree under one lock, so a write racing the cleanups below finds its
    // effects dead (see `orphaned`) rather than sessionless. The slots stay until the cleanups
    // have run, since a cleanup may read the signals its scope owns. The rest is done with the
    // lock released, since a cleanup is user code.
    let mut subtree = {
        let mut w = rt().write();
        let Some(data) = w.scopes.remove(&id) else {
            return;
        };
        if let Some(p) = data.parent
            && let Some(pd) = w.scopes.get_mut(&p)
        {
            pd.children.retain(|c| *c != id);
        }
        let mut subtree = Vec::new();
        unlink_subtree(&mut w, data, &mut subtree);
        subtree
    };

    // Neither whoever disposes nor whatever is running owns or subscribes to what a cleanup does.
    with_owner(Owner::Nothing, || {
        untracked(|| {
            for data in &mut subtree {
                for task in data.tasks.drain(..) {
                    task.abort();
                }
                for cleanup in data.cleanups.drain(..).rev() {
                    contain("a cleanup", cleanup);
                }
            }
        })
    });

    let mut removed = Vec::new();
    let mut w = rt().write();
    for data in &mut subtree {
        for nid in data.nodes.drain(..) {
            removed.extend(detach_and_remove(&mut w, nid));
        }
    }
    drop(w);
    // The `Drop` of a value, a closure's capture or a context is user code, run like a cleanup.
    // Each is dropped on its own, so that a panic in one leaves the others to be dropped.
    with_owner(Owner::Nothing, || {
        untracked(|| {
            for node in removed {
                drop_node(node);
            }
            for data in subtree {
                for value in data.contexts.into_values() {
                    contain("the drop of a context", || drop(value));
                }
            }
        })
    });
}

fn drop_node(node: Node) {
    match node.kind {
        Kind::Signal { value } => {
            contain("the drop of a signal's value", || drop(value));
        }
        Kind::Derived { value, compute, .. } => {
            contain("the drop of a derived's value", || drop(value));
            contain("the drop of a derived's closure", || drop(compute));
        }
        Kind::Effect { run, .. } => {
            contain("the drop of an effect's closure", || drop(run));
        }
    }
}

/// Remove `data`'s descendant scopes from the arena and push the whole subtree to `out`,
/// innermost first, children in creation order.
fn unlink_subtree(w: &mut Inner, mut data: ScopeData, out: &mut Vec<ScopeData>) {
    for child in mem::take(&mut data.children) {
        if let Some(child_data) = w.scopes.remove(&child) {
            unlink_subtree(w, child_data, out);
        }
    }
    out.push(data);
}

/// Remove a node and cut every edge touching it, so no surviving node points at a freed slot.
/// The node is returned to be dropped with the lock released.
fn detach_and_remove(w: &mut Inner, id: SlotId) -> Option<Node> {
    let node = w.nodes.remove(&id)?;
    for src in node.sources.ordered() {
        if let Some(s) = w.nodes.get_mut(src) {
            s.subscribers.remove(&id);
        }
    }
    for sub in &node.subscribers {
        if let Some(s) = w.nodes.get_mut(sub) {
            s.sources.remove(id);
        }
    }
    Some(node)
}
