use std::collections::HashMap;
use std::fmt;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use tokio::sync::mpsc::unbounded_channel;
use tokio::sync::{Mutex as TokioMutex, Notify};

use crate::animation::driver::AnimationDriver;
use crate::canvas::CanvasBuffer;
use crate::error::{Result, TuidomError};
use crate::event::{FocusKeys, ScrollKeys};
use crate::event_loop;
use rustc_hash::FxBuildHasher;

use crate::id::{NodeId, NodeMap, NodeSet, next_document_id};
use crate::image::ImageProtocol;
use crate::inner::{DocumentInner, FocusStack};
use crate::layout::LayoutEngine;
use crate::lock;
use crate::node::{NodeData, NodeKind};
use crate::performance::{
    Allocations, EventCounters, FrameMetrics, PerformanceDetail, PerformanceSnapshot,
    PerformanceState, RenderMetrics, StyleCounters,
};
use crate::render::Outbound;
use crate::spans::{self, Span, TextRun};
use crate::style::Color;
use crate::terminal::TerminalInfo;

mod animation;
mod attrs;
mod events;
mod focus;
mod focus_context;
mod image;
pub(crate) mod input;
mod layout;
mod pseudo;
mod runtime;
mod scroll;
pub(crate) mod selection;
mod snapshot;
mod style;
mod tree;
pub(crate) mod window;

pub use selection::SelectionPoint;
pub use snapshot::{DocumentSnapshot, NodeSnapshot};
use window::WindowFocus;

#[cfg(test)]
mod tests;

/// Default interval between animation-driven frames (~60fps).
const DEFAULT_ANIMATION_FRAME_INTERVAL: Duration = Duration::from_nanos(16_666_667);

/// The root container and public API surface for tuidom.
///
/// Wraps an `Arc<DocumentInner>` for cheap cloning. All methods take `&self`
/// and use interior mutability — the document is `Send + Sync` and can be
/// shared across threads. Every document owns a permanent root node that acts
/// as the layout, rendering, and runtime-event entry point.
///
/// # Example
///
/// ```ignore
/// let doc = Document::new()?;
/// let container = doc.create_box()?;
/// doc.append_child(doc.root(), container)?;
/// // ... build tree, register handlers, then:
/// doc.run().await;
/// ```
#[derive(Clone)]
pub struct Document {
    pub(crate) inner: Arc<DocumentInner>,
}

/// Deliberately lock-free, and deliberately not a view of the tree.
///
/// `Debug` is reachable wherever a `Document` is, which includes inside a held
/// `nodes.get_mut` guard — a `tracing::error!("{doc:?}")` in a listener does exactly that.
/// Reading the arena here would take a shard lock under that guard and deadlock, the same
/// hazard the crate's "never dispatch while holding a guard" rule exists to prevent. So
/// this reads only plain and atomic fields, and never `nodes`. Use
/// [`get_node`](Document::get_node) to inspect the tree.
impl fmt::Debug for Document {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Document")
            .field("id", &self.inner.document_id)
            .field("root", &self.inner.root)
            // Monotonic and never reused, so this counts nodes *allocated* over the
            // document's life, not nodes alive now — removing a subtree does not
            // decrement it.
            .field(
                "nodes_allocated",
                &self.inner.next_id.load(Ordering::Relaxed),
            )
            .finish_non_exhaustive()
    }
}

/// Each frame's spans joined: the frames' text, and the runs of each.
fn join_frames(
    frames: impl IntoIterator<Item = impl IntoIterator<Item = Span>>,
) -> (Vec<String>, Vec<Vec<TextRun>>) {
    frames.into_iter().map(spans::join).unzip()
}

