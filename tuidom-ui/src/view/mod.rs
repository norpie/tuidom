//! The view layer: declarative descriptions of a subtree that *mount* onto real engine
//! nodes and bind signals to them.
//!
//! A [`View`] is inert until [`mount`]ed under a parent `NodeId`. Mounting opens an owner
//! [`Scope`], and every node, binding effect, and listener created during the mount is owned
//! by it — so [`Mounted::unmount`] tears the whole subtree down by disposing that
//! one scope. This module connects the signal runtime to the engine: reads inside a binding
//! subscribe through the runtime, and a signal change reruns only that binding's effect.
//!
//! # Static and reactive alike
//!
//! Every bindable property takes a [`Source`], which is either a constant or a closure. A
//! constant is applied once at mount; a closure becomes an [`effect`], so it reapplies
//! whenever a signal it read changes. Each property is its own effect, so a change to one
//! never reapplies another — the granularity the reactive model promises.
//!
//! # Structure that reacts, not just properties
//!
//! Three view kinds let the *shape* of the subtree react, not only its leaf properties.
//! [`dynamic`] re-runs a closure and swaps its whole produced view in place. [`keyed`] does the
//! same over an ordered `(key, item)` sequence, but diffs it instead of rebuilding: a key present
//! in both the old and new sequence keeps the nodes it already owns — and with them its scroll
//! offset, focus, and running transitions, all of which the engine keys by `NodeId`, not by
//! position — so a reorder *moves* an item's nodes rather than minting new ones and dropping that
//! state. [`virtual_list`] builds on that same differ to materialize only the on-screen window of
//! a large collection, standing in for the rest with two spacers so the scroll container's size —
//! and thus its scrollbar — stays honest. [`virtual_grid`] does the same on both axes.
//!
//! # Reaching nodes
//!
//! Some engine operations are imperative rather than declared: moving focus, scrolling, starting
//! a keyframe animation, reading layout, placing an input's cursor. A component body never sees
//! the `NodeId`s its view creates, so it creates a [`NodeRef`] with [`node_ref`] and binds it to
//! an element with `ref:`. The ref holds the node while that element is mounted and carries the
//! document with it, so it works from a task too. [`use_document`] gives a body or a handler the
//! document itself, for document-wide operations such as quitting or setting a color variable.
//!
//! Following another node's geometry goes through the same ref. Inside an effect,
//! [`NodeRef::layout`] reruns it when the node is laid out differently, and
//! [`NodeRef::screen_rect`] also reruns it when an ancestor scrolls. [`NodeRef::visible_rect`]
//! is the part of that rect left after clipping, or `None` once the node is scrolled or clipped
//! out of view. All three report the frame that just finished, so anything drawn from them lands
//! one frame later. An effect that resizes the node it reads can keep changing the layout it
//! reads and never settle. To place a tooltip beside a node, give the tooltip
//! [`Position::Anchored`](tuidom::style::Position::Anchored) instead: the engine places it in
//! the same frame and hides it while the node is out of view.
//!
//! [`NodeRef::is_focused`], [`NodeRef::scroll_offset`], [`NodeRef::cursor`] and
//! [`NodeRef::selection`] rerun an effect the same way, a frame behind what changed them.
//!
//! Focus trapping is declared instead: `trap_focus: true` traps focus inside an element for as
//! long as it is mounted, and gives focus back to where it was when the element unmounts.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::hash::{Hash, Hasher};
use std::mem;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tuidom::animation::TransitionConfig;
use tuidom::canvas::CanvasBuffer;
use tuidom::event::{
    AnimationEndEvent, AnimationIterationEvent, DragEvent, FocusEvent, HoverOutsideEvent,
    InputEvent, KeyEvent, ListenerHandle, MouseEvent, PointerMoveEvent, PressOutsideEvent,
    ScrollEvent, SelectionPressEvent, SizeChangeEvent, TransitionEndEvent, WheelEvent,
};
use tuidom::image::{ImageData, ImageFit};
use tuidom::spans::Span;
use tuidom::style::{FlexDirection, Length, Overflow, Position, Style};
use tuidom::virtualize::Virtualizer;
use tuidom::{Document, LayoutRect, LayoutView, NodeId, Result};

use crate::runtime::{
    Scope, ScopeId, Signal, contain, current_scope, effect, run_handler, state, untracked,
    with_inline_flush,
};

mod layout_watch;
mod node_ref;
mod selection;
pub(crate) mod template;
mod virtual_grid;
mod virtual_grid_ref;
mod virtual_keys;
mod virtual_ref;

pub(crate) use node_ref::provide_document;
pub use node_ref::{NodeRef, node_ref, use_document};
pub use selection::{on_selection_end, use_selection};
pub use virtual_grid::{VirtualGrid, virtual_grid};
use virtual_grid::{VirtualGridView, mount_virtual_grid};
pub use virtual_grid_ref::{VirtualGridRef, virtual_grid_ref};
use virtual_keys::{Indices, KeyChange, KeyTracker, Keys};
use virtual_ref::scroll_item_into_view;
pub use virtual_ref::{VirtualListRef, virtual_list_ref};

thread_local! {
    /// Callbacks registered by [`on_mount`] during a subtree's mount, awaiting the moment that
    /// subtree is in place. A `Vec` used as a stack of pending callbacks: each scope-establishing
    /// mount boundary ([`mount_at`] and a component instantiation) records the queue length on
    /// entry and, on success, fires exactly the tail it added — so an inner component's callbacks
    /// run before the outer component's, and a failed mount discards its own rather than leaking
    /// them into the next mount on this thread.
    static ON_MOUNT: RefCell<Vec<Box<dyn FnOnce()>>> = const { RefCell::new(Vec::new()) };
    /// How many of those boundaries are open on this thread.
    static MOUNTING: Cell<usize> = const { Cell::new(0) };
}

/// Register `f` to run once, right after the component, dynamic block or keyed item it is called
/// in has been mounted — the deferred counterpart to [`on_cleanup`](crate::on_cleanup).
///
/// A component body builds a [`View`] before any of it is in the DOM, so a side effect that
/// should happen "once the component is live" — focusing through a signal, starting a task,
/// kicking off a fetch — cannot run inline. `on_mount` queues `f`; the mount machinery drains
/// it after the subtree is placed. It runs **once**, never again on a prop change or rerender,
/// and with the scope of what was mounted entered, so anything reactive it creates is torn down
/// on unmount. One registered by an `on_mount` callback runs after it, in the same drain.
///
/// With nothing mounting, as in an event handler, an effect's rerun or a spawned task, this is a
/// logged no-op: `f` is dropped unrun. A panic in `f` is logged and caught, and the callbacks
/// after it still run.
pub fn on_mount(f: impl FnOnce() + 'static) {
    if MOUNTING.with(Cell::get) == 0 {
        tracing::debug!("on_mount called with nothing mounting; callback dropped");
        return;
    }
    ON_MOUNT.with(|q| q.borrow_mut().push(Box::new(f)));
}

/// Run a subtree mount, then fire the [`on_mount`] callbacks it queued — in registration order,
/// once the subtree is placed — or discard them if it failed to mount or panicked. Wraps every
/// scope-establishing mount boundary so callbacks resolve to the nearest enclosing subtree.
fn with_mount_callbacks<R>(mount: impl FnOnce() -> Result<R>) -> Result<R> {
    /// An open boundary. It takes what is still queued above the length it holds; everything
    /// below is for an enclosing boundary to drain.
    struct Tail(usize);
    impl Tail {
        fn open() -> Tail {
            MOUNTING.with(|m| m.set(m.get() + 1));
            Tail(ON_MOUNT.with(|q| q.borrow().len()))
        }

        fn take(&self) -> Vec<Box<dyn FnOnce()>> {
            ON_MOUNT.with(|q| {
                let mut q = q.borrow_mut();
                let from = self.0.min(q.len());
                q.split_off(from)
            })
        }
    }
    impl Drop for Tail {
        fn drop(&mut self) {
            drop(self.take());
            MOUNTING.with(|m| m.set(m.get() - 1));
        }
    }

    let tail = Tail::open();
    let value = mount()?;
    untracked(|| {
        loop {
            let pending = tail.take();
            if pending.is_empty() {
                break;
            }
            for cb in pending {
                contain("an on_mount callback", cb);
            }
        }
    });
    Ok(value)
}

/// A deferred listener registration: run at mount against the created node, yielding the
/// handle used to remove it on unmount.
type ListenerReg =
    Box<dyn FnOnce(&Document, NodeId, ScopeId) -> Result<ListenerHandle> + Send + Sync>;

const _: () = {
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<View>();
    assert_send_sync::<VirtualList>();
    assert_send_sync::<VirtualGrid>();
};

/// A static or reactive source for one bound property.
///
/// `Static` is applied once at mount time. `Reactive` is wrapped in an [`effect`], so it is
/// applied now and again on every change to a signal it reads.
enum Source<T> {
    Static(T),
    Reactive(Box<dyn Fn() -> T + Send + Sync>),
}

/// A declarative description of a subtree to mount under a parent node.
///
/// Construct one with [`text`], [`dyn_text`], [`boxed`], or [`fragment`], and realize it with
/// [`mount`]. A `View` holds no engine state until mounted.
#[must_use = "nothing shows until the view is mounted"]
pub struct View {
    kind: ViewKind,
}

impl fmt::Debug for View {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match &self.kind {
            ViewKind::Element(_) => "Element { .. }",
            ViewKind::Text(_) => "Text",
            ViewKind::Fragment(views) => return write!(f, "View(Fragment({}))", views.len()),
            ViewKind::Dynamic(_) => "Dynamic",
            ViewKind::Keyed(_) => "Keyed",
            ViewKind::Virtualized(_) => "VirtualList",
            ViewKind::Grid(_) => "VirtualGrid",
            ViewKind::Component(_) => "Component",
            ViewKind::Portal(_) => "Portal",
            ViewKind::Frames(_) => "Frames",
        };
        write!(f, "View({kind})")
    }
}

/// `name(12)`, for a handle that is one signal, with the number that signal prints.
fn fmt_by_signal<T>(f: &mut fmt::Formatter<'_>, name: &str, signal: &Signal<T>) -> fmt::Result {
    let printed = format!("{signal:?}");
    write!(f, "{name}{}", printed.trim_start_matches("Signal"))
}

/// The shape a `View` takes. A fragment is a flat run of siblings with no wrapper node — the
/// engine never gains a phantom flex level from a `View` boundary.
enum ViewKind {
    // Boxed because an `Element` (style, attrs, children) dwarfs the other variants.
    Element(Box<Element>),
    Text(TextView),
    Fragment(Vec<View>),
    Dynamic(DynamicView),
    Keyed(KeyedView),
    // Boxed because a `VirtualizedView` (a style, two boxed closures) dwarfs the other variants.
    Virtualized(Box<VirtualizedView>),
    Grid(Box<VirtualGridView>),
    Component(ComponentBuild),
    Portal(Box<View>),
    Frames(FramesView),
}

/// A component's deferred body. Unlike a [`DynamicView`]'s closure it runs exactly **once**,
/// at mount, under the component's own child scope — so props flowing in as signals update the
/// body's bindings without ever re-running it, and unmounting the component tears its signals,
/// effects, and nodes down together. `FnOnce`, since the body is built a single time.
type ComponentBuild = Box<dyn FnOnce() -> View + Send + Sync>;

/// A text node description: its content and style, each static or reactive.
struct TextView {
    content: Source<TextContent>,
    // Boxed because a `Style` is large and most text is unstyled.
    style: Option<Box<Source<Style>>>,
}

/// What a text node shows: plain text, or spans each drawn in a style of its own.
#[doc(hidden)]
#[derive(Debug)]
pub enum TextContent {
    /// Plain text.
    Plain(String),
    /// Spans, each in a style of its own.
    Spans(Vec<Span>),
}

/// A frames node description: its frames, interval and style, each static or reactive.
struct FramesView {
    content: Source<FramesContent>,
    interval: Source<Duration>,
    style: Option<Box<Source<Style>>>,
}

