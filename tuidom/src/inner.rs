//! Internal document state behind `Arc`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

use dashmap::DashMap;
use rustc_hash::FxBuildHasher;
use tokio::sync::{Notify, mpsc};

use crate::animation::driver::AnimationDriver;
use crate::document::selection::SelectionState;
use crate::document::window::WindowFocus;
use crate::event::{FocusKeys, Listener, ScrollKeys, TargetedEventKind};
use crate::id::{NodeId, NodeMap, NodeSet};
use crate::image::{HalfBlockImage, ImageProtocol, NumberedImage};
use crate::layout::{LayoutEngine, LayoutScratch};
use crate::node::{NodeData, NodeLayout, ScrollOffset};
use crate::performance::{EventCounters, PerformanceState, StyleCounters};
use crate::runtime_event::Queued;
use crate::style::{Color, Style};
use crate::terminal::TerminalInfo;

/// Styles merged into a node's resolved style while it is in a pseudo-state.
///
/// One entry per node keeps pseudo-state lookup and cleanup on a single path as
/// more states are added.
/// Merge order is base → focus → active → disabled, so disabled wins on conflict.
#[derive(Debug, Default, Clone)]
pub(crate) struct PseudoStyles {
    pub focus: Option<Style>,
    pub active: Option<Style>,
    pub disabled: Option<Style>,
}

impl PseudoStyles {
    /// Whether no pseudo-style remains, so the entry can be dropped.
    pub fn is_empty(&self) -> bool {
        self.focus.is_none() && self.active.is_none() && self.disabled.is_none()
    }
}

/// One level of the focus context stack.
///
/// A focus context traps focus inside one subtree. Each level remembers its own focused
/// node, so restoring focus when a modal-like context closes is a stack pop rather than a
/// separate bookkeeping path.
#[derive(Debug, Clone, Copy)]
pub(crate) struct FocusContext {
    /// The node whose subtree traps focus.
    pub context: NodeId,

    /// The focused node within this context, if any.
    pub focused: Option<NodeId>,
}

impl FocusContext {
    /// Create a context with nothing focused inside it yet.
    fn new(context: NodeId) -> Self {
        Self {
            context,
            focused: None,
        }
    }
}

/// The stack of focus contexts, innermost last.
///
/// The root context is stored outside the vector so the stack can never be empty and the
/// active context is always reachable without a fallible lookup.
///
/// The active context is the innermost one whose node is not hidden. Hiddenness lives in
/// resolved styles the stack cannot see, so callers pass the hidden context nodes in.
#[derive(Debug)]
pub(crate) struct FocusStack {
    root: FocusContext,
    nested: Vec<FocusContext>,
    /// The context that was active when focus last settled, so a change that hides or shows a
    /// context's node can tell whether the active context moved.
    pub settled: NodeId,
}

impl FocusStack {
    /// Create a stack holding only the document root context.
    pub fn new(root: NodeId) -> Self {
        Self {
            root: FocusContext::new(root),
            nested: Vec::new(),
            settled: root,
        }
    }

    /// The innermost context not in `hidden` — the one that currently traps focus.
    pub fn active(&self, hidden: &[NodeId]) -> &FocusContext {
        self.nested
            .iter()
            .rev()
            .find(|entry| !hidden.contains(&entry.context))
            .unwrap_or(&self.root)
    }

    /// The innermost context not in `hidden`, mutably.
    pub fn active_mut(&mut self, hidden: &[NodeId]) -> &mut FocusContext {
        self.nested
            .iter_mut()
            .rev()
            .find(|entry| !hidden.contains(&entry.context))
            .unwrap_or(&mut self.root)
    }

    /// What the context on `node` remembers as focused, or `None` if no context is on it.
    pub fn focused_in(&self, node: NodeId) -> Option<NodeId> {
        std::iter::once(&self.root)
            .chain(&self.nested)
            .find(|entry| entry.context == node)
            .and_then(|entry| entry.focused)
    }