impl Document {
    /// Create a new document with a permanent root node.
    pub fn new() -> Result<Self> {
        let (event_tx, event_rx) = unbounded_channel();
        let document_id = next_document_id();
        let root = NodeId::scoped(document_id, 0);
        let nodes: dashmap::DashMap<NodeId, NodeData, FxBuildHasher> = dashmap::DashMap::default();
        nodes.insert(root, NodeData::box_node());

        let document = Self {
            inner: Arc::new(DocumentInner {
                nodes,
                document_id,
                next_id: AtomicU64::new(1),
                next_listener_id: AtomicU64::new(0),
                next_animation_id: AtomicU64::new(0),
                root,
                focus_contexts: Mutex::new(FocusStack::new(root)),
                focusable_nodes: Mutex::new(NodeSet::default()),
                skipped_by_tab: Mutex::new(NodeSet::default()),
                focus_keys: Mutex::new(FocusKeys::default()),
                scroll_keys: Mutex::new(ScrollKeys::default()),
                last_pointer: Mutex::new(None),
                pseudo_styles: Mutex::new(NodeMap::default()),
                active_node: Mutex::new(None),
                disabled_nodes: Mutex::new(NodeSet::default()),
                tree_mutation: RwLock::new(()),
                frame_gate: tokio::sync::Mutex::new(()),
                notify: Notify::new(),
                frame_requests: AtomicU64::new(0),
                pending_input: Mutex::new(None),
                shutdown: RwLock::new(false),
                event_tx,
                event_rx: TokioMutex::new(event_rx),
                pending_resize: Mutex::new(None),
                pending_bell: AtomicBool::new(false),
                pending_clipboard: Mutex::new(None),
                copy_on_select: AtomicBool::new(false),
                resize_notify: Notify::new(),
                shutdown_notify: Arc::new(Notify::new()),
                animation: Arc::new(Mutex::new(AnimationDriver::new())),
                anim_config_changed: Arc::new(Notify::new()),
                max_frame_interval: RwLock::new(None),
                animation_frame_interval: RwLock::new(Some(DEFAULT_ANIMATION_FRAME_INTERVAL)),
                manual_now: Mutex::new(None),
                layout: Mutex::new(LayoutEngine::new()),
                layout_scratch: Mutex::default(),
                layout_snapshot: RwLock::new(NodeMap::default()),
                reported_sizes: Mutex::new(NodeMap::default()),
                half_block_images: Mutex::new(NodeMap::default()),
                image_ids: Mutex::new((NodeMap::default(), 0)),
                scroll_offsets: Mutex::new(NodeMap::default()),
                follow_ends: Mutex::new(NodeMap::default()),
                scroll_requests: Mutex::new(NodeMap::default()),
                scroll_activity: Mutex::new(NodeMap::default()),
                scrollbar_grab: Mutex::new(None),
                selection: Mutex::new(None),
                selection_listeners: Mutex::new(Vec::new()),
                selection_end_listeners: Mutex::new(Vec::new()),
                performance: Mutex::new(PerformanceState::new()),
                style_counters: StyleCounters::default(),
                event_counters: EventCounters::default(),
                targeted_listeners: Mutex::new(HashMap::new()),
                mouse_down_capture_listeners: Mutex::new(Vec::new()),
                resize_listeners: Mutex::new(Vec::new()),
                post_frame_listeners: Mutex::new(Vec::new()),
                window_focus: Mutex::new(WindowFocus::default()),
                window_focus_listeners: Mutex::new(Vec::new()),
                terminal_info_listeners: Mutex::new(Vec::new()),
                window_blur_listeners: Mutex::new(Vec::new()),
                color_vars: Mutex::new(HashMap::new()),
                terminal_background: Mutex::new(Color::black()),
                terminal_info: Mutex::new(None),
                image_protocol: Mutex::new(ImageProtocol::Auto),
                default_color: Mutex::new(Arc::new(Color::white())),
                flush_hook: RwLock::new(None),
            }),
        };
        document.register_layout_node(root)?;
        Ok(document)
    }

    /// Create a new box (generic container) node.
    ///
    /// Returns the [`NodeId`] of the created node.
    pub fn create_box(&self) -> Result<NodeId> {
        let id = self.inner.alloc(NodeData::box_node());
        if let Err(err) = self.register_layout_node(id) {
            self.inner.nodes.remove(&id);
            return Err(err);
        }
        Ok(id)
    }