/// The frames a frames node cycles through: plain strings, or spans each drawn in a style of
/// its own.
#[doc(hidden)]
#[derive(Debug)]
pub enum FramesContent {
    /// Plain frames.
    Plain(Vec<String>),
    /// Frames drawn in spans.
    Spans(Vec<Vec<Span>>),
}

/// A dynamic block: a closure re-run on its own dependencies, whose produced view replaces
/// the block's content in place. Anchored by an out-of-flow marker node, so an empty block
/// costs no cells and adjacent siblings are undisturbed.
struct DynamicView {
    produce: Box<dyn Fn() -> View + Send + Sync>,
}

/// A keyed list: a closure re-run on its own dependencies, producing an ordered sequence of
/// `(key, item)` pairs. Unlike a [`DynamicView`], which discards and rebuilds its whole content,
/// this diffs the new key sequence against the mounted one — reusing the nodes a surviving key
/// already owns, mounting only genuinely new keys, and disposing only vanished ones. Anchored by
/// the same out-of-flow marker, so an empty list costs no cells.
struct KeyedView {
    produce: Box<dyn Fn() -> Vec<(ErasedKey, ItemThunk)> + Send + Sync>,
}

/// One keyed item's deferred body, built the first time its key appears and never re-run while
/// the key survives — content updates flow through the signals the item reads, not through the
/// differ (a key promises "same item", and re-running would throw away the very node identity,
/// and thus the scroll/focus/transition state, that keys exist to preserve).
type ItemThunk = Box<dyn FnOnce() -> View>;

/// A type-erased list key. The author's `key = …` may be any `Eq + Hash + Clone` type; boxing it
/// behind [`DynKey`] lets the differ diff a key sequence without threading that type through the
/// non-generic [`View`]. Equality is same-type-and-equal: two keys of different concrete types are
/// never equal, so distinct key types simply never collide.
struct ErasedKey(Box<dyn DynKey>);

impl ErasedKey {
    fn new<K: DynKey + 'static>(key: K) -> Self {
        ErasedKey(Box::new(key))
    }
}

impl Clone for ErasedKey {
    fn clone(&self) -> Self {
        ErasedKey(self.0.dyn_clone())
    }
}

impl PartialEq for ErasedKey {
    fn eq(&self, other: &Self) -> bool {
        self.0.dyn_eq(other.0.as_any())
    }
}

impl Eq for ErasedKey {}

impl Hash for ErasedKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.dyn_hash(state);
    }
}

/// The object-safe view of a key that [`ErasedKey`] holds — equality, hashing, and cloning
/// forwarded to the concrete key type behind `dyn`.
trait DynKey: Send + Sync {
    fn dyn_eq(&self, other: &dyn Any) -> bool;
    fn dyn_hash(&self, state: &mut dyn Hasher);
    fn dyn_clone(&self) -> Box<dyn DynKey>;
    fn as_any(&self) -> &dyn Any;
}

impl<K: Eq + Hash + Clone + Send + Sync + 'static> DynKey for K {
    fn dyn_eq(&self, other: &dyn Any) -> bool {
        other.downcast_ref::<K>().is_some_and(|o| self == o)
    }

    fn dyn_hash(&self, mut state: &mut dyn Hasher) {
        self.hash(&mut state);
    }

    fn dyn_clone(&self) -> Box<dyn DynKey> {
        Box::new(self.clone())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Which engine node an [`Element`] mounts as.
///
/// All share the same builder — style, attributes, focusability, listeners, and children —
/// and differ only in the node the engine creates for them. An `Input` is an editable leaf,
/// focusable by default; a `Canvas` is a leaf showing a buffer of cells; an `Image` is a leaf
/// showing decoded pixels; a `Box` is a plain container.
#[derive(Debug)]
enum ElementKind {
    Box,
    Input,
    Canvas,
    Image,
}

/// An element description: a builder for its style, attributes, focusability, disabled state,
/// pseudo-state styles, listeners, and children.
///
/// Every setter has a `dyn_` counterpart taking a closure, which binds the property reactively
/// instead of to a constant.
///
/// # Listeners
///
/// A handler runs in the scope its element is mounted in, so [`use_context`](crate::use_context)
/// and [`use_document`](crate::use_document) work in it, and what it creates ends with that
/// scope: a task spawned there is aborted when the component or block unmounts, not when the
/// handler runs again. State, effects and cleanups a handler makes add up until then. Once a
/// handler has unmounted its own element, what it goes on to create has no owner, and a task it
/// spawns runs detached. Its reads subscribe nothing.
#[must_use = "nothing shows until the element is mounted"]
pub struct Element {
    kind: ElementKind,
    style: Option<Source<Style>>,
    attrs: Vec<(String, Source<String>)>,
    focusable: Option<Source<bool>>,
    tab_stop: Option<Source<bool>>,
    disabled: Option<Source<bool>>,
    focus_style: Option<Source<Style>>,
    active_style: Option<Source<Style>>,
    disabled_style: Option<Source<Style>>,
    transitions: Vec<TransitionConfig>,
    trap_focus: bool,
    input: InputProps,
    buffer: Option<Source<CanvasBuffer>>,
    image: ImageProps,
    listeners: Vec<ListenerReg>,
    node_ref: Option<NodeRef>,
    children: Vec<View>,
}

impl fmt::Debug for Element {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Element")
            .field("kind", &self.kind)
            .field("children", &self.children.len())
            .field("listeners", &self.listeners.len())
            .finish_non_exhaustive()
    }
}

/// The properties only an `Input` node has. Set on a `Box`, they are ignored with a warning.
#[derive(Default)]
struct InputProps {
    value: Option<Source<String>>,
    multiline: Option<Source<bool>>,
    mask: Option<Source<Option<char>>>,
}

impl InputProps {
    fn is_empty(&self) -> bool {
        self.value.is_none() && self.multiline.is_none() && self.mask.is_none()
    }
}

/// A mounted subtree. Dropping the handle leaves the subtree in place; call [`unmount`] to
/// remove it.
///
/// [`unmount`]: Mounted::unmount
pub struct Mounted {
    scope: Scope,
    roots: Vec<Root>,
}

impl fmt::Debug for Mounted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The entries, not the nodes: reading what a dynamic block holds takes its lock.
        f.debug_struct("Mounted")
            .field("scope", &self.scope)
            .field("roots", &self.roots.len())
            .finish()
    }
}

impl Mounted {
    /// The nodes this mount has directly under the parent right now, in order: what its dynamic
    /// blocks and keyed lists currently hold is included, each block followed by its marker.
    pub fn roots(&self) -> Vec<NodeId> {
        let mut nodes = Vec::new();
        collect_nodes(&self.roots, &mut nodes);
        nodes
    }

    /// Remove the subtree and free everything it owns: its nodes, every binding effect, and
    /// (through the owner scope) any child scopes a dynamic block opened.
    pub fn unmount(self) {
        self.scope.dispose();
    }
}

/// One entry in a mount's top-level run under its parent.
enum Root {
    Node(NodeId),
    /// A dynamic block: its current content, mounted before `marker`.
    Dynamic {
        content: Arc<Mutex<Option<Mounted>>>,
        marker: NodeId,
    },
    /// A keyed list: its items in DOM order, mounted before `marker`.
    Keyed {
        items: Arc<Mutex<Vec<(ErasedKey, Mounted)>>>,
        marker: NodeId,
    },
}

fn collect_nodes(roots: &[Root], nodes: &mut Vec<NodeId>) {
    for root in roots {
        match root {
            Root::Node(node) => nodes.push(*node),
            Root::Dynamic { content, marker } => {
                if let Some(content) = &*lock(content) {
                    collect_nodes(&content.roots, nodes);
                }
                nodes.push(*marker);
            }
            Root::Keyed { items, marker } => {
                for (_, item) in lock(items).iter() {
                    collect_nodes(&item.roots, nodes);
                }
                nodes.push(*marker);
            }
        }
    }
}

/// A text node with static content.
pub fn text(content: impl Into<String>) -> Text {
    Text(TextView {
        content: Source::Static(TextContent::Plain(content.into())),
        style: None,
    })
}

/// A text node drawn as `spans`, each in a style of its own over the node's; see
/// [`tuidom::spans`].
pub fn spans(spans: impl IntoIterator<Item = Span>) -> Text {
    Text(TextView {
        content: Source::Static(TextContent::Spans(spans.into_iter().collect())),
        style: None,
    })
}

/// A text node drawn as spans that track the signals its closure reads. A change that only
/// restyles the same text repaints it without a relayout.
pub fn dyn_spans<F>(f: F) -> Text
where
    F: Fn() -> Vec<Span> + Send + Sync + 'static,
{
    Text(TextView {
        content: Source::Reactive(Box::new(move || TextContent::Spans(f()))),
        style: None,
    })
}

/// A text node whose content tracks the signals its closure reads.
pub fn dyn_text<F>(f: F) -> Text
where
    F: Fn() -> String + Send + Sync + 'static,
{
    Text(TextView {
        content: Source::Reactive(Box::new(move || TextContent::Plain(f()))),
        style: None,
    })
}

/// A text node whose content, plain or spans, tracks the signals its closure reads. What
/// `view!` lowers a non-literal `text(..)` to.
#[doc(hidden)]
pub fn __dyn_text_content<F>(f: F) -> Text
where
    F: Fn() -> TextContent + Send + Sync + 'static,
{
    Text(TextView {
        content: Source::Reactive(Box::new(f)),
        style: None,
    })
}

/// A text node description, built by [`text`], [`dyn_text`], [`spans`] or [`dyn_spans`].
///
/// A text node resolves its own style and inherits nothing from the box around it, so its
/// color, unless styled here, is the document's default foreground.
#[must_use = "nothing shows until the text is mounted"]
pub struct Text(TextView);

impl fmt::Debug for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut tuple = f.debug_tuple("Text");
        match &self.0.content {
            Source::Static(TextContent::Plain(text)) => tuple.field(text),
            Source::Static(TextContent::Spans(spans)) => tuple.field(spans),
            Source::Reactive(_) => tuple.field(&format_args!("Dynamic")),
        };
        tuple.finish()
    }
}

impl Text {
    /// Set a constant style.
    pub fn style(mut self, style: Style) -> Self {
        self.0.style = Some(Box::new(Source::Static(style)));
        self
    }

    /// Bind the style reactively.
    pub fn dyn_style<F>(mut self, f: F) -> Self
    where
        F: Fn() -> Style + Send + Sync + 'static,
    {
        self.0.style = Some(Box::new(Source::Reactive(Box::new(f))));
        self
    }
}

impl From<Text> for View {
    fn from(text: Text) -> View {
        View {
            kind: ViewKind::Text(text.0),
        }
    }
}

/// A frames node: text that cycles through `frames`, one every `interval`, for a spinner.
///
/// The cycle runs on the engine clock, measured on the widest frame so it never reflows what is
/// around it. The frames and interval are fixed when the node is built; see [`dyn_frames`],
/// [`span_frames`] and [`Frames::dyn_interval`] for ones that follow signals.
pub fn frames(frames: impl IntoIterator<Item = impl Into<String>>, interval: Duration) -> Frames {
    Frames(FramesView {
        content: Source::Static(FramesContent::Plain(
            frames.into_iter().map(Into::into).collect(),
        )),
        interval: Source::Static(interval),
        style: None,
    })
}

/// A frames node whose frames are each drawn as spans, in a style of their own over the node's;
/// see [`tuidom::spans`].
pub fn span_frames(
    frames: impl IntoIterator<Item = impl IntoIterator<Item = Span>>,
    interval: Duration,
) -> Frames {
    Frames(FramesView {
        content: Source::Static(FramesContent::Spans(
            frames
                .into_iter()
                .map(|frame| frame.into_iter().collect())
                .collect(),
        )),
        interval: Source::Static(interval),
        style: None,
    })
}

