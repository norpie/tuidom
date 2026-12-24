//! Runtime performance metrics.
//!
//! Metrics are collected as data so applications can decide whether to log,
//! graph, or render a small subset of them in their own UI.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::id::NodeId;

mod heap;

pub(crate) use heap::{Allocations, count_allocations, heap_metrics};
pub use heap::{CountingAllocator, HeapMetrics};

/// Amount of detailed instrumentation collected while rendering.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PerformanceDetail {
    /// Collect inexpensive frame, phase, diff, and flush timings.
    #[default]
    Basic,
    /// Also count and time the work inside paint and diff, and log each frame's as
    /// `tracing` debug events, `paint profile` and `diff profile`.
    Detailed,
}

impl PerformanceDetail {
    /// Return whether detailed instrumentation should be collected.
    pub fn is_detailed(self) -> bool {
        matches!(self, Self::Detailed)
    }
}

/// Snapshot of currently collected performance metrics.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct PerformanceSnapshot {
    /// Current instrumentation detail level.
    pub detail: PerformanceDetail,
    /// Most recently calculated frames per second.
    pub fps: f64,
    /// Number of terminal frames recorded so far.
    pub frame_count: u64,
    /// Latest completed frame metrics, if a frame has been rendered.
    pub latest: Option<FrameMetrics>,
    /// Running averages across all recorded frames.
    pub averages: PerformanceAverages,
    /// What the process holds on the heap now, or `None` when [`CountingAllocator`] is not
    /// installed.
    pub heap: Option<HeapMetrics>,
}

/// Metrics for one completed terminal frame.
#[derive(Debug, Clone, Copy, Default)]
#[non_exhaustive]
pub struct FrameMetrics {
    /// Total wall-clock time spent on layout, render, diff, and flush.
    pub frame_time: Duration,
    /// Time spent computing layout.
    pub layout_time: Duration,
    /// Nodes placed by the latest layout, which a frame that skips layout keeps.
    ///
    /// Nodes that are detached or inside a `display: none` subtree are not laid out, so this
    /// can be well below [`Document::node_count`](crate::Document::node_count).
    pub laid_out_nodes: usize,
    /// Renderer metrics for this frame.
    pub render: RenderMetrics,
    /// Style resolutions requested since the previous frame.
    ///
    /// Counted rather than traced. Style resolution runs about once per node per frame, in
    /// the paint-order walk, so a span here would cost more than the work it measured once
    /// anything was listening, and thousands of indistinguishable spans a frame answer no
    /// question anyone has.
    ///
    /// "Since the previous frame" rather than "during it": a resolution triggered by a
    /// style change between frames is counted against the frame that follows it.
    pub style_resolves: u64,
    /// Style resolutions that missed the cache and recomputed, of [`Self::style_resolves`].
    ///
    /// The load-bearing number. In a steady state this is **zero** — the cache holds every
    /// resolved style until something invalidates it — so a frame-after-frame nonzero value
    /// means something is invalidating every frame, which is the one style-resolution
    /// pathology worth catching.
    pub style_cache_misses: u64,
    /// Time the event task spent processing events since the previous frame: input,
    /// post-frame and animation dispatch, and the framework's reactive flush.
    pub event_time: Duration,
    /// Events processed since the previous frame.
    pub events_handled: u64,
    /// Time from receiving the oldest input this frame shows to finishing the frame's flush.
    ///
    /// Input is keys, mouse buttons, pointer moves and the wheel, and only input whose handling
    /// asked for a frame is shown by one, so `None` when the frame shows no input. Covers the
    /// wait in the queue, the handlers, any wait for the frame, and the frame itself.
    pub input_latency: Option<Duration>,
    /// Allocations made while laying out and painting this frame, or `None` when
    /// [`CountingAllocator`] is not installed.
    ///
    /// Counted on the thread doing the work, so other threads never add to it. A frame that
    /// changes nothing should allocate little, so a count that stays high points at waste.
    pub allocations: Option<u64>,
    /// Bytes requested by those allocations.
    pub allocated_bytes: Option<u64>,
}