    /// Create a new text node with the given content.
    ///
    /// Returns the [`NodeId`] of the created node.
    pub fn create_text(&self, content: impl Into<String>) -> Result<NodeId> {
        let id = self.inner.alloc(NodeData::text(content));
        if let Err(err) = self.register_layout_node(id) {
            self.inner.nodes.remove(&id);
            return Err(err);
        }
        Ok(id)
    }

    /// Replace a text node's content.
    ///
    /// Setting the content a node already has is a no-op: no relayout, no
    /// re-render. This makes it safe to call unconditionally from handlers that
    /// re-render on mutation — a post-frame handler included — since an unchanged
    /// write does not schedule another frame.
    ///
    /// # Errors
    ///
    /// Returns an error if `node` does not exist or is not a text node.
    pub fn set_text_content(&self, node: NodeId, content: impl Into<String>) -> Result<()> {
        {
            let mut data = self
                .inner
                .nodes
                .get_mut(&node)
                .ok_or(TuidomError::NodeNotFound { id: node })?;
            let NodeKind::Text {
                content: text,
                runs,
            } = &mut data.kind
            else {
                return Err(TuidomError::NodeNotText { id: node });
            };
            let content = content.into();
            if **text == *content {
                if runs.is_empty() {
                    return Ok(());
                }
                *runs = Arc::new([]);
                drop(data);
                self.request_frame();
                return Ok(());
            }
            *text = Arc::from(content);
            *runs = Arc::new([]);
        }
        self.text_changed(node)
    }

    /// Replace a text node's content with `spans` joined, each drawn in its own
    /// [`SpanStyle`](crate::spans::SpanStyle) over the node's style. See [`spans`](crate::spans).
    ///
    /// Setting the spans a node already has is a no-op, as with
    /// [`set_text_content`](Self::set_text_content). Spans that restyle the same text repaint
    /// without a relayout, since styles never change a glyph's width.
    ///
    /// # Errors
    ///
    /// Returns an error if `node` does not exist or is not a text node.
    pub fn set_text_spans(
        &self,
        node: NodeId,
        spans: impl IntoIterator<Item = Span>,
    ) -> Result<()> {
        let (content, new_runs) = spans::join(spans);
        {
            let mut data = self
                .inner
                .nodes
                .get_mut(&node)
                .ok_or(TuidomError::NodeNotFound { id: node })?;
            let NodeKind::Text {
                content: text,
                runs,
            } = &mut data.kind
            else {
                return Err(TuidomError::NodeNotText { id: node });
            };
            let same_text = **text == *content;
            if same_text && **runs == *new_runs {
                return Ok(());
            }
            *runs = Arc::from(new_runs);
            if same_text {
                drop(data);
                self.request_frame();
                return Ok(());
            }
            *text = Arc::from(content);
        }
        self.text_changed(node)
    }

    fn text_changed(&self, node: NodeId) -> Result<()> {
        // A shrunk content may have orphaned selection offsets pointing past its end.
        self.clamp_selection_to_text(node);
        self.register_layout_node(node)?;
        self.request_frame();
        Ok(())
    }

    /// Create a new frames node: text content cycling on a timer.
    ///
    /// Frames render like text, but the node is measured on its largest frame,
    /// so cycling never reflows the content around it. The current frame is a
    /// function of elapsed time — a lone frames node paces rendering at its own
    /// interval rather than the animation tick rate. A single frame, or a zero
    /// interval, shows frame zero and drives no rendering at all.
    ///
    /// Returns the [`NodeId`] of the created node.
    pub fn create_frames(
        &self,
        frames: impl IntoIterator<Item = impl Into<String>>,
        interval: Duration,
    ) -> Result<NodeId> {
        let frames: Vec<String> = frames.into_iter().map(Into::into).collect();
        let runs = vec![Vec::new(); frames.len()];
        self.create_frames_with_runs(frames, runs, interval)
    }

