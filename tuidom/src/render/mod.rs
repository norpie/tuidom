//! Renderer — orchestrates paint → diff → flush each frame.

pub(crate) mod diff;
pub(crate) mod grid;
pub(crate) mod paint;
pub(crate) mod placed;
mod terminal;

use std::io;
use std::time::Duration;

pub(crate) use terminal::Terminal;
pub(crate) use terminal::{Outbound, flush_changes_into, flush_full_into, restore_for_panic};

use crate::document::Document;
use crate::image::PlacedImage;
use crate::image::kitty::{KittyShown, KittyUploads};
use crate::lock;
use crate::paint_order::PaintScratch;
use crate::performance::{DiffProfile, FlushMode, PaintProfile, RenderMetrics};
use crate::render::paint::FrameClearBase;
use crate::render::placed::PlacedImages;
use crate::style::CursorShape;
use crate::style::color::{Rgb, RgbCache};

/// Timings for backend-neutral grid rendering.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct GridRenderStats {
    /// Time spent creating the frame grid.
    pub grid_time: Duration,
    /// Time spent collecting the visible DOM tree into a paintable snapshot.
    pub dom_collect_time: Duration,
    /// Nodes collected for painting, after culling.
    pub painted_nodes: usize,
    /// Time spent painting DOM nodes into the grid.
    pub dom_paint_time: Duration,
    /// Detailed instrumentation for DOM painting.
    pub paint_profile: PaintProfile,
}

/// Cursor metadata produced by rendering a focused input node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RenderCursor {
    /// Screen x coordinate in terminal cells.
    pub x: i32,
    /// Screen y coordinate in terminal cells.
    pub y: i32,
    /// Cursor shape requested by style.
    pub shape: CursorShape,
    /// Cursor color derived from the focused node's resolved foreground color.
    pub color: Rgb,
    /// Whether the cursor is shown this frame: false when clipped by the input or the
    /// screen, and in a blink's off phases.
    pub visible: bool,
    /// Whether the terminal draws the cursor. A block in a focused window is painted into
    /// the grid instead.
    pub native: bool,
    /// Whether the cursor is in the blink that follows the window or its input gaining focus.
    pub blinking: bool,
}

/// Backend-neutral render metadata for an existing frame grid.
#[derive(Debug)]
pub(crate) struct RenderGridOutput {
    /// Optional cursor metadata for the frame.
    pub cursor: Option<RenderCursor>,
    /// Base cell state used to clear the frame before painting.
    pub clear_base: FrameClearBase,
    /// Timings for backend-neutral grid rendering.
    pub stats: GridRenderStats,
    /// Images drawn as kitty placeholders.
    pub kitty: Vec<KittyShown>,
    /// Images drawn as marker cells.
    pub placed: Vec<PlacedImage>,
}

/// Paint a laid-out document into an existing grid without flushing to a terminal.
pub(crate) fn render_into_grid(
    doc: &Document,
    grid: &mut grid::Grid,
    rgb_cache: &mut RgbCache,
    scratch: &mut PaintScratch,
) -> RenderGridOutput {
    render_grid(doc, grid, rgb_cache, scratch, true)
}

fn render_grid(
    doc: &Document,
    grid: &mut grid::Grid,
    rgb_cache: &mut RgbCache,
    scratch: &mut PaintScratch,
    clear_grid: bool,
) -> RenderGridOutput {
    // Sits here rather than on `Renderer::paint` so the headless runtime, which
    // reaches paint without going through a `Renderer`, is instrumented by the same span.
    let _span = tracing::debug_span!("render", clear_grid).entered();

    let instrument_paint = lock::mutex(&doc.inner.performance).detail().is_detailed();
    let dom_output = paint::paint(doc, grid, rgb_cache, scratch, instrument_paint, clear_grid);

    RenderGridOutput {
        cursor: dom_output.cursor,
        kitty: dom_output.kitty,
        placed: dom_output.placed,
        clear_base: dom_output.stats.clear_base,
        stats: GridRenderStats {
            grid_time: dom_output.stats.grid_time,
            dom_collect_time: dom_output.stats.collect_time,
            painted_nodes: dom_output.stats.painted_nodes,
            dom_paint_time: dom_output.stats.paint_time,
            paint_profile: dom_output.stats.profile,
        },
    }
}

const FULL_REDRAW_CHANGE_THRESHOLD_NUMERATOR: usize = 1;
const FULL_REDRAW_CHANGE_THRESHOLD_DENOMINATOR: usize = 3;

pub(crate) fn should_flush_full(changed_cells: usize, total_cells: usize) -> bool {
    total_cells > 0
        && changed_cells.saturating_mul(FULL_REDRAW_CHANGE_THRESHOLD_DENOMINATOR)
            > total_cells.saturating_mul(FULL_REDRAW_CHANGE_THRESHOLD_NUMERATOR)
}

/// Orchestrates the render pipeline: paint, diff, and flush to terminal.
pub(crate) struct Renderer {
    terminal: Terminal,
    old_grid: grid::Grid,
    new_grid: grid::Grid,
    old_clear_base: FrameClearBase,
    rgb_cache: RgbCache,
    scratch: PaintScratch,
    uploads: KittyUploads,
    /// Whether kitty commands went through tmux on the last frame, kept for the deletes sent
    /// on drop.
    kitty_through_tmux: bool,
    placed: PlacedImages,
}