/// A frames node whose frame list follows the signals its closure reads. The node is kept, and
/// the cycle keeps its phase.
pub fn dyn_frames<F>(f: F, interval: Duration) -> Frames
where
    F: Fn() -> Vec<String> + Send + Sync + 'static,
{
    Frames(FramesView {
        content: Source::Reactive(Box::new(move || FramesContent::Plain(f()))),
        interval: Source::Static(interval),
        style: None,
    })
}

/// A frames node whose span frames follow the signals its closure reads. The node is kept, and
/// the cycle keeps its phase. A change that only restyles the same text repaints without a
/// relayout.
pub fn dyn_span_frames<F>(f: F, interval: Duration) -> Frames
where
    F: Fn() -> Vec<Vec<Span>> + Send + Sync + 'static,
{
    Frames(FramesView {
        content: Source::Reactive(Box::new(move || FramesContent::Spans(f()))),
        interval: Source::Static(interval),
        style: None,
    })
}

/// A frames node whose frames, plain or spans, track the signals its closure reads. What
/// `view!` lowers a non-literal `frames(..)` list to.
#[doc(hidden)]
pub fn __dyn_frames_content<F>(f: F, interval: Duration) -> Frames
where
    F: Fn() -> FramesContent + Send + Sync + 'static,
{
    Frames(FramesView {
        content: Source::Reactive(Box::new(f)),
        interval: Source::Static(interval),
        style: None,
    })
}

/// A frames node description, built by [`frames`], [`dyn_frames`], [`span_frames`] or
/// [`dyn_span_frames`]. Like a [`Text`], it inherits nothing from the
/// box around it.
#[must_use = "nothing shows until the frames are mounted"]
pub struct Frames(FramesView);

impl fmt::Debug for Frames {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut tuple = f.debug_tuple("Frames");
        match &self.0.content {
            Source::Static(FramesContent::Plain(frames)) => tuple.field(frames),
            Source::Static(FramesContent::Spans(frames)) => tuple.field(frames),
            Source::Reactive(_) => tuple.field(&format_args!("Dynamic")),
        };
        tuple.finish()
    }
}

impl Frames {
    /// Bind the interval reactively, replacing the one given when built. The cycle keeps its
    /// phase when the interval changes.
    pub fn dyn_interval<F>(mut self, f: F) -> Self
    where
        F: Fn() -> Duration + Send + Sync + 'static,
    {
        self.0.interval = Source::Reactive(Box::new(f));
        self
    }

    /// Set a constant style.
    pub fn style(mut self, style: Style) -> Self {
        self.0.style = Some(Box::new(Source::Static(style)));
        self
    }

    /// Bind the style reactively.
    pub fn dyn_style<F>(mut self, f: F) -> Self
    where
        F: Fn() -> Style + Send + Sync + 'static,
    {
        self.0.style = Some(Box::new(Source::Reactive(Box::new(f))));
        self
    }
}

impl From<Frames> for View {
    fn from(frames: Frames) -> View {
        View {
            kind: ViewKind::Frames(frames.0),
        }
    }
}

/// A run of sibling views mounted under the same parent, with no wrapper node.
pub fn fragment(views: impl IntoIterator<Item = View>) -> View {
    View {
        kind: ViewKind::Fragment(views.into_iter().collect()),
    }
}

/// Content mounted as the last children of the document root rather than where the portal
/// sits, for a dropdown, modal, or toast that must draw over everything.
///
/// A node paints and clips as part of its parent's subtree, and its `z_index` cannot escape
/// that subtree, so content that has to cover its surroundings has to live under the root. The
/// portal's scope is still the one it was declared in: context reaches the content, and it
/// unmounts with its owner. It takes no space where it is declared.
///
/// Color variables follow the tree, not the scope, so variables declared on an ancestor of the
/// portal do not reach its content. Place the content with
/// [`Position::Anchored`](tuidom::style::Position::Anchored) to keep it beside a node.
pub fn portal(content: impl Into<View>) -> View {
    View {
        kind: ViewKind::Portal(Box::new(content.into())),
    }
}

/// A dynamic block whose content is recomputed whenever a signal its closure reads changes.
///
/// The closure produces a fresh [`View`] each run; the old content is unmounted and the new
/// mounted in its place. The old content is gone before the closure runs again, and the closure
/// runs inside the new content's scope: what it creates, its context and its
/// [`on_mount`] and [`on_cleanup`](crate::on_cleanup) callbacks belong to that content. Only the
/// signals read *while producing* the view are dependencies — a change confined to the produced
/// content's own bindings reruns those bindings, not this block.
///
/// A panic while producing or mounting the content is logged and caught, and the block is empty
/// until its next run.
pub fn dynamic<F>(f: F) -> View
where
    F: Fn() -> View + Send + Sync + 'static,
{
    View {
        kind: ViewKind::Dynamic(DynamicView {
            produce: Box::new(f),
        }),
    }
}

/// A keyed list whose items keep their node identity — and thus their scroll offset, focus, and
/// running transitions — across reorders.
///
/// `produce` yields an ordered sequence of `(key, item)` pairs and is re-run whenever a signal it
/// read changes, exactly like [`dynamic`]. But instead of rebuilding, the new key sequence is
/// diffed against the mounted one: a key present in both **reuses** the nodes it already owns
/// (moving them into place with the engine's `insert_before`), a new key **mounts** its item, and a
/// vanished key **unmounts** its subtree. The item body is built once, the first time its key
/// appears, and is never re-run while the key survives — so an item's displayed data must update
/// through the signals it reads, not through this closure re-running (the [`For`-versus-`Index`]
/// distinction: this is keyed identity, not positional content).
///
/// Each item's closure runs inside that item's scope, so what it creates lasts as long as the
/// item. What `produce` itself creates lasts only until its next pass, so an item's own state
/// belongs in the item's closure.
///
/// Keys must be unique within one pass; a duplicate is dropped with a warning. The `#[component]`
/// macro lowers `each … key = …` to this, using the enumerate index as the key when no `key` is
/// given.
///
/// An item that fails or panics while mounting is left out, with the failure logged, and is
/// tried again on the next pass.
///
/// [`For`-versus-`Index`]: https://www.solidjs.com/tutorial/flow_index
pub fn keyed<K, F, I, T>(produce: F) -> View
where
    K: Eq + Hash + Clone + Send + Sync + 'static,
    F: Fn() -> I + Send + Sync + 'static,
    I: IntoIterator<Item = (K, T)>,
    T: FnOnce() -> View + 'static,
{
    // Erase each key and box each item body, so the differ works over one non-generic sequence
    // type behind the `View`. The wrapping closure inherits `Send + Sync` from the captured
    // `produce`; the boxed item bodies it returns need neither (they are consumed in the same
    // effect run that produces them).
    let produce = move || {
        produce()
            .into_iter()
            .map(|(key, item)| {
                let item: ItemThunk = Box::new(item);
                (ErasedKey::new(key), item)
            })
            .collect::<Vec<_>>()
    };
    View {
        kind: ViewKind::Keyed(KeyedView {
            produce: Box::new(produce),
        }),
    }
}

/// How a [`VirtualizedView`] sizes its items.
#[derive(Debug)]
enum VirtualMode {
    /// Every item is `stride` cells — no measurement needed.
    Uniform { stride: u16 },
    /// Items vary; each starts at `estimate` cells and is corrected to its real extent once laid
    /// out, with the scroll offset anchored so measuring off-screen items does not shift the view.
    Measured { estimate: u16 },
}

/// A virtualized vertical list: materializes only the on-screen window of a large collection,
/// holding the rest open with two spacers.
struct VirtualizedView {
    /// Caller-supplied container style. The list forces `flex_direction: Column`,
    /// `overflow_y: Scroll` and no `scroll_anchor` on top of it and supplies the rest (height,
    /// border, …).
    style: Source<Style>,
    /// The caller's listeners on the container.
    listeners: Vec<ListenerReg>,
    /// Uniform stride or measured estimate.
    mode: VirtualMode,
    /// Items materialized beyond each edge of the visible range.
    overscan: usize,
    /// The collection's length, read reactively so the list resizes as it grows or shrinks.
    count: Box<dyn Fn() -> usize + Send + Sync>,
    /// Builds the item at an index. Called when the index enters the window, and its subtree is
    /// disposed when the index leaves — so it is built once per materialization, not per frame.
    render: Arc<dyn Fn(usize) -> View + Send + Sync>,
    /// Filled with the list while it is mounted.
    list_ref: Option<VirtualListRef>,
    /// The items' keys: their indices unless [`VirtualList::key`] gave a key.
    keys: Box<dyn KeyTracker>,
}

/// A virtual list ready to place, from [`virtual_list`].
///
/// [`style`](VirtualList::style) and the `on_*` methods apply to its scroll container, which is
/// the element their docs speak of.
#[must_use = "nothing shows until the list is mounted"]
pub struct VirtualList(VirtualizedView);

impl fmt::Debug for VirtualList {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VirtualList")
            .field("mode", &self.0.mode)
            .field("overscan", &self.0.overscan)
            .finish_non_exhaustive()
    }
}

impl VirtualList {
    /// Set a constant style on the scroll container.
    ///
    /// The list forces `flex_direction: Column`, `overflow_y: Scroll` and `scroll_anchor: false`
    /// over it. For the container to scroll on its own, the style must bound its height: a fixed
    /// height, or flex grow with every flexible column item between it and a definite height
    /// given `min_height(0)` or a clipping overflow. A container nothing bounds is as tall as its
    /// content. It still mounts only the items on screen, so it can sit inside an outer scroll
    /// container.
    pub fn style(mut self, style: Style) -> Self {
        self.0.style = Source::Static(style);
        self
    }

    /// Bind the container's style reactively. A change restyles the container in place, so the
    /// scroll offset and the mounted items stay. What [`style`](VirtualList::style) says of the
    /// forced properties and of bounding the height holds here too.
    pub fn dyn_style<F>(mut self, f: F) -> Self
    where
        F: Fn() -> Style + Send + Sync + 'static,
    {
        self.0.style = Source::Reactive(Box::new(f));
        self
    }

    /// Set every item's height in cells, one unless set. Replaces
    /// [`estimate`](VirtualList::estimate): the later of the two calls wins.
    pub fn stride(mut self, stride: u16) -> Self {
        self.0.mode = VirtualMode::Uniform { stride };
        self
    }

    /// Set how many extra items are kept past each edge of what is on screen, none unless set.
    pub fn overscan(mut self, overscan: usize) -> Self {
        self.0.overscan = overscan;
        self
    }

    /// Measure the items, for heights that are not known in advance. Replaces
    /// [`stride`](VirtualList::stride): the later of the two calls wins.
    ///
    /// Each item starts at `estimate` cells; once an item has been laid out, its real height is
    /// recorded, so the spacers and the scroll range converge on the truth as the user scrolls.
    /// Measuring an item *above* the viewport would shift the visible content, so the scroll
    /// offset is anchored to absorb the change and keep what is on screen pinned.
    ///
    /// A good `estimate` matters only for scroll-bar accuracy before an item has been seen; it
    /// must be at least one cell, or an unmeasured item would occupy nothing and never scroll
    /// into view to be measured. Item heights depend on the container's width, so a width change
    /// discards every recorded height and re-measures — otherwise the total extent, and the
    /// scrollbar, would lie.
    pub fn estimate(mut self, estimate: u16) -> Self {
        self.0.mode = VirtualMode::Measured { estimate };
        self
    }

    fn listeners_mut(&mut self) -> &mut Vec<ListenerReg> {
        &mut self.0.listeners
    }

    /// Bind `list` to this list while it is mounted, for
    /// [`scroll_into_view`](VirtualListRef::scroll_into_view).
    pub fn list_ref(mut self, list: VirtualListRef) -> Self {
        self.0.list_ref = Some(list);
        self
    }