    /// Create a frames node whose frames are each drawn in spans, like
    /// [`set_text_spans`](Self::set_text_spans) does for text. See [`create_frames`](Self::create_frames).
    ///
    /// Returns the [`NodeId`] of the created node.
    pub fn create_frames_spans(
        &self,
        frames: impl IntoIterator<Item = impl IntoIterator<Item = Span>>,
        interval: Duration,
    ) -> Result<NodeId> {
        let (frames, runs) = join_frames(frames);
        self.create_frames_with_runs(frames, runs, interval)
    }

    fn create_frames_with_runs(
        &self,
        frames: Vec<String>,
        runs: Vec<Vec<TextRun>>,
        interval: Duration,
    ) -> Result<NodeId> {
        let count = frames.len();
        let started = self.now();
        let id = self
            .inner
            .alloc(NodeData::frames(frames, runs, interval, started));
        if let Err(err) = self.register_layout_node(id) {
            self.inner.nodes.remove(&id);
            return Err(err);
        }
        lock::mutex(&self.inner.animation).set_frames_schedule(id, interval, started, count);
        self.inner.anim_config_changed.notify_one();
        self.request_frame();
        Ok(id)
    }

    /// Replace a frames node's frame list.
    ///
    /// The cycle keeps its phase: the current index still counts from the
    /// original start instant, modulo the new frame count. Setting the frames a
    /// node already has is a no-op.
    ///
    /// # Errors
    ///
    /// Returns an error if `node` does not exist or is not a frames node.
    pub fn set_frames(
        &self,
        node: NodeId,
        frames: impl IntoIterator<Item = impl Into<String>>,
    ) -> Result<()> {
        let frames: Vec<String> = frames.into_iter().map(Into::into).collect();
        let runs = vec![Vec::new(); frames.len()];
        self.replace_frames(node, frames, runs)
    }

    /// Replace a frames node's frame list with frames drawn in spans.
    ///
    /// Like [`set_frames`](Self::set_frames), and a no-op for the frames the node already has.
    /// Frames that restyle the same text repaint without a relayout or a change to the
    /// node's schedule.
    ///
    /// # Errors
    ///
    /// Returns an error if `node` does not exist or is not a frames node.
    pub fn set_frames_spans(
        &self,
        node: NodeId,
        frames: impl IntoIterator<Item = impl IntoIterator<Item = Span>>,
    ) -> Result<()> {
        let (frames, runs) = join_frames(frames);
        self.replace_frames(node, frames, runs)
    }

    fn replace_frames(
        &self,
        node: NodeId,
        new_frames: Vec<String>,
        new_runs: Vec<Vec<TextRun>>,
    ) -> Result<()> {
        {
            let mut data = self
                .inner
                .nodes
                .get_mut(&node)
                .ok_or(TuidomError::NodeNotFound { id: node })?;
            let NodeKind::Frames { frames, runs, .. } = &mut data.kind else {
                return Err(TuidomError::NodeNotFrames { id: node });
            };
            let same_text = **frames == *new_frames;
            if same_text && **runs == *new_runs {
                return Ok(());
            }
            if same_text {
                *runs = new_runs.into();
                drop(data);
                self.request_frame();
                return Ok(());
            }
        }
        self.update_frames(node, |frames, runs, _, _| {
            *frames = new_frames.into();
            *runs = new_runs.into();
        })
    }

    /// Change a frames node's flip interval.
    ///
    /// Setting the interval the node has is a no-op.
    ///
    /// # Errors
    ///
    /// Returns an error if `node` does not exist or is not a frames node.
    pub fn set_frames_interval(&self, node: NodeId, new_interval: Duration) -> Result<()> {
        {
            let data = self
                .inner
                .nodes
                .get(&node)
                .ok_or(TuidomError::NodeNotFound { id: node })?;
            let NodeKind::Frames { interval, .. } = &data.kind else {
                return Err(TuidomError::NodeNotFrames { id: node });
            };
            if *interval == new_interval {
                return Ok(());
            }
        }
        self.update_frames(node, |_, _, interval, _| *interval = new_interval)
    }