    /// The node of every nested context, outermost first.
    pub fn nested_nodes(&self) -> Vec<NodeId> {
        self.nested.iter().map(|entry| entry.context).collect()
    }

    /// Push a nested context, which becomes the active one.
    pub fn push(&mut self, context: NodeId) {
        self.nested.push(FocusContext::new(context));
    }

    /// Pop the innermost nested context. Returns `None` for the root context, which is
    /// permanent.
    pub fn pop(&mut self) -> Option<FocusContext> {
        self.nested.pop()
    }

    /// Number of contexts on the stack, counting the permanent root context.
    pub fn depth(&self) -> usize {
        self.nested.len() + 1
    }

    /// Whether `context` is a nested context on the stack.
    pub fn contains(&self, context: NodeId) -> bool {
        self.nested.iter().any(|entry| entry.context == context)
    }

    /// Drop nested contexts whose node no longer satisfies `exists`, innermost first.
    ///
    /// The root context is permanent and is never pruned.
    pub fn prune(&mut self, exists: impl Fn(NodeId) -> bool) {
        while let Some(active) = self.nested.last() {
            if exists(active.context) {
                break;
            }
            self.nested.pop();
        }
    }

    /// Every context on the stack, root first.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut FocusContext> {
        std::iter::once(&mut self.root).chain(self.nested.iter_mut())
    }
}

/// Internal state of a [`Document`](crate::Document).
///
/// Held behind `Arc` for cheap cloning and thread-safe sharing.
/// All fields use interior mutability — no `&mut self` needed.
pub(crate) struct DocumentInner {
    /// Arena mapping [`NodeId`] to [`NodeData`].
    pub nodes: DashMap<NodeId, NodeData, FxBuildHasher>,

    /// Unique identity encoded into handles created by this document.
    pub document_id: u64,

    /// Monotonically increasing counter for the next `NodeId::index`.
    pub next_id: AtomicU64,

    /// Monotonically increasing counter for event listener ids.
    pub next_listener_id: AtomicU64,

    /// Monotonically increasing counter for keyframe animation ids.
    pub next_animation_id: AtomicU64,

    /// The permanent document root node.
    pub root: NodeId,

    /// The focus context stack. Focus lives in the innermost context.
    pub focus_contexts: Mutex<FocusStack>,

    /// Nodes that are allowed to receive focus.
    pub focusable_nodes: Mutex<NodeSet>,

    /// Focusable nodes that Tab and Shift-Tab pass over.
    pub skipped_by_tab: Mutex<NodeSet>,

    /// Keyboard bindings for document-level focus default actions.
    pub focus_keys: Mutex<FocusKeys>,

    /// Keyboard bindings for document-level scroll default actions.
    pub scroll_keys: Mutex<ScrollKeys>,

    /// The last screen cell the pointer was reported at, if it has ever moved.
    ///
    /// A position rather than the node under it: a cached `NodeId` goes stale when the
    /// tree changes beneath a stationary pointer, while re-hit-testing a position at the
    /// moment it is read cannot.
    pub last_pointer: Mutex<Option<(i32, i32)>>,

    /// Per-node styles merged when the node enters a pseudo-state.
    pub pseudo_styles: Mutex<NodeMap<PseudoStyles>>,

    /// The node currently being pressed, if any.
    pub active_node: Mutex<Option<NodeId>>,

    /// Nodes explicitly marked disabled. A node is *effectively* disabled when it or
    /// any ancestor appears here.
    pub disabled_nodes: Mutex<NodeSet>,

    /// Coordinates multi-node tree mutations with tree readers.
    pub tree_mutation: RwLock<()>,

    /// Held by the event task while it processes one runtime event, and by the render task
    /// while it lays out and paints, so a frame never shows an event's changes half applied.
    ///
    /// Async and fair: neither side can starve the other, and waiting never blocks a thread.
    pub frame_gate: tokio::sync::Mutex<()>,

    /// Notification signal — woken when DOM mutations require a re-render.
    pub notify: Notify,

    /// Frames requested so far, so a caller can tell whether some work asked for one.
    pub frame_requests: AtomicU64,