    /// Key each item by `key(index)`, so an item keeps its node, and its measured height, when
    /// items are inserted or removed before it.
    ///
    /// Without a key an item is its index: inserting one at the front makes every mounted item
    /// show the data its index now holds, built for the data it held. With one, the list finds
    /// what moved each time the count or a key changes, keeps the mounted items whose keys
    /// survive, and moves the scroll offset so the first item on screen stays on its row. That
    /// reads every key once, so `key` should be cheap; an append, where the old keys are the
    /// start of the new ones, does nothing more. Keys must be unique.
    ///
    /// Like the engine's `scroll_anchor`, a list at offset zero holds nothing, so items
    /// inserted above show, and one following the end at its end stays there. `key` is read
    /// reactively, as `count` is.
    pub fn key<K, F>(mut self, key: F) -> Self
    where
        K: Eq + Hash + Clone + Send + Sync + 'static,
        F: Fn(usize) -> K + Send + Sync + 'static,
    {
        self.0.keys = Box::new(Keys::new(key));
        self
    }
}

impl From<VirtualList> for View {
    fn from(list: VirtualList) -> Self {
        View {
            kind: ViewKind::Virtualized(Box::new(list.0)),
        }
    }
}

/// A virtualized vertical list over a large collection.
///
/// Only the items in view (plus the [`overscan`](VirtualList::overscan) on each side) exist in
/// the DOM at any moment; the rest are stood in for by two spacers, so the scroll container's
/// content size — and thus its scrollbar — stays honest. As the list scrolls, entering items
/// mount and leaving items unmount through the same keyed differ as [`keyed`], so an item that
/// merely shifts within the window keeps its identity.
///
/// Every item is one cell tall unless [`VirtualList::stride`] sets another height, or
/// [`VirtualList::estimate`] has the list measure items of varying height.
///
/// `count` is read reactively — grow or shrink the collection and the window follows.
/// `render` builds an item from its index; it runs once when the index enters the window, so an
/// item that must reflect changing data should read it through a signal.
///
/// The container windows over the part of its scrollport that reaches the screen, read from the
/// layout snapshot each frame. Until it has been laid out, the window holds empty, and fills in
/// once the container is on screen. While it is hidden or scrolled out of view, the window stays
/// on the part last on screen.
///
/// For the container to scroll on its own, its [`style`](VirtualList::style) must bound its
/// height.
///
/// The windowing arithmetic — which items the window holds, the overscan margin, the two spacer
/// extents — is the engine's `tuidom::virtualize::Virtualizer`; this drives it against live scroll
/// and layout. The math is explained in the
/// [virtualization guide](https://github.com/norpie/tuidom/blob/main/docs/virtualization.md).
///
/// To scroll an item into view, as a selection moving off screen needs, bind a
/// [`VirtualListRef`] with [`VirtualList::list_ref`].
///
/// An item is its index unless [`VirtualList::key`] keys it, which a collection that changes
/// anywhere but its end needs. The container's `scroll_anchor` is turned off: the list keeps its
/// place by key instead.
pub fn virtual_list<C, R>(count: C, render: R) -> VirtualList
where
    C: Fn() -> usize + Send + Sync + 'static,
    R: Fn(usize) -> View + Send + Sync + 'static,
{
    VirtualList(VirtualizedView {
        style: Source::Static(Style::new()),
        listeners: Vec::new(),
        mode: VirtualMode::Uniform { stride: 1 },
        overscan: 0,
        count: Box::new(count),
        render: Arc::new(render),
        list_ref: None,
        keys: Box::new(Indices),
    })
}

/// A component instance: a body that runs once at mount, under its own child scope.
///
/// This is the primitive the `#[component]` macro lowers to. `build` runs when the component
/// mounts, with a fresh child scope of the mount entered, so every signal and effect it creates
/// is owned by that scope and freed when the component unmounts. It runs **once** — props arrive
/// as signals, so a prop change reruns the affected binding rather than the whole body, and the
/// component node keeps its identity (scroll offset, focus, running transitions) across it.
///
/// A component adds no wrapper node: its body's top-level nodes mount directly under the parent,
/// exactly as a [`fragment`] would.
pub fn component<F>(build: F) -> View
where
    F: FnOnce() -> View + Send + Sync + 'static,
{
    View {
        kind: ViewKind::Component(Box::new(build)),
    }
}

/// Deferred child content a container mounts into itself.
///
/// Unlike a constructed [`View`] handed over eagerly, a `Children` thunk is *not* invoked
/// when the parent is built — the framework calls it at mount time, and again when a signal
/// it reads changes. So a container's own body is built once while its children swap beneath
/// it, and the container node keeps its identity (and thus its scroll offset, focus, and
/// running transitions) across the swap. This is the shape a `#[component]` receives a
/// `children: Children` prop in.
///
/// A `Copy` handle, like a [`Signal`]: the thunk lives in the runtime arena and is freed with
/// the scope that created it, which for a `#[component]` prop is the component's own. So a body
/// places it as `{ children }` anywhere, inside `if`, `match`, `each`, or another component's
/// children, without cloning it into each closure. Placed after that scope is gone, it shows
/// nothing.
pub struct Children(Signal<ChildThunk>);

impl fmt::Debug for Children {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt_by_signal(f, "Children", &self.0)
    }
}

type ChildThunk = Arc<dyn Fn() -> View + Send + Sync>;

impl Clone for Children {
    fn clone(&self) -> Self {
        *self
    }
}

impl Copy for Children {}

impl Children {
    /// Wrap a thunk producing child content. The thunk is stored, not called.
    pub fn new<F>(thunk: F) -> Self
    where
        F: Fn() -> View + Send + Sync + 'static,
    {
        // A signal only as arena storage: never written, and read untracked, so placing the
        // children subscribes to nothing but what the thunk itself reads.
        let thunk: ChildThunk = Arc::new(thunk);
        Children(state(thunk))
    }

    fn build(&self) -> View {
        match untracked(|| self.0.try_get()) {
            Some(thunk) => thunk(),
            None => {
                tracing::warn!("children placed after the scope that created them was disposed");
                fragment(Vec::<View>::new())
            }
        }
    }
}

/// Empty children — a component's `children` prop when the call site supplies none.
impl Default for Children {
    fn default() -> Self {
        Children::new(|| fragment(Vec::<View>::new()))
    }
}

impl From<Children> for View {
    fn from(children: Children) -> View {
        dynamic(move || children.build())
    }
}

/// Begin building a box element.
pub fn boxed() -> Element {
    element(ElementKind::Box)
}

/// Begin building an editable input element. The engine node is focusable by default and
/// starts empty.
///
/// [`value`](Element::value) and [`dyn_value`](Element::dyn_value) write its value, and
/// [`on_input`](Element::on_input) reports each edit a key press makes;
/// [`bind_value`](Element::bind_value) does both against one signal. The signal does not force the
/// value: an edit the handler does not record stays in the input until something writes a new
/// value. To block an edit, call `prevent_default` on the key press.
pub fn input() -> Element {
    element(ElementKind::Input)
}

/// Begin building a canvas element: a leaf showing the cells of a
/// [`CanvasBuffer`] the app draws.
///
/// [`buffer`](Element::buffer) and [`dyn_buffer`](Element::dyn_buffer) set what it shows. A
/// canvas takes no children; mounting one with children fails. To draw at the size layout gives
/// it, record the size from [`on_size_change`](Element::on_size_change) in a signal the buffer
/// closure reads.
pub fn canvas() -> Element {
    element(ElementKind::Canvas)
}

/// Begin building an image element: a leaf showing [`ImageData`].
///
/// [`source`](Element::source) sets the image and [`fit`](Element::fit) how it fills the
/// element, each with a `dyn_` counterpart. An image takes no children; mounting one with
/// children fails.
pub fn image() -> Element {
    element(ElementKind::Image)
}

/// What only an image element uses.
#[derive(Default)]
struct ImageProps {
    source: Option<Source<Arc<ImageData>>>,
    fit: Option<Source<ImageFit>>,
}

impl ImageProps {
    fn is_empty(&self) -> bool {
        self.source.is_none() && self.fit.is_none()
    }
}

/// The shared empty builder every element constructor starts from.
fn element(kind: ElementKind) -> Element {
    Element {
        kind,
        style: None,
        attrs: Vec::new(),
        focusable: None,
        tab_stop: None,
        disabled: None,
        focus_style: None,
        active_style: None,
        disabled_style: None,
        transitions: Vec::new(),
        trap_focus: false,
        input: InputProps::default(),
        buffer: None,
        image: ImageProps::default(),
        listeners: Vec::new(),
        node_ref: None,
        children: Vec::new(),
    }
}

impl Element {
    /// Set a constant style.
    pub fn style(mut self, style: Style) -> Self {
        self.style = Some(Source::Static(style));
        self
    }

    /// Bind the style reactively. The whole `Style` is reapplied on change, so engine
    /// transitions animate the diff rather than snapping.
    pub fn dyn_style<F>(mut self, f: F) -> Self
    where
        F: Fn() -> Style + Send + Sync + 'static,
    {
        self.style = Some(Source::Reactive(Box::new(f)));
        self
    }

    /// Set a constant attribute.
    pub fn attr(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.attrs.push((key.into(), Source::Static(value.into())));
        self
    }

    /// Bind an attribute's value reactively.
    pub fn dyn_attr<F>(mut self, key: impl Into<String>, f: F) -> Self
    where
        F: Fn() -> String + Send + Sync + 'static,
    {
        self.attrs.push((key.into(), Source::Reactive(Box::new(f))));
        self
    }

    /// Set whether Tab and Shift-Tab stop on the element. A focusable element that is not a stop
    /// still takes focus from the pointer, the arrows, and code.
    pub fn tab_stop(mut self, tab_stop: bool) -> Self {
        self.tab_stop = Some(Source::Static(tab_stop));
        self
    }

    /// Bind whether the element is a tab stop reactively.
    pub fn dyn_tab_stop<F>(mut self, f: F) -> Self
    where
        F: Fn() -> bool + Send + Sync + 'static,
    {
        self.tab_stop = Some(Source::Reactive(Box::new(f)));
        self
    }

    /// Set whether the element is focusable.
    pub fn focusable(mut self, focusable: bool) -> Self {
        self.focusable = Some(Source::Static(focusable));
        self
    }

    /// Bind focusability reactively.
    pub fn dyn_focusable<F>(mut self, f: F) -> Self
    where
        F: Fn() -> bool + Send + Sync + 'static,
    {
        self.focusable = Some(Source::Reactive(Box::new(f)));
        self
    }

    /// Declare the transitions this element's style changes animate with, at most one per
    /// property. A later call replaces the list.
    ///
    /// They are installed once at mount, after the initial style is applied, so the element
    /// does not animate in from default values. Changes to the base style and to the focus,
    /// active, and disabled styles all animate, since the engine compares the merged style.
    pub fn transitions(mut self, transitions: impl IntoIterator<Item = TransitionConfig>) -> Self {
        self.transitions = transitions.into_iter().collect();
        self
    }

    /// Trap focus inside this element while it is mounted, as a modal does: nodes outside it
    /// cannot be focused or interacted with, and Tab and the arrow keys stay within it. The
    /// element's style must make it a stacking context; otherwise the trap is not opened and a
    /// warning is logged.
    ///
    /// The trap opens before the children mount, so it remembers the focus from outside and gives
    /// it back when the element unmounts. Once the children are in, focus moves to the first
    /// focusable node inside unless something inside already took it, such as an input focusing
    /// itself in [`on_mount`]. Set once at mount; to close the trap, unmount the element.
    pub fn trap_focus(mut self, trap: bool) -> Self {
        self.trap_focus = trap;
        self
    }