    /// The frame index a frames node is currently showing.
    ///
    /// # Errors
    ///
    /// Returns an error if `node` does not exist or is not a frames node.
    pub fn current_frame(&self, node: NodeId) -> Result<usize> {
        let data = self
            .inner
            .nodes
            .get(&node)
            .ok_or(TuidomError::NodeNotFound { id: node })?;
        let NodeKind::Frames {
            frames,
            interval,
            started,
            ..
        } = &data.kind
        else {
            return Err(TuidomError::NodeNotFrames { id: node });
        };
        Ok(crate::node::frames_index(
            frames.len(),
            *interval,
            *started,
            self.now(),
        ))
    }

    /// Mutate a frames node's data, then refresh measurement, schedule, and paint.
    fn update_frames(
        &self,
        node: NodeId,
        mutate: impl FnOnce(&mut Arc<[String]>, &mut Arc<[Vec<TextRun>]>, &mut Duration, &mut Instant),
    ) -> Result<()> {
        let (interval, started, count) = {
            let mut data = self
                .inner
                .nodes
                .get_mut(&node)
                .ok_or(TuidomError::NodeNotFound { id: node })?;
            let NodeKind::Frames {
                frames,
                runs,
                interval,
                started,
            } = &mut data.kind
            else {
                return Err(TuidomError::NodeNotFrames { id: node });
            };
            mutate(frames, runs, interval, started);
            (*interval, *started, frames.len())
        };

        // The largest frame may have changed, so the measure context must too.
        self.register_layout_node(node)?;
        lock::mutex(&self.inner.animation).set_frames_schedule(node, interval, started, count);
        self.inner.anim_config_changed.notify_one();
        self.request_frame();
        Ok(())
    }

    /// Create a new editable input node with the given content.
    ///
    /// Returns the [`NodeId`] of the created node. Input nodes are focusable
    /// by default.
    pub fn create_input(&self, content: impl Into<String>) -> Result<NodeId> {
        let id = self.inner.alloc(NodeData::input(content));
        if let Err(err) = self.register_layout_node(id) {
            self.inner.nodes.remove(&id);
            return Err(err);
        }
        lock::mutex(&self.inner.focusable_nodes).insert(id);
        Ok(id)
    }

    /// Create a new canvas node: cells the app draws with [`set_canvas`](Self::set_canvas).
    ///
    /// A canvas lays out like a box, except that an axis its style leaves unset takes the
    /// buffer's size, and it takes no children. The buffer is a preferred size, not a minimum:
    /// flex can shrink a canvas below it, cropping what it shows, unless `flex_shrink` is zero.
    /// It starts with an empty zero-by-zero buffer.
    ///
    /// Returns the [`NodeId`] of the created node.
    pub fn create_canvas(&self) -> Result<NodeId> {
        let id = self.inner.alloc(NodeData::canvas());
        if let Err(err) = self.register_layout_node(id) {
            self.inner.nodes.remove(&id);
            return Err(err);
        }
        Ok(id)
    }

    /// Replace a canvas node's buffer.
    ///
    /// The buffer is drawn from the node's content origin, cropped to its content box. A
    /// buffer equal to the one the node has is a no-op, so redrawing from a size change or
    /// post-frame handler does not schedule frames on its own.
    ///
    /// # Errors
    ///
    /// Returns an error if `node` does not exist or is not a canvas node.
    pub fn set_canvas(&self, node: NodeId, buffer: CanvasBuffer) -> Result<()> {
        let resized = {
            let Some(mut data) = self.inner.nodes.get_mut(&node) else {
                return Err(TuidomError::NodeNotFound { id: node });
            };
            let NodeKind::Canvas { buffer: current } = &mut data.kind else {
                return Err(TuidomError::NodeNotCanvas { id: node });
            };
            if **current == buffer {
                return Ok(());
            }
            let resized = (current.width(), current.height()) != (buffer.width(), buffer.height());
            *current = Arc::new(buffer);
            resized
        };

        if resized {
            self.register_layout_node(node)?;
        }
        self.request_frame();
        Ok(())
    }