    /// When the oldest input that asked for a frame not yet painted was received.
    pub pending_input: Mutex<Option<Instant>>,

    /// Shutdown signal — triggered by [`Document::quit`].
    pub shutdown: RwLock<bool>,

    /// Sender for queued runtime events.
    pub event_tx: mpsc::UnboundedSender<Queued>,

    /// Receiver for queued runtime events, consumed sequentially by the event loop.
    pub event_rx: tokio::sync::Mutex<mpsc::UnboundedReceiver<Queued>>,

    /// Latest pending terminal resize for the render task.
    pub pending_resize: Mutex<Option<(u16, u16)>>,

    /// Whether a bell is waiting to be emitted by the next flush.
    ///
    /// A flag rather than a count: the flush path owns the output stream, so a
    /// bell rides along with the next frame instead of racing it, and several
    /// bells within one frame are one beep — which is all a terminal can make of
    /// them anyway.
    pub pending_bell: AtomicBool,

    /// Text for the next flush to put on the system clipboard. The last write before a
    /// flush wins, since each would replace the one before it anyway.
    pub pending_clipboard: Mutex<Option<String>>,

    /// Whether a released document selection drag copies its text to the clipboard.
    pub copy_on_select: AtomicBool,

    /// Wakeup for render-task resize handling.
    pub resize_notify: Notify,

    /// Broadcast wakeup for runtime shutdown.
    pub shutdown_notify: Arc<Notify>,

    /// Animation driver for managing transitions.
    pub animation: Arc<Mutex<AnimationDriver>>,

    /// Animation state change signal for waking the render task.
    pub anim_config_changed: Arc<Notify>,

    /// Optional document-wide frame-rate cap. `None` means uncapped.
    pub max_frame_interval: std::sync::RwLock<Option<std::time::Duration>>,

    /// Interval between animation-driven frames. `None` means unlimited.
    pub animation_frame_interval: std::sync::RwLock<Option<std::time::Duration>>,

    /// Manual time source. `None` means real time; the headless runtime freezes
    /// time here so animation tests advance it explicitly.
    pub manual_now: Mutex<Option<Instant>>,

    /// Persistent taffy layout engine and DOM-to-layout-node mapping.
    pub layout: Mutex<LayoutEngine>,

    /// What a layout pass builds, kept for the next pass to reuse. Locked before
    /// [`Self::layout`].
    pub layout_scratch: Mutex<LayoutScratch>,

    /// Latest published layout snapshot, updated atomically after layout computation.
    pub layout_snapshot: RwLock<NodeMap<NodeLayout>>,

    /// The content size last reported for each node with a size-change listener, as width
    /// and height. `None` until its first report.
    pub reported_sizes: Mutex<NodeMap<Option<(u16, u16)>>>,

    /// Each image node's last half-block cells, kept while its image and fitted size hold so
    /// an unchanged image is not resampled every frame. Only paint touches it.
    pub half_block_images: Mutex<NodeMap<HalfBlockImage>>,

    /// The image id each image node is shown under, and the last id handed out.
    pub image_ids: Mutex<(NodeMap<NumberedImage>, u32)>,

    /// Current scroll offset per scroll container. Absent means `(0, 0)`.
    pub scroll_offsets: Mutex<NodeMap<ScrollOffset>>,

    /// The vertical scroll range each `scroll_follow_end` container had at its last layout, so
    /// the next layout can tell whether its offset was at the end. Kept while the container is
    /// hidden, so showing it again does not mistake a scrolled-up offset for the end.
    pub follow_ends: Mutex<NodeMap<u16>>,

    /// Offsets `scroll_to` was asked for beyond the range of the last layout, which the next
    /// layout applies again against its own range, so a scroll into content added since then
    /// lands. Dropped by that layout, by a frame that needs none, and by any other scroll of the
    /// node.
    pub scroll_requests: Mutex<NodeMap<ScrollOffset>>,