    /// Set whether the element is disabled. Disabling covers the whole subtree: it blocks
    /// interaction, blurs focus inside it, and applies each node's disabled style.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = Some(Source::Static(disabled));
        self
    }

    /// Bind the disabled state reactively.
    pub fn dyn_disabled<F>(mut self, f: F) -> Self
    where
        F: Fn() -> bool + Send + Sync + 'static,
    {
        self.disabled = Some(Source::Reactive(Box::new(f)));
        self
    }

    /// Set a style merged over the base style while the element is focused. Unset properties
    /// leave the base style's value.
    pub fn focus_style(mut self, style: Style) -> Self {
        self.focus_style = Some(Source::Static(style));
        self
    }

    /// Bind the focus style reactively.
    pub fn dyn_focus_style<F>(mut self, f: F) -> Self
    where
        F: Fn() -> Style + Send + Sync + 'static,
    {
        self.focus_style = Some(Source::Reactive(Box::new(f)));
        self
    }

    /// Set a style merged over the base style while the element is being pressed.
    pub fn active_style(mut self, style: Style) -> Self {
        self.active_style = Some(Source::Static(style));
        self
    }

    /// Bind the active style reactively.
    pub fn dyn_active_style<F>(mut self, f: F) -> Self
    where
        F: Fn() -> Style + Send + Sync + 'static,
    {
        self.active_style = Some(Source::Reactive(Box::new(f)));
        self
    }

    /// Set a style merged over the base style while the element is disabled, directly or
    /// through an ancestor.
    pub fn disabled_style(mut self, style: Style) -> Self {
        self.disabled_style = Some(Source::Static(style));
        self
    }

    /// Bind the disabled style reactively.
    pub fn dyn_disabled_style<F>(mut self, f: F) -> Self
    where
        F: Fn() -> Style + Send + Sync + 'static,
    {
        self.disabled_style = Some(Source::Reactive(Box::new(f)));
        self
    }

    /// Set an input's value once, at mount.
    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.input.value = Some(Source::Static(value.into()));
        self
    }

    /// Bind an input's value reactively. A write is skipped when the input already holds the
    /// same string, which is the usual case right after a key press the signal just recorded.
    ///
    /// A new value moves the cursor to its end and drops any selection.
    pub fn dyn_value<F>(mut self, f: F) -> Self
    where
        F: Fn() -> String + Send + Sync + 'static,
    {
        self.input.value = Some(Source::Reactive(Box::new(f)));
        self
    }

    /// Bind an input's value to `signal` in both directions: the signal writes the value, and
    /// each edit a key press makes sets the signal.
    pub fn bind_value(self, signal: Signal<String>) -> Self {
        self.dyn_value(move || signal.get())
            .on_input(move |ev| signal.set(ev.value.clone()))
    }

    /// Set whether an input accepts newlines. A multiline input inserts one on Enter.
    pub fn multiline(mut self, multiline: bool) -> Self {
        self.input.multiline = Some(Source::Static(multiline));
        self
    }

    /// Bind whether an input accepts newlines reactively.
    pub fn dyn_multiline<F>(mut self, f: F) -> Self
    where
        F: Fn() -> bool + Send + Sync + 'static,
    {
        self.input.multiline = Some(Source::Reactive(Box::new(f)));
        self
    }

    /// Set the character an input paints in place of each character of its value, such as `*`
    /// for a password. The stored value is unchanged.
    pub fn mask(mut self, mask: Option<char>) -> Self {
        self.input.mask = Some(Source::Static(mask));
        self
    }

    /// Bind an input's mask reactively.
    pub fn dyn_mask<F>(mut self, f: F) -> Self
    where
        F: Fn() -> Option<char> + Send + Sync + 'static,
    {
        self.input.mask = Some(Source::Reactive(Box::new(f)));
        self
    }

    /// Set a canvas's buffer once, at mount.
    pub fn buffer(mut self, buffer: CanvasBuffer) -> Self {
        self.buffer = Some(Source::Static(buffer));
        self
    }

    /// Bind a canvas's buffer reactively: the closure reruns when a signal it read changes, and
    /// a buffer equal to the one shown changes nothing.
    pub fn dyn_buffer<F>(mut self, f: F) -> Self
    where
        F: Fn() -> CanvasBuffer + Send + Sync + 'static,
    {
        self.buffer = Some(Source::Reactive(Box::new(f)));
        self
    }

    /// Set an image's pixels once, at mount.
    pub fn source(mut self, source: Arc<ImageData>) -> Self {
        self.image.source = Some(Source::Static(source));
        self
    }

    /// Bind an image's pixels reactively: the closure reruns when a signal it read changes.
    /// Returning the `Arc` already shown changes nothing, so keep the image in a signal as an
    /// `Arc` rather than building it in the closure.
    pub fn dyn_source<F>(mut self, f: F) -> Self
    where
        F: Fn() -> Arc<ImageData> + Send + Sync + 'static,
    {
        self.image.source = Some(Source::Reactive(Box::new(f)));
        self
    }

    /// Set how an image fills the element once, at mount.
    pub fn fit(mut self, fit: ImageFit) -> Self {
        self.image.fit = Some(Source::Static(fit));
        self
    }

    /// Bind how an image fills the element reactively.
    pub fn dyn_fit<F>(mut self, f: F) -> Self
    where
        F: Fn() -> ImageFit + Send + Sync + 'static,
    {
        self.image.fit = Some(Source::Reactive(Box::new(f)));
        self
    }

    /// Bind `node_ref` to this element's node while it is mounted. It fills once the element's
    /// children have mounted and empties when the element unmounts.
    pub fn node_ref(mut self, node_ref: NodeRef) -> Self {
        self.node_ref = Some(node_ref);
        self
    }

    /// Append a child view.
    pub fn child(mut self, child: impl Into<View>) -> Self {
        self.children.push(child.into());
        self
    }

    /// Append several child views.
    pub fn children(mut self, children: impl IntoIterator<Item = View>) -> Self {
        self.children.extend(children);
        self
    }
}

impl Element {
    fn listeners_mut(&mut self) -> &mut Vec<ListenerReg> {
        &mut self.listeners
    }
}

/// One listener method per targeted engine event. They differ only in name and event type, so
/// they come from this table. `view!` keeps its own copy of the names in `is_known_event`.
macro_rules! element_events {
    ($($table:tt)*) => {
        listener_methods!(Element; $($table)*);
        listener_methods!(VirtualList; $($table)*);
        listener_methods!(VirtualGrid; $($table)*);
    };
}