impl Renderer {
    /// Create a renderer drawing to `terminal`, with screen-sized grids.
    pub fn new(terminal: Terminal, width: u16, height: u16) -> Self {
        Self {
            terminal,
            old_grid: grid::Grid::new(width, height),
            new_grid: grid::Grid::new(width, height),
            old_clear_base: FrameClearBase::default(),
            rgb_cache: RgbCache::new(),
            scratch: PaintScratch::default(),
            uploads: KittyUploads::default(),
            kitty_through_tmux: false,
            placed: PlacedImages::default(),
        }
    }

    fn kitty_commands(&mut self, doc: &Document, shown: &[KittyShown]) -> Vec<u8> {
        self.kitty_through_tmux = doc.graphics_through_tmux();
        self.uploads.commands(shown, self.kitty_through_tmux)
    }

    /// Paint the laid-out document into the frame being built.
    ///
    /// Separate from flushing so the caller can stop excluding document changes once the
    /// frame is painted, before the terminal write.
    pub fn paint(&mut self, doc: &Document) -> RenderGridOutput {
        render_into_grid(
            doc,
            &mut self.new_grid,
            &mut self.rgb_cache,
            &mut self.scratch,
        )
    }

    /// Diff the painted frame against the previous one and flush the changes.
    pub fn flush_diffed(
        &mut self,
        doc: &Document,
        output: RenderGridOutput,
    ) -> io::Result<RenderMetrics> {
        let grid_stats = output.stats;
        let cursor = output.cursor;

        let clear_base_changed = self.old_clear_base != output.clear_base;
        let dirty_spans = (!clear_base_changed)
            .then(|| (self.old_grid.touched_spans(), self.new_grid.touched_spans()));
        let instrument_diff = lock::mutex(&doc.inner.performance).detail().is_detailed();
        let diff_start = std::time::Instant::now();
        let diff_output = diff::diff_profiled_with_hints(
            &self.old_grid,
            &self.new_grid,
            instrument_diff,
            dirty_spans,
        );
        let diff_time = diff_start.elapsed();
        let changes = diff_output.changes;

        let total_cells = (self.new_grid.width as usize) * (self.new_grid.height as usize);
        let full_redraw = should_flush_full(changes.len(), total_cells);
        let outbound = doc.take_outbound();
        let flush_start = std::time::Instant::now();
        let graphics = self.kitty_commands(doc, &output.kitty);
        let images = self.placed.draws(
            &self.new_grid,
            (!full_redraw).then_some(changes.as_slice()),
            &output.placed,
            self.kitty_through_tmux,
        );
        if full_redraw {
            self.terminal
                .flush_full(&self.new_grid, &graphics, &images, cursor, &outbound)?;
        } else {
            self.terminal
                .flush_changes(&changes, &graphics, &images, cursor, &outbound)?;
        }
        let flush_time = flush_start.elapsed();
        let cells_flushed = if full_redraw {
            total_cells
        } else {
            changes.len()
        };
        let flush_mode = if full_redraw {
            FlushMode::FullRedraw
        } else {
            FlushMode::Changes
        };

        std::mem::swap(&mut self.old_grid, &mut self.new_grid);
        self.old_clear_base = output.clear_base;

        Ok(RenderMetrics {
            diff_dirty_cells: changes.len(),
            cells_flushed,
            flush_mode,
            grid_time: grid_stats.grid_time,
            dom_collect_time: grid_stats.dom_collect_time,
            painted_nodes: grid_stats.painted_nodes,
            dom_paint_time: grid_stats.dom_paint_time,
            paint_profile: grid_stats.paint_profile,
            diff_time,
            diff_profile: diff_output.profile,
            flush_time,
        })
    }

    /// Handle terminal resize — clears and full-redraws the screen.
    pub fn resize(&mut self, width: u16, height: u16) {
        self.old_grid = grid::Grid::new(width, height);
        self.new_grid = grid::Grid::new(width, height);
        self.old_clear_base = FrameClearBase::default();
    }

    /// Flush the painted frame as a full-screen redraw (e.g. after resize), skipping the diff.
    pub fn flush_whole(
        &mut self,
        doc: &Document,
        output: RenderGridOutput,
    ) -> io::Result<RenderMetrics> {
        let grid_stats = output.stats;
        let cursor = output.cursor;

        let outbound = doc.take_outbound();
        let flush_start = std::time::Instant::now();
        let graphics = self.kitty_commands(doc, &output.kitty);
        let images = self.placed.draws(
            &self.new_grid,
            None,
            &output.placed,
            self.kitty_through_tmux,
        );
        self.terminal
            .flush_full(&self.new_grid, &graphics, &images, cursor, &outbound)?;
        let flush_time = flush_start.elapsed();

        let cells = (self.new_grid.width as usize) * (self.new_grid.height as usize);
        std::mem::swap(&mut self.old_grid, &mut self.new_grid);
        self.old_clear_base = output.clear_base;

        Ok(RenderMetrics {
            diff_dirty_cells: cells,
            cells_flushed: cells,
            flush_mode: FlushMode::FullRedraw,
            grid_time: grid_stats.grid_time,
            dom_collect_time: grid_stats.dom_collect_time,
            painted_nodes: grid_stats.painted_nodes,
            dom_paint_time: grid_stats.dom_paint_time,
            paint_profile: grid_stats.paint_profile,
            diff_time: Duration::ZERO,
            diff_profile: DiffProfile::default(),
            flush_time,
        })
    }
}

/// Images the terminal still holds would outlive the app on its screen, so they are deleted
/// before the terminal is restored.
impl Drop for Renderer {
    fn drop(&mut self) {
        let deletes = self.uploads.delete_all(self.kitty_through_tmux);
        if !deletes.is_empty() {
            let _ = self.terminal.write_raw(&deletes);
        }
    }
}