    /// Last scroll activity per `WhenScrolling` container, for auto-hide timing.
    ///
    /// Recorded only for containers whose resolved `scrollbar_show` is
    /// `WhenScrolling`, and pruned once their bars have fully faded, so the map
    /// holds only bars that are visible or on their way out.
    pub scroll_activity: Mutex<NodeMap<Instant>>,

    /// The container whose scrollbar is currently grabbed, if any.
    ///
    /// A grabbed `WhenScrolling` bar stays fully visible however long the grip is
    /// held; its fade countdown restarts on release.
    pub scrollbar_grab: Mutex<Option<NodeId>>,

    /// Current document text selection, if any.
    pub selection: Mutex<Option<SelectionState>>,

    /// Document-level selection change listeners.
    pub selection_listeners: Mutex<Vec<Listener>>,

    /// Document-level selection end listeners.
    pub selection_end_listeners: Mutex<Vec<Listener>>,

    /// Collected runtime performance metrics.
    pub performance: Mutex<PerformanceState>,

    /// Targeted event listeners keyed by node and event kind.
    pub targeted_listeners: Mutex<HashMap<(NodeId, TargetedEventKind), Vec<Listener>>>,

    /// Document-wide mouse down observers, before target dispatch.
    pub mouse_down_capture_listeners: Mutex<Vec<Listener>>,

    /// Document-level resize listeners.
    pub resize_listeners: Mutex<Vec<Listener>>,

    /// Document-level post-frame listeners.
    pub post_frame_listeners: Mutex<Vec<Listener>>,

    /// Whether the terminal window holds OS focus, and the cursor blink it started.
    pub window_focus: Mutex<WindowFocus>,

    /// Document-level terminal window focus listeners.
    pub window_focus_listeners: Mutex<Vec<Listener>>,

    /// Document-level terminal window blur listeners.
    pub window_blur_listeners: Mutex<Vec<Listener>>,

    /// Document-level terminal info listeners.
    pub terminal_info_listeners: Mutex<Vec<Listener>>,

    /// Color variables declared on the document — the root of every node's variable scope.
    pub color_vars: Mutex<HashMap<String, Color>>,

    /// Style-resolution counters, read and reset once per frame.
    ///
    /// Outside [`Self::performance`]'s mutex on purpose — style resolution runs thousands
    /// of times a frame, and locking at that rate would cost more than it measures.
    pub style_counters: StyleCounters,

    /// Runtime event processing totals, read and reset once per recorded frame.
    pub event_counters: EventCounters,

    /// The terminal background color the document assumes.
    ///
    /// Declared rather than taken from the probe, since not every terminal reports its own. It
    /// is an assumption used for resolving colors and blending translucent ones — never a color
    /// that gets painted.
    pub terminal_background: Mutex<Color>,

    /// What the probe in [`Document::run`](crate::Document::run) found out about the terminal.
    pub terminal_info: Mutex<Option<TerminalInfo>>,

    /// How images are drawn.
    pub image_protocol: Mutex<ImageProtocol>,

    /// The foreground of every node whose `color` is unset, evaluated at each such node.
    pub default_color: Mutex<Arc<Color>>,

    /// Opaque callback run on the event task when a
    /// [`RuntimeEvent::Flush`](crate::runtime_event::RuntimeEvent::Flush) is processed.
    ///
    /// The engine holds it without knowing what it does — the framework layer registers one
    /// (via [`Document::set_runtime_flush_hook`](crate::Document::set_runtime_flush_hook)) to
    /// route off-thread reactive writes back onto the event task. `None` until registered.
    pub flush_hook: RwLock<Option<Arc<dyn Fn() + Send + Sync>>>,
}

impl DocumentInner {
    /// Allocate the next [`NodeId`] and insert node data into the arena.
    pub fn next_id(&self) -> NodeId {
        let index = self
            .next_id
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        NodeId::scoped(self.document_id, index)
    }

    /// Allocate a new node and return its [`NodeId`].
    pub fn alloc(&self, data: NodeData) -> NodeId {
        let id = self.next_id();
        self.nodes.insert(id, data);
        id
    }
}