/// The listener methods of one builder, which has a `listeners_mut`.
macro_rules! listener_methods {
    ($builder:ident; $($(#[$doc:meta])* $name:ident: $event:ty;)*) => {
        impl $builder {
            $(
                $(#[$doc])*
                ///
                /// The handler runs in the scope the element is mounted in (see
                /// [Listeners](Element#listeners)). The listener is removed when the element
                /// unmounts.
                pub fn $name<F>(mut self, handler: F) -> Self
                where
                    F: Fn(&mut $event) + Send + Sync + 'static,
                {
                    self.listeners_mut().push(Box::new(move |doc, node, scope| {
                        doc.$name(node, move |ev| run_handler(Some(scope), || handler(ev)))
                    }));
                    self
                }
            )*
        }
    };
}

element_events! {
    /// Register a click listener.
    on_click: MouseEvent;
    /// Register a key-press listener. It runs before the engine's default action, so
    /// `prevent_default` can stop an input from editing.
    on_key_press: KeyEvent;
    /// Register a mouse-button-down listener.
    on_mouse_down: MouseEvent;
    /// Register a mouse-button-up listener.
    on_mouse_up: MouseEvent;
    /// Register a focus listener. It bubbles, so it also fires when a descendant gains focus.
    on_focus: FocusEvent;
    /// Register a blur listener. It bubbles, so it also fires when a descendant loses focus.
    on_blur: FocusEvent;
    /// Register a listener for a press outside this element while it is the innermost focus
    /// trap. It does not bubble, and the press is consumed, so closing the trap here does not
    /// let the release click what was underneath, unless the listener calls `pass_through`.
    on_press_outside: PressOutsideEvent;
    /// Register a listener for an unpressed pointer move outside this element while it is the
    /// innermost focus trap. It fires on every such move and does not bubble.
    on_hover_outside: HoverOutsideEvent;
    /// Register a listener for an unpressed pointer move onto this element or anything inside
    /// it. It bubbles and runs before the move's hover focus, so it can follow the pointer over
    /// nodes that never take focus.
    on_pointer_move: PointerMoveEvent;
    /// Register a drag listener: the element takes presses on itself and its descendants and
    /// receives every held pointer move and the release, wherever the pointer goes. It does not
    /// bubble.
    on_drag: DragEvent;
    /// Register a listener for a press on selected text in this element's subtree. It bubbles
    /// from the Text node under the pointer, and on a left press `prevent_default` keeps the
    /// selection instead of clearing it.
    on_selection_press: SelectionPressEvent;
    /// Register a mouse-wheel listener.
    on_wheel: WheelEvent;
    /// Register a listener for this element's scroll offset changing.
    on_scroll: ScrollEvent;
    /// Register a listener for this element's content box changing size. It also fires on the
    /// first layout after mounting, and does not bubble.
    on_size_change: SizeChangeEvent;
    /// Register a listener for an input's value changing from a key press. It bubbles, so a
    /// container sees every input inside it.
    on_input: InputEvent;
    /// Register a listener for a transition finishing. It bubbles.
    on_transition_end: TransitionEndEvent;
    /// Register a listener for a keyframe animation finishing. It bubbles.
    on_animation_end: AnimationEndEvent;
    /// Register a listener for a keyframe animation completing an iteration other than
    /// its last, which is reported as the end instead. It bubbles.
    on_animation_iteration: AnimationIterationEvent;
}

impl From<Element> for View {
    fn from(element: Element) -> View {
        View {
            kind: ViewKind::Element(Box::new(element)),
        }
    }
}

/// A `String` becomes a static text node — so a plain string expression drops into a view
/// hole or a child slot without spelling out [`text`]. Reactive text still goes through
/// [`dyn_text`].
impl From<String> for View {
    fn from(content: String) -> View {
        text(content).into()
    }
}

/// A string slice becomes a static text node. See [`From<String>`](#impl-From<String>-for-View).
impl From<&str> for View {
    fn from(content: &str) -> View {
        text(content).into()
    }
}

/// Mount `view` under `parent` in `doc`, returning a handle that owns the whole subtree.
///
/// A partial mount that errors partway is fully rolled back before the error returns. So is one
/// in which a component body panics, before the panic carries on to the caller.
pub fn mount(doc: &Document, parent: NodeId, view: impl Into<View>) -> Result<Mounted> {
    let view = view.into();
    mount_at(doc, parent, None, || view, None)
}

/// Mount `view` under `parent` with its scope a child of `owner`, so it inherits the owner's
/// session and context.
pub(crate) fn mount_owned(
    doc: &Document,
    parent: NodeId,
    view: View,
    owner: &Scope,
) -> Result<Mounted> {
    mount_at(doc, parent, None, || view, Some(owner.id()))
}

/// Mount a view under a fresh scope, placing its top-level nodes before `before` (a dynamic
/// block's marker) or appended. A partial mount that errors is rolled back.
///
/// `build` makes the view inside the new scope, under the caller's observer; the mount itself
/// subscribes the caller to nothing.
///
/// With an `owner`, the fresh scope is its child, so content a dynamic block or keyed list
/// remounts stays on the owner's parent chain: context resolves through it, and disposing the
/// owner disposes the content structurally.
fn mount_at(
    doc: &Document,
    parent: NodeId,
    before: Option<NodeId>,
    build: impl FnOnce() -> View,
    owner: Option<ScopeId>,
) -> Result<Mounted> {
    let scope = match owner {
        Some(owner) => Scope::child_of(owner),
        None => {
            let scope = Scope::new();
            scope.run(|| provide_document(doc));
            scope
        }
    };
    // Mounting is trusted event-task work: the binding effects it runs, and any signal writes an
    // `on_mount` callback makes, flush inline in this frame rather than deferring to a session mailbox.
    let mounted = catch_unwind(AssertUnwindSafe(|| {
        with_inline_flush(|| {
            scope.run(|| {
                with_mount_callbacks(|| {
                    let view = build();
                    untracked(|| mount_view(doc, parent, before, view, &scope))
                })
            })
        })
    }));
    match mounted {
        Ok(Ok(roots)) => Ok(Mounted { scope, roots }),
        Ok(Err(err)) => {
            scope.dispose();
            Err(err)
        }
        // Disposing removes the nodes placed before the panic, which would otherwise stay in the
        // DOM with nothing to unmount them.
        Err(panic) => {
            scope.dispose();
            resume_unwind(panic)
        }
    }
}

/// Recursively mount a view, returning the top-level entries it created directly under
/// `parent`. `before` places those nodes ahead of a sibling (a dynamic block's marker);
/// `None` appends. Runs with `scope` entered, so binding effects attach to it.
fn mount_view(
    doc: &Document,
    parent: NodeId,
    before: Option<NodeId>,
    view: View,
    scope: &Scope,
) -> Result<Vec<Root>> {
    match view.kind {
        ViewKind::Fragment(children) => {
            let mut ids = Vec::new();
            for child in children {
                ids.extend(mount_view(doc, parent, before, child, scope)?);
            }
            Ok(ids)
        }
        ViewKind::Text(view) => {
            let node = doc.create_text("");
            place(doc, parent, node, before)?;
            register_remove(doc, parent, node, scope);
            let d = doc.clone();
            bind(view.content, move |content| {
                let set = match content {
                    TextContent::Plain(text) => d.set_text_content(node, text),
                    TextContent::Spans(spans) => d.set_text_spans(node, spans),
                };
                if let Err(err) = set {
                    tracing::warn!(?node, "text binding failed: {err}");
                }
            });
            bind_node(
                doc,
                node,
                "style",
                view.style.map(|s| *s),
                |d, n, s: Style| d.set_style(n, &s),
            );
            Ok(vec![Root::Node(node)])
        }
        ViewKind::Frames(view) => {
            let node = doc.create_frames(Vec::<String>::new(), Duration::ZERO);
            place(doc, parent, node, before)?;
            register_remove(doc, parent, node, scope);
            let d = doc.clone();
            bind(view.content, move |content| {
                let set = match content {
                    FramesContent::Plain(frames) => d.set_frames(node, frames),
                    FramesContent::Spans(frames) => d.set_frames_spans(node, frames),
                };
                if let Err(err) = set {
                    tracing::warn!(?node, "frames binding failed: {err}");
                }
            });
            let d = doc.clone();
            bind(view.interval, move |interval| {
                if let Err(err) = d.set_frames_interval(node, interval) {
                    tracing::warn!(?node, "frames interval binding failed: {err}");
                }
            });
            bind_node(
                doc,
                node,
                "style",
                view.style.map(|s| *s),
                |d, n, s: Style| d.set_style(n, &s),
            );
            Ok(vec![Root::Node(node)])
        }
        ViewKind::Element(element) => {
            let element = *element;
            let node = match element.kind {
                ElementKind::Box => doc.create_box(),
                ElementKind::Input => doc.create_input(""),
                ElementKind::Canvas => doc.create_canvas(),
                ElementKind::Image => doc.create_image(),
            };
            place(doc, parent, node, before)?;
            register_remove(doc, parent, node, scope);

            bind_node(doc, node, "style", element.style, |d, n, s: Style| {
                d.set_style(n, &s)
            });
            for transition in element.transitions {
                doc.set_transition(node, transition)?;
            }
            for (key, value) in element.attrs {
                let d = doc.clone();
                bind(value, move |value| {
                    if let Err(err) = d.set_attr(node, key.clone(), value) {
                        tracing::warn!(?node, "attribute binding failed: {err}");
                    }
                });
            }
            bind_node(
                doc,
                node,
                "focusable",
                element.focusable,
                Document::set_focusable,
            );
            bind_node(
                doc,
                node,
                "tab_stop",
                element.tab_stop,
                Document::set_tab_stop,
            );
            bind_node(
                doc,
                node,
                "disabled",
                element.disabled,
                Document::set_disabled,
            );
            bind_node(
                doc,
                node,
                "focus style",
                element.focus_style,
                |d, n, s: Style| d.set_focus_style(n, &s),
            );
            bind_node(
                doc,
                node,
                "active style",
                element.active_style,
                |d, n, s: Style| d.set_active_style(n, &s),
            );
            bind_node(
                doc,
                node,
                "disabled style",
                element.disabled_style,
                |d, n, s: Style| d.set_disabled_style(n, &s),
            );
            if !matches!(element.kind, ElementKind::Input) && !element.input.is_empty() {
                tracing::warn!(
                    ?node,
                    "input-only properties set on another element; ignored"
                );
            }
            if !matches!(element.kind, ElementKind::Canvas) && element.buffer.is_some() {
                tracing::warn!(
                    ?node,
                    "a buffer set on an element that is not a canvas; ignored"
                );
            }
            if !matches!(element.kind, ElementKind::Image) && !element.image.is_empty() {
                tracing::warn!(
                    ?node,
                    "image-only properties set on another element; ignored"
                );
            }
            match element.kind {
                ElementKind::Input => bind_input(doc, node, element.input),
                ElementKind::Canvas => {
                    bind_node(doc, node, "buffer", element.buffer, Document::set_canvas);
                }
                ElementKind::Image => {
                    bind_node(
                        doc,
                        node,
                        "image source",
                        element.image.source,
                        Document::set_image,
                    );
                    bind_node(
                        doc,
                        node,
                        "image fit",
                        element.image.fit,
                        Document::set_image_fit,
                    );
                }
                ElementKind::Box => {}
            }
            add_listeners(doc, node, element.listeners, scope)?;
            let trapped = element.trap_focus
                && doc
                    .push_focus_context(node)
                    .inspect_err(|err| tracing::warn!(?node, "focus trap not opened: {err}"))
                    .is_ok();
            for child in element.children {
                mount_view(doc, node, None, child, scope)?;
            }
            // Focus is scoped to the active context, so anything focused now is inside the trap.
            if trapped
                && doc.focused().is_none()
                && let Err(err) = doc.focus_first()
            {
                tracing::warn!(?node, "focusing inside the trap failed: {err}");
            }
            if let Some(node_ref) = element.node_ref {
                node_ref.fill(doc, node);
                scope.on_cleanup(move || node_ref.release(node));
            }
            Ok(vec![Root::Node(node)])
        }
        ViewKind::Dynamic(dynamic) => {
            // The marker anchors the block: out of flow (no cells, no gap), it holds a stable
            // position that survives the content emptying to nothing.
            let marker = doc.create_box();
            doc.set_style(marker, &marker_style())?;
            place(doc, parent, marker, before)?;
            register_remove(doc, parent, marker, scope);

            // The content mounted before the marker right now, swapped whole on every rerun.
            let current: Arc<Mutex<Option<Mounted>>> = Arc::new(Mutex::new(None));

            let produce = dynamic.produce;
            let doc = doc.clone();
            let content = current.clone();
            effect(move || {
                // The old content was freed with the last run's scope. Dropped with the lock
                // released, and before mounting, which runs user code that may read this
                // block's nodes through an enclosing mount.
                let old = lock(&current).take();
                drop(old);
                let Some(run) = current_scope() else {
                    return;
                };
                // Reading `produce()` subscribes this effect to exactly the signals the
                // author read while choosing the content — not the content's own bindings.
                match mount_at(&doc, parent, Some(marker), &*produce, Some(run)) {
                    Ok(mounted) => *lock(&current) = Some(mounted),
                    Err(err) => {
                        tracing::warn!(?marker, "dynamic block failed to mount: {err}")
                    }
                }
            });

            Ok(vec![Root::Dynamic { content, marker }])
        }
        ViewKind::Keyed(keyed) => {
            // Same anchor discipline as a dynamic block: an out-of-flow end marker the items sit
            // before, so the list can empty to nothing and still hold its position among siblings.
            let marker = doc.create_box();
            doc.set_style(marker, &marker_style())?;
            place(doc, parent, marker, before)?;
            register_remove(doc, parent, marker, scope);

            // The live items in DOM order, each its own mount so its scope, nodes, and reactive
            // state are disposed independently when its key leaves.
            let items: Arc<Mutex<Vec<(ErasedKey, Mounted)>>> = Arc::new(Mutex::new(Vec::new()));

            let owner = scope.id();
            let produce = keyed.produce;
            let doc = doc.clone();
            let live = items.clone();
            effect(move || {
                // Reading `produce()` subscribes this effect to the signals the author read while
                // building the key sequence — the collection, not the items' own bindings.
                let produced = produce();
                // Taken out rather than locked across the reconcile, for the same reason a
                // dynamic block does not hold its content's lock while mounting. Untracked for the
                // same reason too: building and mounting items reads signals of their own.
                untracked(|| {
                    let mut state = mem::take(&mut *lock(&items));
                    reconcile(&doc, parent, marker, owner, &mut state, produced);
                    *lock(&items) = state;
                });
            });

            Ok(vec![Root::Keyed {
                items: live,
                marker,
            }])
        }
        ViewKind::Virtualized(view) => mount_virtualized(doc, parent, before, *view, scope),
        ViewKind::Grid(view) => mount_virtual_grid(doc, parent, before, *view, scope),
        // Nothing lands under `parent`, so a keyed list moving this item's nodes leaves the
        // portal's content where it is.
        ViewKind::Portal(content) => {
            mount_view(doc, doc.root(), None, *content, scope)?;
            Ok(Vec::new())
        }
        ViewKind::Component(build) => {
            // The body runs under a child of the mount scope, so its signals, effects, and
            // nodes belong to `child` and are freed when the mount is disposed — the child is
            // registered under `scope`, so disposal cascades without an explicit hook. Running
            // `build` with `child` entered is what attaches the body's reactive state there;
            // mounting the produced view under the same scope keeps its bindings owned there too.
            let child = scope.child();
            child.run(|| with_mount_callbacks(|| mount_view(doc, parent, before, build(), &child)))
        }
    }
}

/// What a surviving or newly seen key resolves to during one [`reconcile`] pass.
enum Slot {
    /// A key present last pass: its `usize` is its old DOM position (for the order-preserved
    /// check) and it carries the [`Mounted`] whose nodes are reused untouched.
    Reuse(usize, Held),
    /// A key new this pass: its body has not been built yet.
    New(ItemThunk),
}

/// Diff a freshly produced key sequence against the mounted items, in place.
///
/// Reuses the [`Mounted`] behind every surviving key, mounts each new key's body, and unmounts
/// every vanished key. Then it puts the DOM in the new order with the fewest moves it can cheaply
/// justify: if the surviving items kept their relative order (the pure insert/remove/append case)
/// none of them move at all — only new items are inserted and removed ones dropped; otherwise it
/// repositions every surviving item. Placement runs right-to-left so the anchor to insert before
/// is always the already-placed node to the item's right, starting at the end `marker`.
fn reconcile(
    doc: &Document,
    parent: NodeId,
    marker: NodeId,
    owner: ScopeId,
    state: &mut Vec<(ErasedKey, Mounted)>,
    produced: Vec<(ErasedKey, ItemThunk)>,
) {
    // Index the mounted items by key, remembering each one's position for the order check. The
    // sequence always holds unique keys (we dedup below), so a collision here can only be a prior
    // bug — unmount the evicted subtree rather than leak it.
    let mut old: HashMap<ErasedKey, (usize, Held)> = HashMap::with_capacity(state.len());
    for (pos, (key, mounted)) in state.drain(..).enumerate() {
        if let Some((_, evicted)) = old.insert(key, (pos, Held(Some(mounted)))) {
            drop(evicted);
        }
    }

    // Resolve the new order into slots, dropping duplicate keys. A surviving key is *removed* from
    // `old`, so whatever stays in `old` afterward is exactly the vanished keys.
    let mut seen: HashSet<ErasedKey> = HashSet::with_capacity(produced.len());
    let mut order: Vec<(ErasedKey, Slot)> = Vec::with_capacity(produced.len());
    for (key, item) in produced {
        if !seen.insert(key.clone()) {
            tracing::warn!("keyed list has a duplicate key; the later item is dropped");
            continue;
        }
        match old.remove(&key) {
            Some((pos, mounted)) => order.push((key, Slot::Reuse(pos, mounted))),
            None => order.push((key, Slot::New(item))),
        }
    }

    // Vanished keys.
    drop(old);

    // Did the survivors keep their relative order? If their old positions read strictly increasing
    // down the new order, they are already in the right DOM order and need no moves.
    let mut preserved = true;
    let mut last_pos: Option<usize> = None;
    for (_, slot) in &order {
        if let Slot::Reuse(pos, _) = slot {
            if last_pos.is_some_and(|prev| *pos <= prev) {
                preserved = false;
                break;
            }
            last_pos = Some(*pos);
        }
    }

    // Place right-to-left. New items mount before the running anchor; survivors move there only on
    // a real reorder. The anchor walks leftward as each item's first node is settled.
    let mut anchor = marker;
    let mut placed: Vec<(ErasedKey, Held)> = Vec::with_capacity(order.len());
    for (key, slot) in order.into_iter().rev() {
        let mounted = match slot {
            Slot::New(item) => {
                let mounted = contain("a keyed item's mount", || {
                    mount_at(doc, parent, Some(anchor), item, Some(owner))
                });
                match mounted {
                    Some(Ok(mounted)) => Held(Some(mounted)),
                    Some(Err(err)) => {
                        tracing::warn!(?parent, "keyed item failed to mount: {err}");
                        continue;
                    }
                    None => continue,
                }
            }
            Slot::Reuse(_, mounted) => {
                if !preserved {
                    // Moving each root before the anchor in order rebuilds the run left-to-right:
                    // `[… r0, r1, anchor]`.
                    for root in mounted.roots() {
                        if let Err(err) = doc.insert_before(parent, root, anchor) {
                            tracing::warn!(?root, "keyed reorder failed: {err}");
                        }
                    }
                }
                mounted
            }
        };
        if let Some(&first) = mounted.roots().first() {
            anchor = first;
        }
        placed.push((key, mounted));
    }
    placed.reverse();
    *state = placed
        .into_iter()
        .filter_map(|(key, held)| held.release().map(|mounted| (key, mounted)))
        .collect();
}

/// An item [`reconcile`] holds mid-pass, unmounted if dropped. The pass takes every item out of
/// the list first, so a panic partway through unmounts them all rather than leaving their nodes in
/// the DOM while the list holds none of them, which the next pass would mount a second time.
struct Held(Option<Mounted>);

impl Held {
    fn roots(&self) -> Vec<NodeId> {
        self.0.as_ref().map(Mounted::roots).unwrap_or_default()
    }

    fn release(mut self) -> Option<Mounted> {
        self.0.take()
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        if let Some(mounted) = self.0.take() {
            mounted.unmount();
        }
    }
}

/// The driver's mutable state behind one lock: the window math, the items in the DOM (so the
/// measure pass can find each item's node), their keys, and the cross-axis extent measurements were
/// taken at (so a width change can invalidate them).
struct DriverState {
    virt: Virtualizer,
    /// The index of the item in each slot of the window, in DOM order. `None` for an item removed
    /// from the collection whose node the differ has not taken out yet.
    slots: Vec<Option<usize>>,
    keys: Box<dyn KeyTracker>,
    last_cross: Option<u16>,
    /// The part of the scrollport last on screen.
    on_screen: Option<VisibleSlice>,
    /// An item a [`VirtualListRef`] was asked to scroll to past the count, for the next count.
    pending_scroll: Option<usize>,
    /// An offset past the range the last layout measured, which the next layout scrolls to.
    target: Option<Target>,
}

/// An offset the list asked for beyond its scroll range, and what held when it asked.
///
/// Items moved in front of the window push the offset that keeps the view in place past the old
/// range, so `scroll_to` clamps it and leaves the rest to the next layout. Windowing at the
/// clamped offset meanwhile would mount the wrong items for the frame that layout draws.
#[derive(Clone, Copy)]
struct Target {
    offset: u16,
    /// The container's offset as `scroll_to` clamped it.
    clamped: u16,
    /// The container's `max_scroll_y` then. A change means a layout has run since.
    max: u16,
}

impl DriverState {
    /// The offset to window at: the container's, or the target the next layout will scroll it to.
    /// The target is dropped once reached, once a layout has run, or once something else scrolled.
    fn window_offset(&mut self, scrolled: u16, max: Option<u16>) -> u16 {
        match self.target {
            Some(target)
                if scrolled == target.clamped
                    && max == Some(target.max)
                    && scrolled != target.offset =>
            {
                target.offset
            }
            _ => {
                self.target = None;
                scrolled
            }
        }
    }

    /// Renumber the list after its keys moved, and return the offset that keeps the first item on
    /// screen on its row, when the view holds one.
    ///
    /// Nothing is held at offset zero, nor by a container following the end at its end, which the
    /// engine moves to the new end; the list only windows there meanwhile.
    fn renumber(
        &mut self,
        count: usize,
        moved: &[Option<usize>],
        scrolled: u16,
        layout: Option<&LayoutView>,
        follows_end: bool,
    ) -> Option<u16> {
        let new_index = |old: usize| moved.get(old).copied().flatten();
        let held = layout.map(|layout| {
            let offset = self.window_offset(scrolled, Some(layout.max_scroll_y));
            let at_end = follows_end && scrolled >= layout.max_scroll_y;
            let item = (!at_end && offset > 0)
                .then(|| self.surviving_top(offset, layout.scrollport.height, new_index))
                .flatten();
            (at_end, item)
        });

        self.virt.remap(count, new_index);
        for slot in &mut self.slots {
            *slot = slot.and_then(new_index);
        }

        let layout = layout?;
        let (at_end, item) = held?;
        let max = layout.max_scroll_y;
        let end = clamp_cells(
            self.virt
                .total_extent()
                .saturating_sub(u64::from(layout.scrollport.height)),
        );
        if at_end {
            self.aim(end, scrolled, max);
            return None;
        }
        let (index, into) = item?;
        let start = i64::try_from(self.virt.offset_of(index)).unwrap_or(i64::MAX);
        let top = start.saturating_add(into).clamp(0, i64::from(end)) as u16;
        self.aim(top, top.min(max), max);
        Some(top)
    }

    /// Window at `offset` while the container sits at `clamped` and no layout has run.
    fn aim(&mut self, offset: u16, clamped: u16, max: u16) {
        self.target = (offset != clamped).then_some(Target {
            offset,
            clamped,
            max,
        });
    }

    /// The first item on screen at `offset` whose key survives, by its new index, and how many of
    /// its cells are above the offset.
    fn surviving_top(
        &self,
        offset: u16,
        viewport: u16,
        new_index: impl Fn(usize) -> Option<usize>,
    ) -> Option<(usize, i64)> {
        let offset = u64::from(offset);
        let bottom = offset + u64::from(viewport);
        let first = first_ending_after(&self.virt, offset);
        (first..self.virt.count())
            .take_while(|&index| self.virt.offset_of(index) < bottom)
            .find_map(|index| {
                // Negative for an item below the top, once the one at the top has gone.
                let into = i128::from(offset) - i128::from(self.virt.offset_of(index));
                Some((new_index(index)?, i64::try_from(into).unwrap_or(0)))
            })
    }
}

/// The first item whose extent ends after `offset`, or the count when none does.
fn first_ending_after(virt: &Virtualizer, offset: u64) -> usize {
    let (mut low, mut high) = (0, virt.count());
    while low < high {
        let mid = low + (high - low) / 2;
        if virt.offset_of(mid + 1) <= offset {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    low
}

/// Mount a virtualized list: a scroll container holding a lead spacer, the live item window, and a
/// trail spacer, driven by a [`Virtualizer`] off the container's own scroll offset and viewport.
///
/// The item window is a keyed block over a `window` signal the driver writes, so materializing
/// and dematerializing items reuses the identity-preserving differ. The driver runs off engine
/// events (scroll and post-frame) plus a count effect, and touches the DOM **only** when the
/// virtualizer reports a changed window — otherwise a post-frame handler that mutated every frame
/// would keep the renderer permanently awake.
fn mount_virtualized(
    doc: &Document,
    parent: NodeId,
    before: Option<NodeId>,
    view: VirtualizedView,
    scope: &Scope,
) -> Result<Vec<Root>> {
    // The scroll container. We own the structural bits; the caller's style supplies the rest.
    // The engine's scroll anchor would hold the content box, which never moves; the list keeps
    // its place itself, by key.
    let container = doc.create_box();
    place(doc, parent, container, before)?;
    register_remove(doc, parent, container, scope);
    bind_node(
        doc,
        container,
        "style",
        Some(view.style),
        |d, n, mut s: Style| {
            s.flex_direction(FlexDirection::Column);
            s.overflow_y(Overflow::Scroll);
            s.scroll_anchor(false);
            d.set_style(n, &s)
        },
    );

    // An inner content box sized to its children, so items keep their natural height and overflow
    // rather than being shrunk to fit the (smaller) viewport. It is the single child of the scroll
    // container; the spacers and item window live inside it.
    let content = doc.create_box();
    doc.set_style(content, &content_style())?;
    doc.append_child(container, content)?;

    // Sibling order under the content box: lead spacer, the item window, trail spacer.
    let lead = doc.create_box();
    doc.set_style(lead, &spacer_style(0))?;
    doc.append_child(content, lead)?;

    // The materialized items by index and key: written by the driver, read by the keyed differ.
    // Created under the mount scope, so it is disposed with the rest of the subtree.
    let window = state(Vec::<(usize, ErasedKey)>::new());
    let render = view.render;
    let items = View {
        kind: ViewKind::Keyed(KeyedView {
            produce: Box::new(move || {
                window.with(|window| {
                    window
                        .iter()
                        .map(|(index, key)| {
                            let (render, index) = (render.clone(), *index);
                            let item: ItemThunk = Box::new(move || render(index));
                            (key.clone(), item)
                        })
                        .collect()
                })
            }),
        }),
    };
    mount_view(doc, content, None, items, scope)?;

    let trail = doc.create_box();
    doc.set_style(trail, &spacer_style(0))?;
    doc.append_child(content, trail)?;

    let measured = matches!(view.mode, VirtualMode::Measured { .. });
    let virt = match view.mode {
        VirtualMode::Uniform { stride } => Virtualizer::uniform(0, stride, view.overscan),
        VirtualMode::Measured { estimate } => Virtualizer::measured(0, estimate, view.overscan),
    };
    let state = Arc::new(Mutex::new(DriverState {
        virt,
        slots: Vec::new(),
        keys: view.keys,
        last_cross: None,
        on_screen: None,
        pending_scroll: None,
        target: None,
    }));
    if let Some(list) = view.list_ref {
        list.fill(doc, container, state.clone());
        scope.on_cleanup(move || list.release(container));
    }

    // Recompute the window from the current offset and viewport, applying spacer sizes and the new
    // item range only when something changed. In measured mode it first records the real extents of
    // the on-screen items and anchors the offset so measuring an item above the fold does not
    // shift the view.
    let recompute = {
        let doc = doc.clone();
        let state = state.clone();
        Arc::new(move || {
            let layout = doc.node(container).and_then(|node| node.layout);
            let visible = layout.and_then(|layout| visible_scrollport(&doc, container, &layout));
            let scrolled = doc.scroll_offset(container);

            let mut anchor_shift: i64 = 0;
            let (update, aimed) = {
                let mut st = lock(&state);
                // Off screen, keep windowing over the part last seen, so a count change still trims
                // the window but a hidden list keeps its items. Laid out but never seen, window
                // nothing: that sizes the spacers, which is all an unbounded container is.
                if visible.is_some() {
                    st.on_screen = visible;
                }
                let Some(seen) = st.on_screen.or(layout.map(|_| VisibleSlice::default())) else {
                    return;
                };
                let offset = st.window_offset(scrolled.y, layout.map(|l| l.max_scroll_y));

                if measured && let Some(layout) = layout {
                    // Recorded heights are only valid at the width they were measured at: a
                    // narrower container wraps text taller. On a cross-axis change, drop every
                    // measurement and let the on-screen items re-measure below.
                    let cross = layout.scrollport.width;
                    if st.last_cross != Some(cross) {
                        if let Some(cache) = st.virt.cache_mut() {
                            cache.invalidate_all();
                        }
                        st.last_cross = Some(cross);
                    }

                    // Measure the items in the DOM against the layout snapshot. An item that sits
                    // entirely above the viewport top and changes size shifts the visible content,
                    // so its delta is absorbed into the offset (anchoring).
                    let kids = doc.children(content);
                    // kids are [lead, items…, keyed marker, trail], the items in slot order. A
                    // mismatch means the DOM is mid-change — skip this pass.
                    if kids.len() == st.slots.len() + 3 {
                        let slots = st.slots.clone();
                        for (slot, index) in slots.into_iter().enumerate() {
                            let Some(index) = index else {
                                continue;
                            };
                            let item = kids[1 + slot];
                            let height = doc.node(item).and_then(|n| n.layout).map(|l| l.rect);
                            if let Some(rect) = height {
                                let above = st.virt.offset_of(index + 1) <= u64::from(offset);
                                let delta = st.virt.record(index, rect.height);
                                if above {
                                    anchor_shift += delta;
                                }
                            }
                        }
                    }
                }

                let effective = (i64::from(offset) + anchor_shift + i64::from(seen.y))
                    .clamp(0, i64::from(u16::MAX)) as u16;
                let update = st.virt.update(effective, seen.height).map(|update| {
                    let items = update.window.items;
                    st.slots = items.clone().map(Some).collect();
                    let window = items
                        .map(|index| (index, st.keys.key(index)))
                        .collect::<Vec<_>>();
                    (update.window.lead, update.window.trail, window)
                });
                // A measurement above the view moves an offset still waiting on layout with it.
                let aimed = st
                    .target
                    .as_mut()
                    .filter(|_| anchor_shift != 0)
                    .map(|target| {
                        target.offset = offset_by(target.offset, anchor_shift);
                        target.offset
                    });
                (update, aimed)
            };

            if let Some((lead_extent, trail_extent, items)) = update {
                let lead_cells = clamp_cells(lead_extent);
                let trail_cells = clamp_cells(trail_extent);
                let _ = doc.update_style(lead, |s| s.height(Length::Cells(lead_cells)));
                let _ = doc.update_style(trail, |s| s.height(Length::Cells(trail_cells)));
                // Setting the window reruns the keyed differ, mounting and unmounting items.
                window.set(items);
            }

            // Apply the anchoring compensation last, with the lock released — scrolling fires
            // `on_scroll`, which re-enters `recompute`; that pass records nothing new and windows
            // the same range, so it settles at once.
            if let Some(y) = aimed {
                scroll_list(&doc, container, scrolled.x, y);
            } else if anchor_shift != 0 {
                let dy = anchor_shift.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
                let _ = doc.scroll_by(container, 0, dy);
            }
        })
    };

    // Count and key changes resize the collection and recompute — in an effect, so it tracks the
    // signals they read. Runs once at mount, where the container is not yet laid out, so
    // `recompute` skips.
    {
        let state = state.clone();
        let count = view.count;
        let recompute = recompute.clone();
        let doc = doc.clone();
        effect(move || {
            let n = count();
            let scrolled = doc.scroll_offset(container);
            let (pending, held) = {
                let mut st = lock(&state);
                let held = match st.keys.refresh(n) {
                    KeyChange::Kept => {
                        st.virt.set_count(n);
                        None
                    }
                    KeyChange::Moved(moved) => {
                        let layout = doc.node(container).and_then(|node| node.layout);
                        let follows_end = doc
                            .resolved_style(container)
                            .is_ok_and(|style| style.scroll_follow_end);
                        st.renumber(n, &moved, scrolled.y, layout.as_ref(), follows_end)
                    }
                };
                (st.pending_scroll.take(), held)
            };
            if let Some(y) = held {
                scroll_list(&doc, container, scrolled.x, y);
            }
            recompute();
            if let Some(index) = pending {
                scroll_item_into_view(&doc, container, &state, index, false);
            }
        });
    }

    // Offset and viewport changes arrive as engine events, not signals. Scrolling always schedules
    // a frame, so post-frame alone would catch it; on_scroll recomputes *before* that frame paints,
    // so a scroll and the items it reveals land in the same frame.
    {
        let recompute = recompute.clone();
        // `recompute` writes the `window` signal; wrapping keeps that write inline so a scroll
        // and the items it reveals land in the same frame rather than a frame later.
        let handle = doc.on_scroll(container, move |_| with_inline_flush(|| recompute()))?;
        let doc = doc.clone();
        scope.on_cleanup(move || {
            doc.remove_listener(handle);
        });
    }
    {
        let handle = doc.on_post_frame(move |_| with_inline_flush(|| recompute()));
        let doc = doc.clone();
        scope.on_cleanup(move || {
            doc.remove_listener(handle);
        });
    }
    // After the driver's, so a caller's scroll listener sees the items the scroll revealed.
    add_listeners(doc, container, view.listeners, scope)?;

    Ok(vec![Root::Node(container)])
}

/// Scroll a virtual list's container to `y`, logging a failure.
fn scroll_list(doc: &Document, container: NodeId, x: u16, y: u16) {
    if let Err(err) = doc.scroll_to(container, x, y) {
        tracing::warn!(?container, "virtual list scroll failed: {err}");
    }
}

/// `offset` moved by `delta` cells, kept in the range an offset holds.
fn offset_by(offset: u16, delta: i64) -> u16 {
    (i64::from(offset) + delta).clamp(0, i64::from(u16::MAX)) as u16
}

/// The part of a scroll container's scrollport that reaches the screen, as the cells it skips from
/// the scrollport's left and top edges and the width and height left. `None` when none of it is
/// drawn.
///
/// A virtual collection windows over this rather than its whole scrollport. One that nothing bounds
/// is as tall as its content, and windowing over all of it would mount every item.
pub(super) fn visible_scrollport(
    doc: &Document,
    container: NodeId,
    layout: &LayoutView,
) -> Option<VisibleSlice> {
    let screen = doc.screen_rect(container)?;
    let visible = doc.visible_rect(container)?;
    let port = LayoutRect {
        x: screen.x + layout.scrollport.x - layout.rect.x,
        y: screen.y + layout.scrollport.y - layout.rect.y,
        ..layout.scrollport
    };
    let (left, width) = overlap(port.x, port.width, visible.x, visible.width)?;
    let (top, height) = overlap(port.y, port.height, visible.y, visible.height)?;
    Some(VisibleSlice {
        x: left,
        y: top,
        width,
        height,
    })
}

/// What [`visible_scrollport`] finds: offsets from the scrollport's edges, and the extent left.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct VisibleSlice {
    pub(super) x: u16,
    pub(super) y: u16,
    pub(super) width: u16,
    pub(super) height: u16,
}

/// Where the span `other` overlaps the span `base` on one axis, as an offset from `base`'s start
/// and a length. `None` when they do not overlap.
fn overlap(base: i32, base_len: u16, other: i32, other_len: u16) -> Option<(u16, u16)> {
    let start = base.max(other);
    let end = (base + i32::from(base_len)).min(other + i32::from(other_len));
    let offset = u16::try_from(start - base).ok()?;
    let len = u16::try_from(end - start).ok().filter(|&len| len > 0)?;
    Some((offset, len))
}

/// The scroll container's inner content box: a column that sizes to its children and never shrinks,
/// so the item window overflows the viewport rather than being squeezed into it.
fn content_style() -> Style {
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.flex_shrink(0.0);
    style
}

/// A virtual-list spacer: `cells` of main-axis space that must never shrink, so it faithfully
/// holds open the extent of the items it stands in for.
fn spacer_style(cells: u16) -> Style {
    let mut style = Style::new();
    style.height(Length::Cells(cells));
    style.flex_shrink(0.0);
    style
}

/// Clamp a spacer extent to the range a `Length::Cells` holds. A collection tall enough to overflow
/// `u16` saturates rather than wrapping — the scroll range is `u16` anyway.
fn clamp_cells(cells: u64) -> u16 {
    cells.min(u64::from(u16::MAX)) as u16
}

/// The style of a dynamic block's anchor marker: absolute and zero-sized, so it participates
/// in neither flow nor gap and paints nothing.
fn marker_style() -> Style {
    let mut style = Style::new();
    style.position(Position::Absolute { x: 0, y: 0 });
    style.width(Length::Cells(0));
    style.height(Length::Cells(0));
    style
}

/// Lock a mutex, tolerating poison — a panicked holder leaves the guarded content usable
/// rather than propagating the panic, matching the engine's lock discipline.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Attach a builder's listeners to `node` until `scope` is disposed.
fn add_listeners(
    doc: &Document,
    node: NodeId,
    listeners: Vec<ListenerReg>,
    scope: &Scope,
) -> Result<()> {
    for register in listeners {
        let handle = register(doc, node, scope.id())?;
        let doc = doc.clone();
        scope.on_cleanup(move || {
            doc.remove_listener(handle);
        });
    }
    Ok(())
}

/// Apply a source: a constant now, or an effect that reapplies on change. Called with the
/// owner scope entered, so a reactive source's effect is owned by the mount.
fn bind<T, F>(source: Source<T>, apply: F)
where
    T: Send + Sync + 'static,
    F: Fn(T) + Send + Sync + 'static,
{
    match source {
        Source::Static(value) => apply(value),
        Source::Reactive(compute) => {
            effect(move || apply(compute()));
        }
    }
}

/// [`bind`] an optional source to one engine setter on `node`, logging a failed apply under
/// `what`.
fn bind_node<T>(
    doc: &Document,
    node: NodeId,
    what: &'static str,
    source: Option<Source<T>>,
    set: fn(&Document, NodeId, T) -> Result<()>,
) where
    T: Send + Sync + 'static,
{
    let Some(source) = source else {
        return;
    };
    let d = doc.clone();
    bind(source, move |value| {
        if let Err(err) = set(&d, node, value) {
            tracing::warn!(?node, "{what} binding failed: {err}");
        }
    });
}

/// Bind the properties only an input has.
fn bind_input(doc: &Document, node: NodeId, props: InputProps) {
    bind_node(
        doc,
        node,
        "multiline",
        props.multiline,
        Document::set_input_multiline,
    );
    bind_node(doc, node, "mask", props.mask, Document::set_input_mask);
    bind_node(doc, node, "value", props.value, |d, n, value: String| {
        if d.input_value(n)? == value {
            return Ok(());
        }
        d.set_input_value(n, value)
    });
}

/// Place `node` under `parent`, before a sibling when one is given, else appended.
fn place(doc: &Document, parent: NodeId, node: NodeId, before: Option<NodeId>) -> Result<()> {
    match before {
        Some(sibling) => doc.insert_before(parent, node, sibling),
        None => doc.append_child(parent, node),
    }
}

/// Register the node's removal as a scope cleanup, so disposing the owner scope also tears
/// the DOM node out. Redundant removals (a parent's subtree removal beat us to it) are no-ops; a
/// node that has been moved under another parent is left there and logged.
fn register_remove(doc: &Document, parent: NodeId, node: NodeId, scope: &Scope) {
    let doc = doc.clone();
    scope.on_cleanup(move || {
        if doc.parent(node) == Some(parent) {
            // Fails only if the node is removed meanwhile, which leaves nothing to do.
            let _ = doc.remove_node(node);
        } else if doc.node(node).is_some() {
            tracing::warn!(
                ?node,
                ?parent,
                "unmounted node was moved and stays in the document"
            );
        }
    });
}

#[cfg(test)]
mod listener_tests;
#[cfg(test)]
mod props_tests;
#[cfg(test)]
mod reactive_tests;
#[cfg(test)]
mod rebuild_tests;
#[cfg(test)]
mod selection_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod virtual_builder_tests;
#[cfg(test)]
mod virtual_grid_tests;
#[cfg(test)]
mod virtual_list_tests;