/// Lock-free counters for style resolution.
///
/// Deliberately not inside [`PerformanceState`]'s mutex: these are incremented thousands
/// of times per frame, and taking a lock at that rate would cost far more than the work
/// being measured. Relaxed ordering throughout is correct because nothing branches on
/// these — they are diagnostic totals, read once per frame, and a count that lands one
/// frame late is not a correctness problem.
#[derive(Debug, Default)]
pub(crate) struct StyleCounters {
    resolves: AtomicU64,
    misses: AtomicU64,
}

impl StyleCounters {
    /// Record one style resolution request, hit or miss.
    pub(crate) fn record_resolve(&self) {
        self.resolves.fetch_add(1, Ordering::Relaxed);
    }

    /// Record one resolution that missed the cache and had to recompute.
    pub(crate) fn record_miss(&self) {
        self.misses.fetch_add(1, Ordering::Relaxed);
    }

    /// Read and reset both counters, returning `(resolves, misses)`.
    pub(crate) fn take(&self) -> (u64, u64) {
        (
            self.resolves.swap(0, Ordering::Relaxed),
            self.misses.swap(0, Ordering::Relaxed),
        )
    }
}

/// Lock-free totals for runtime event processing, kept apart from [`PerformanceState`] for
/// the same reason as [`StyleCounters`].
#[derive(Debug, Default)]
pub(crate) struct EventCounters {
    nanos: AtomicU64,
    handled: AtomicU64,
}

impl EventCounters {
    /// Record one processed event and the time it took.
    pub(crate) fn record(&self, time: Duration) {
        let nanos = u64::try_from(time.as_nanos()).unwrap_or(u64::MAX);
        self.nanos.fetch_add(nanos, Ordering::Relaxed);
        self.handled.fetch_add(1, Ordering::Relaxed);
    }

    /// Read and reset both totals, returning `(time, events)`.
    pub(crate) fn take(&self) -> (Duration, u64) {
        (
            Duration::from_nanos(self.nanos.swap(0, Ordering::Relaxed)),
            self.handled.swap(0, Ordering::Relaxed),
        )
    }
}

/// Running average performance metrics.
#[derive(Debug, Clone, Copy, Default)]
#[non_exhaustive]
pub struct PerformanceAverages {
    /// Average total frame time.
    pub frame_time: Duration,
    /// Average layout time.
    pub layout_time: Duration,
    /// Average renderer time.
    pub render_time: Duration,
    /// Average time spent clearing or preparing the frame grid.
    pub grid_time: Duration,
    /// Average time spent collecting visible DOM paint entries.
    pub dom_collect_time: Duration,
    /// Average time spent painting the DOM into the grid.
    pub dom_paint_time: Duration,
    /// Average time spent diffing old and new grids.
    pub diff_time: Duration,
    /// Average time spent flushing terminal output.
    pub flush_time: Duration,
    /// Average number of dirty cells found by diffing.
    pub diff_dirty_cells: f64,
    /// Average number of cells flushed to the terminal.
    pub cells_flushed: f64,
    /// Average number of nodes laid out.
    pub laid_out_nodes: f64,
    /// Average number of nodes painted.
    pub painted_nodes: f64,
    /// Average time spent processing events between frames.
    pub event_time: Duration,
    /// Average number of events processed between frames.
    pub events_handled: f64,
    /// Average input latency over the frames that showed input, `None` until one has.
    pub input_latency: Option<Duration>,
    /// Average allocations per frame, `None` when [`CountingAllocator`] is not installed.
    pub allocations: Option<f64>,
    /// Average bytes allocated per frame, `None` when [`CountingAllocator`] is not installed.
    pub allocated_bytes: Option<f64>,
}