    /// Get the permanent document root node.
    ///
    /// The root is created by [`Document::new`], always exists, cannot be
    /// reparented or removed, and is the entry point for layout, rendering, and
    /// runtime events.
    pub fn root(&self) -> NodeId {
        self.inner.root
    }

    /// Trigger shutdown of the render loop.
    pub fn quit(&self) {
        *lock::rw_write(&self.inner.shutdown) = true;
        self.inner.notify.notify_waiters();
        self.inner.resize_notify.notify_waiters();
        self.inner.anim_config_changed.notify_waiters();
        self.inner.shutdown_notify.notify_waiters();
    }

    /// Ring the terminal bell.
    ///
    /// The bell is emitted by the next flush rather than written immediately: the
    /// render task owns the output stream, and a byte written from another thread
    /// could land in the middle of an escape sequence and corrupt it. Calling this
    /// schedules a frame, so a bell still reaches the terminal when nothing on
    /// screen changed.
    ///
    /// Several calls before that frame produce one bell — which is all a terminal
    /// can make of them anyway. What the bell *does* is the terminal's choice: a
    /// sound, a visual flash, or nothing at all.
    pub fn bell(&self) {
        self.inner.pending_bell.store(true, Ordering::SeqCst);
        self.request_frame();
    }

    /// Put `text` on the system clipboard.
    ///
    /// Written as an OSC 52 sequence by the next flush, like [`bell`](Self::bell), and
    /// scheduling a frame the same way. Several calls before that flush send only the last
    /// text. The engine only writes the clipboard; it never reads it, since a terminal that
    /// answers an OSC 52 query at all may ask the user first.
    ///
    /// Whether the text arrives is the terminal's choice: most accept OSC 52, some only when
    /// configured to, and some cap its length. Inside tmux it reaches the outer terminal with
    /// tmux's `set-clipboard on`.
    pub fn copy_to_clipboard(&self, text: impl Into<String>) {
        *lock::mutex(&self.inner.pending_clipboard) = Some(text.into());
        self.request_frame();
    }

    /// What is known about the terminal.
    ///
    /// `None` until [`run`](Self::run) has probed it, which happens after any code that
    /// builds the document before calling `run`; listen with
    /// [`on_terminal_info`](Self::on_terminal_info) to learn when it arrives.
    /// [`TerminalInfo::from_env`] is available earlier, as a guess.
    pub fn terminal(&self) -> Option<TerminalInfo> {
        lock::mutex(&self.inner.terminal_info).clone()
    }

    /// Ask the render task for a frame.
    pub(crate) fn request_frame(&self) {
        self.inner.frame_requests.fetch_add(1, Ordering::Relaxed);
        self.inner.notify.notify_one();
    }

    /// Hold an input that asked for a frame until a frame shows it, keeping the oldest held.
    pub(crate) fn hold_input(&self, received: Instant) {
        let mut pending = lock::mutex(&self.inner.pending_input);
        *pending = Some(pending.map_or(received, |held| held.min(received)));
    }

    /// Claim the held input for the frame being painted, returning when it was received.
    pub(crate) fn take_held_input(&self) -> Option<Instant> {
        lock::mutex(&self.inner.pending_input).take()
    }

    /// Claim a pending bell for the frame being flushed.
    pub(crate) fn take_pending_bell(&self) -> bool {
        self.inner.pending_bell.swap(false, Ordering::SeqCst)
    }

    /// Claim a pending clipboard write for the frame being flushed.
    pub(crate) fn take_pending_clipboard(&self) -> Option<String> {
        lock::mutex(&self.inner.pending_clipboard).take()
    }

    /// Claim everything pending for the frame being flushed to send besides its cells.
    pub(crate) fn take_outbound(&self) -> Outbound {
        Outbound {
            bell: self.take_pending_bell(),
            clipboard: self.take_pending_clipboard(),
        }
    }

    /// Return the latest collected performance metrics.
    pub fn performance_snapshot(&self) -> PerformanceSnapshot {
        lock::mutex(&self.inner.performance).snapshot()
    }

    /// Set the amount of performance instrumentation collected while rendering.
    pub fn set_performance_detail(&self, detail: PerformanceDetail) {
        lock::mutex(&self.inner.performance).set_detail(detail);
        self.request_frame();
    }

    /// Record rendering metrics for the public performance API. `input` is when the input the
    /// frame shows was received, as claimed at paint, and `allocations` what its layout and
    /// paint allocated.
    pub(crate) fn record_frame_metrics(
        &self,
        frame_time: Duration,
        layout_time: Duration,
        render: RenderMetrics,
        input: Option<Instant>,
        allocations: Option<Allocations>,
    ) {
        // Taken here rather than inside the lock so the counters are read and reset at
        // exactly one point per frame, whichever runtime drove it — the event loop and the
        // headless harness both land here.
        let (style_resolves, style_cache_misses) = self.inner.style_counters.take();
        let (event_time, events_handled) = self.inner.event_counters.take();
        let frame = FrameMetrics {
            frame_time,
            layout_time,
            laid_out_nodes: lock::rw_read(&self.inner.layout_snapshot).len(),
            render,
            style_resolves,
            style_cache_misses,
            event_time,
            events_handled,
            input_latency: input.map(|received| received.elapsed()),
            allocations: allocations.map(|counted| counted.count),
            allocated_bytes: allocations.map(|counted| counted.bytes),
        };
        lock::mutex(&self.inner.performance).record(frame);
    }

    /// Run the render + event loop until [`quit`](Self::quit) is called.
    ///
    /// Consumes the document. Clone it first if you need to keep a handle
    /// for event handlers or other tasks.
    pub async fn run(self) -> io::Result<()> {
        event_loop::run(self).await
    }

    /// Set a document-wide maximum frame rate.
    ///
    /// `None` disables the cap, which is the default. Non-finite or non-positive
    /// values are treated as `None`.
    pub fn set_max_fps(&self, fps: Option<f64>) {
        let interval = fps
            .filter(|fps| fps.is_finite() && *fps > 0.0)
            .and_then(|fps| Duration::try_from_secs_f64(1.0 / fps).ok());
        *lock::rw_write(&self.inner.max_frame_interval) = interval;
        self.request_frame();
    }

    /// Set the rate at which active animations drive frames.
    ///
    /// Defaults to ~60fps. `None` removes the pacing entirely, rendering
    /// animation frames as fast as the runtime allows — useful as a stress
    /// test, pathological as a default. Non-finite or non-positive values are
    /// treated as `None`. The [`set_max_fps`](Self::set_max_fps) cap still
    /// applies on top if stricter.
    ///
    /// This only paces animation-driven frames: an idle document stays fully
    /// passive regardless of this setting.
    pub fn set_animation_fps(&self, fps: Option<f64>) {
        let interval = fps
            .filter(|fps| fps.is_finite() && *fps > 0.0)
            .and_then(|fps| Duration::try_from_secs_f64(1.0 / fps).ok());
        *lock::rw_write(&self.inner.animation_frame_interval) = interval;
        self.inner.anim_config_changed.notify_one();
    }

    // ------------------------------------------------------------------
    // Time
    // ------------------------------------------------------------------

    /// The document's current time — real time, or manual time when frozen.
    ///
    /// Every animation timestamp flows from here, so freezing the clock makes
    /// interpolated values exact instead of racing the wall clock.
    pub(crate) fn now(&self) -> Instant {
        lock::mutex(&self.inner.manual_now).unwrap_or_else(Instant::now)
    }

    /// Freeze the document clock at the current instant.
    ///
    /// Used by the headless runtime: from here on, time only moves through
    /// [`advance_manual_time`](Self::advance_manual_time).
    pub(crate) fn enable_manual_time(&self) {
        let mut manual = lock::mutex(&self.inner.manual_now);
        if manual.is_none() {
            *manual = Some(Instant::now());
        }
    }

    /// Advance the frozen document clock.
    pub(crate) fn advance_manual_time(&self, delta: Duration) {
        let mut manual = lock::mutex(&self.inner.manual_now);
        if let Some(now) = manual.as_mut() {
            *now += delta;
        }
    }
}