/// Renderer metrics for one frame.
#[derive(Debug, Clone, Copy, Default)]
#[non_exhaustive]
pub struct RenderMetrics {
    /// Number of dirty cells found by diffing before any full-redraw fallback.
    pub diff_dirty_cells: usize,
    /// Number of cells flushed to the terminal.
    pub cells_flushed: usize,
    /// Terminal flush strategy used for this frame.
    pub flush_mode: FlushMode,
    /// Time spent creating, clearing, or preparing the frame grid.
    pub grid_time: Duration,
    /// Time spent collecting the visible DOM tree into paint entries.
    pub dom_collect_time: Duration,
    /// Nodes painted, after culling.
    pub painted_nodes: usize,
    /// Time spent painting DOM nodes into the grid.
    pub dom_paint_time: Duration,
    /// Time spent diffing old and new grids.
    pub diff_time: Duration,
    /// Time spent flushing terminal output.
    pub flush_time: Duration,
}

impl RenderMetrics {
    /// Total time spent inside the renderer for this frame.
    pub fn render_time(self) -> Duration {
        self.grid_time
            + self.dom_collect_time
            + self.dom_paint_time
            + self.diff_time
            + self.flush_time
    }
}

/// Terminal flush strategy used for a frame.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FlushMode {
    /// Only changed cells were flushed.
    #[default]
    Changes,
    /// The entire screen was redrawn.
    FullRedraw,
}

/// Largest background fill observed during a profiled paint pass.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LargestFillProfile {
    /// Node id that requested the fill.
    pub node_id: NodeId,
    /// Node kind that requested the fill.
    pub node_kind: &'static str,
    /// Requested fill x coordinate before clipping.
    pub x: i32,
    /// Requested fill y coordinate before clipping.
    pub y: i32,
    /// Requested fill width before clipping.
    pub width: u16,
    /// Requested fill height before clipping.
    pub height: u16,
    /// Requested area before clipping.
    pub requested_cells: usize,
    /// Actual grid cells touched after clipping.
    pub clipped_cells: usize,
}

/// Detailed DOM paint instrumentation.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct PaintProfile {
    /// Whether detailed paint instrumentation was enabled for this frame.
    pub enabled: bool,
    /// Number of resolved colors converted or read from the RGB cache.
    ///
    /// Deliberately a count with no matching duration. A resolve is a cache
    /// lookup costing about as much as reading the clock twice, so timing each
    /// one measured the instrumentation rather than the work — the duration this
    /// replaced reported 5.1µs for 150 resolves whose own clock reads accounted
    /// for 5.5µs. Time a region only when its work outweighs a clock pair.
    pub rgb_resolves: usize,
    /// Time spent filling node backgrounds into the grid.
    ///
    /// Timed per call around the fill itself, so a frame of many small fills
    /// carries proportionally more measurement overhead than one of few large
    /// ones — at ~36 calls this reads roughly 15% high, at ~250ns per fill.
    /// Compare against [`background_fill_calls`](Self::background_fill_calls)
    /// before drawing conclusions from a small value.
    pub background_fill_time: Duration,
    /// Number of background fill calls.
    pub background_fill_calls: usize,
    /// Number of grid cells touched by background fills.
    pub filled_cells: usize,
    /// Total requested background fill area before clipping.
    pub requested_fill_cells: usize,
    /// Number of fully opaque background fill calls.
    pub opaque_fill_calls: usize,
    /// Number of cells touched by fully opaque background fills.
    pub opaque_filled_cells: usize,
    /// Largest background fill in this frame.
    pub largest_fill: Option<LargestFillProfile>,
    /// Time spent writing glyphs — text and borders — into the grid.
    pub text_write_time: Duration,
    /// Number of glyph heads written into the grid, including border characters.
    pub glyphs_written: usize,
    /// Time spent formatting input display content before text paint.
    pub input_format_time: Duration,
}

impl PaintProfile {
    pub(crate) fn log(&self) {
        let fill = self.largest_fill;
        tracing::debug!(
            rgb_resolves = self.rgb_resolves,
            background_fill_time = ?self.background_fill_time,
            background_fill_calls = self.background_fill_calls,
            filled_cells = self.filled_cells,
            requested_fill_cells = self.requested_fill_cells,
            opaque_fill_calls = self.opaque_fill_calls,
            opaque_filled_cells = self.opaque_filled_cells,
            largest_fill_node = fill.map(|f| tracing::field::debug(f.node_id)),
            largest_fill_kind = fill.map(|f| f.node_kind),
            largest_fill_x = fill.map(|f| f.x),
            largest_fill_y = fill.map(|f| f.y),
            largest_fill_width = fill.map(|f| f.width),
            largest_fill_height = fill.map(|f| f.height),
            largest_fill_requested_cells = fill.map(|f| f.requested_cells),
            largest_fill_clipped_cells = fill.map(|f| f.clipped_cells),
            text_write_time = ?self.text_write_time,
            glyphs_written = self.glyphs_written,
            input_format_time = ?self.input_format_time,
            "paint profile"
        );
    }
}

/// Detailed frame diff instrumentation.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct DiffProfile {
    /// Whether detailed diff instrumentation was enabled for this frame.
    pub enabled: bool,
    /// Number of rows in the new grid.
    pub rows: usize,
    /// Number of rows skipped by render-provided dirty hints.
    pub hint_skipped_rows: usize,
    /// Number of rows skipped by exact row equality.
    pub unchanged_rows: usize,
    /// Number of rows that required cell-level scanning.
    pub changed_rows: usize,
    /// Number of cells compared inside changed rows.
    pub cells_compared: usize,
    /// Number of dirty cells emitted.
    pub dirty_cells: usize,
    /// Time spent checking row equality.
    pub row_equality_time: Duration,
    /// Time spent scanning cells in changed rows.
    pub cell_scan_time: Duration,
    /// Time spent emitting dirty cells from dirty row buffers.
    pub emit_time: Duration,
}

impl DiffProfile {
    pub(crate) fn log(&self) {
        tracing::debug!(
            rows = self.rows,
            hint_skipped_rows = self.hint_skipped_rows,
            unchanged_rows = self.unchanged_rows,
            changed_rows = self.changed_rows,
            cells_compared = self.cells_compared,
            dirty_cells = self.dirty_cells,
            row_equality_time = ?self.row_equality_time,
            cell_scan_time = ?self.cell_scan_time,
            emit_time = ?self.emit_time,
            "diff profile"
        );
    }
}

/// Mutable performance metrics collector owned by a document.
#[derive(Debug, Clone)]
pub(crate) struct PerformanceState {
    detail: PerformanceDetail,
    fps: f64,
    latest: Option<FrameMetrics>,
    averages: PerformanceAverages,
    frame_count: u64,
    total_frame: Duration,
    total_layout: Duration,
    total_render: Duration,
    total_grid: Duration,
    total_dom_collect: Duration,
    total_dom_paint: Duration,
    total_diff: Duration,
    total_flush: Duration,
    total_diff_dirty_cells: usize,
    total_cells_flushed: usize,
    total_laid_out_nodes: usize,
    total_painted_nodes: usize,
    total_event_time: Duration,
    total_events_handled: u64,
    total_input_latency: Duration,
    input_frames: u64,
    total_allocations: u64,
    total_allocated_bytes: u64,
    counted_frames: u64,
    last_fps_update: Instant,
    frames_since_fps: u64,
}

impl PerformanceState {
    /// Create an empty collector.
    pub(crate) fn new() -> Self {
        Self {
            detail: PerformanceDetail::Basic,
            fps: 0.0,
            latest: None,
            averages: PerformanceAverages::default(),
            frame_count: 0,
            total_frame: Duration::ZERO,
            total_layout: Duration::ZERO,
            total_render: Duration::ZERO,
            total_grid: Duration::ZERO,
            total_dom_collect: Duration::ZERO,
            total_dom_paint: Duration::ZERO,
            total_diff: Duration::ZERO,
            total_flush: Duration::ZERO,
            total_diff_dirty_cells: 0,
            total_cells_flushed: 0,
            total_laid_out_nodes: 0,
            total_painted_nodes: 0,
            total_event_time: Duration::ZERO,
            total_events_handled: 0,
            total_input_latency: Duration::ZERO,
            input_frames: 0,
            total_allocations: 0,
            total_allocated_bytes: 0,
            counted_frames: 0,
            last_fps_update: Instant::now(),
            frames_since_fps: 0,
        }
    }

    /// Return the current instrumentation detail level.
    pub(crate) fn detail(&self) -> PerformanceDetail {
        self.detail
    }

    /// Set the instrumentation detail level.
    pub(crate) fn set_detail(&mut self, detail: PerformanceDetail) {
        self.detail = detail;
    }

    /// Return an immutable public snapshot.
    pub(crate) fn snapshot(&self) -> PerformanceSnapshot {
        PerformanceSnapshot {
            detail: self.detail,
            fps: self.fps,
            frame_count: self.frame_count,
            latest: self.latest,
            averages: self.averages,
            heap: heap_metrics(),
        }
    }

    /// Record metrics for a completed terminal frame.
    pub(crate) fn record(&mut self, frame: FrameMetrics) {
        self.latest = Some(frame);
        let render = frame.render;

        self.frame_count += 1;
        self.total_frame += frame.frame_time;
        self.total_layout += frame.layout_time;
        self.total_render += render.render_time();
        self.total_grid += render.grid_time;
        self.total_dom_collect += render.dom_collect_time;
        self.total_dom_paint += render.dom_paint_time;
        self.total_diff += render.diff_time;
        self.total_flush += render.flush_time;
        self.total_diff_dirty_cells += render.diff_dirty_cells;
        self.total_cells_flushed += render.cells_flushed;
        self.total_laid_out_nodes += frame.laid_out_nodes;
        self.total_painted_nodes += render.painted_nodes;
        self.total_event_time += frame.event_time;
        self.total_events_handled += frame.events_handled;
        if let Some(latency) = frame.input_latency {
            self.total_input_latency += latency;
            self.input_frames += 1;
        }
        if let (Some(count), Some(bytes)) = (frame.allocations, frame.allocated_bytes) {
            self.total_allocations += count;
            self.total_allocated_bytes += bytes;
            self.counted_frames += 1;
        }

        let n = self.frame_count as f64;
        self.averages = PerformanceAverages {
            frame_time: avg(self.total_frame, n),
            layout_time: avg(self.total_layout, n),
            render_time: avg(self.total_render, n),
            grid_time: avg(self.total_grid, n),
            dom_collect_time: avg(self.total_dom_collect, n),
            dom_paint_time: avg(self.total_dom_paint, n),
            diff_time: avg(self.total_diff, n),
            flush_time: avg(self.total_flush, n),
            diff_dirty_cells: self.total_diff_dirty_cells as f64 / n,
            cells_flushed: self.total_cells_flushed as f64 / n,
            laid_out_nodes: self.total_laid_out_nodes as f64 / n,
            painted_nodes: self.total_painted_nodes as f64 / n,
            event_time: avg(self.total_event_time, n),
            events_handled: self.total_events_handled as f64 / n,
            input_latency: (self.input_frames > 0)
                .then(|| avg(self.total_input_latency, self.input_frames as f64)),
            allocations: (self.counted_frames > 0)
                .then(|| self.total_allocations as f64 / self.counted_frames as f64),
            allocated_bytes: (self.counted_frames > 0)
                .then(|| self.total_allocated_bytes as f64 / self.counted_frames as f64),
        };

        self.frames_since_fps += 1;
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_fps_update);
        if elapsed >= Duration::from_millis(250) {
            self.fps = self.frames_since_fps as f64 / elapsed.as_secs_f64();
            self.frames_since_fps = 0;
            self.last_fps_update = now;
        }
    }
}

fn avg(d: Duration, n: f64) -> Duration {
    Duration::from_secs_f64(d.as_secs_f64() / n)
}
