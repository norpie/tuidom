use std::fmt;
use std::io;
use std::time::{Duration, Instant};

use crate::document::Document;
use crate::error::Result;
use crate::event::{
    KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, ResizeEvent, WheelEvent,
};
use crate::image::PlacedImage;
use crate::image::kitty::KittyUploads;
use crate::lock;
use crate::paint_order::PaintScratch;
use crate::performance::{Allocations, FlushMode, RenderMetrics, count_allocations};
use crate::render::diff::diff_profiled_with_hints;
use crate::render::grid::{Cell, CellContent, Grid};
use crate::render::paint::FrameClearBase;
use crate::render::placed::PlacedImages;
use crate::render::{
    RenderCursor, flush_changes_into, flush_full_into, render_into_grid, should_flush_full,
};
use crate::runtime_event::{
    Queued, RuntimeEvent, RuntimeEventState, SIZE_CHANGE_ROUNDS, drain_and_coalesce,
    process_queued, process_runtime_event, take_size_changes,
};
use crate::style::CursorShape;
use crate::style::color::{Rgb, RgbCache};
use crate::terminal::TerminalInfo;

/// A terminal-free runtime harness for deterministic layout, paint, and input tests.
pub struct HeadlessRuntime {
    doc: Document,
    width: u16,
    height: u16,
    grid: Option<Grid>,
    /// The buffer [`render_flushed`](HeadlessRuntime::render_flushed) paints the
    /// next frame into, so the frame being diffed against stays intact. Only
    /// allocated once that path is used.
    spare_grid: Option<Grid>,
    flush_clear_base: Option<FrameClearBase>,
    flush_output: Vec<u8>,
    cursor: Option<RenderCursor>,
    rgb_cache: RgbCache,
    scratch: PaintScratch,
    event_state: RuntimeEventState,
    kitty_uploads: KittyUploads,
    placed: Vec<PlacedImage>,
    placed_images: PlacedImages,
}

/// Reports the harness's configuration, not its buffers.
///
/// A rendered grid is `width × height` cells, so printing one would dwarf whatever it was
/// printed beside. [`cell`](HeadlessRuntime::cell) and
/// [`screen_region`](HeadlessRuntime::screen_region) are how a test inspects cells.
impl fmt::Debug for HeadlessRuntime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HeadlessRuntime")
            .field("doc", &self.doc)
            .field("width", &self.width)
            .field("height", &self.height)
            .field("rendered", &self.grid.is_some())
            .finish_non_exhaustive()
    }
}

impl HeadlessRuntime {
    /// The images the last frame drew as marker cells.
    #[cfg(test)]
    pub(crate) fn placed_images(&self) -> &[PlacedImage] {
        &self.placed
    }

    /// Create a headless runtime for `doc` with the given screen dimensions.
    ///
    /// Freezes the document clock: animations only progress through
    /// [`advance_time`](Self::advance_time), so interpolated values in tests are
    /// exact instead of racing the wall clock.
    pub fn new(doc: Document, width: u16, height: u16) -> Self {
        doc.enable_manual_time();
        Self {
            doc,
            width,
            height,
            grid: None,
            spare_grid: None,
            flush_clear_base: None,
            flush_output: Vec::new(),
            kitty_uploads: KittyUploads::default(),
            placed: Vec::new(),
            placed_images: PlacedImages::default(),
            cursor: None,
            rgb_cache: RgbCache::new(),
            scratch: PaintScratch::default(),
            event_state: RuntimeEventState::default(),
        }
    }

    /// Advance the frozen document clock.
    ///
    /// Active transitions and animations progress by exactly `delta`; finished
    /// ones settle and dispatch their end and iteration events through the
    /// shared runtime path. The next [`render`](Self::render) shows the frame
    /// as it would look at the advanced instant.
    pub fn advance_time(&mut self, delta: Duration) {
        self.doc.advance_manual_time(delta);
        for event in self.doc.run_animation_upkeep() {
            process_runtime_event(&self.doc, event, &mut self.event_state);
        }
    }

    /// Drain and process the queued runtime events, including any queued flush request.
    ///
    /// Simulated input is processed inline, so the runtime-event queue is normally empty; the
    /// live `run()` loop is the only thing that drains it. A flush requested off the event task
    /// with [`Document::request_runtime_flush`](crate::Document::request_runtime_flush) lands on
    /// that queue, so tests need a way to service it without a terminal. This drains everything
    /// queued — through the same coalescing the live loop uses — and processes it on the calling
    /// (event-task) side.
    pub fn pump(&mut self) {
        // The document owns the receiver; in a headless test nothing else contends for it, so the
        // non-blocking lock always succeeds. If it somehow did not, there is nothing to drain.
        let Ok(mut rx) = self.doc.inner.event_rx.try_lock() else {
            return;
        };
        let Ok(first) = rx.try_recv() else {
            return;
        };
        let batch = drain_and_coalesce(first, &mut rx);
        drop(rx);
        for event in batch {
            process_queued(&self.doc, event, &mut self.event_state);
        }
    }

    /// Return the document driven by this runtime.
    pub fn document(&self) -> &Document {
        &self.doc
    }

    /// Return the current screen width in terminal cells.
    pub fn width(&self) -> u16 {
        self.width
    }

    /// Return the current screen height in terminal cells.
    pub fn height(&self) -> u16 {
        self.height
    }

    /// Update the screen dimensions and dispatch a document-level resize event.
    pub fn resize(&mut self, width: u16, height: u16) {
        self.width = width;
        self.height = height;
        self.grid = None;
        self.spare_grid = None;
        self.flush_clear_base = None;
        self.cursor = None;
        self.doc.dispatch_resize(ResizeEvent { width, height });
    }

    /// Compute layout and paint the document into the inspectable screen buffer.
    ///
    /// Records frame metrics for the performance API and dispatches the post-frame
    /// event through the shared runtime path, so both are observable in tests.
    /// Diff and flush metrics stay zero — headless frames are painted, not flushed.
    pub fn render(&mut self) -> Result<()> {
        let frame_start = Instant::now();

        let mut allocations = None;
        let layout_start = Instant::now();
        let events = self.lay_out(&mut allocations)?;
        let layout_time = layout_start.elapsed();

        // Painted into the frame the last render left behind, which the paint pass
        // clears first — the same buffer reuse the terminal renderer does with its two
        // grids. Allocating a fresh grid per frame is a large share of a headless
        // frame's cost, and it would be cost no real backend pays.
        let mut grid = match self.grid.take() {
            Some(grid) if grid.width == self.width && grid.height == self.height => grid,
            _ => Grid::new(self.width, self.height),
        };
        let input = self.doc.take_held_input();
        let output = count_allocations(&mut allocations, || {
            render_into_grid(&self.doc, &mut grid, &mut self.rgb_cache, &mut self.scratch)
        });
        self.cursor = output.cursor;
        self.placed = output.placed.clone();
        self.grid = Some(grid);

        let stats = RenderMetrics {
            grid_time: output.stats.grid_time,
            dom_collect_time: output.stats.dom_collect_time,
            painted_nodes: output.stats.painted_nodes,
            dom_paint_time: output.stats.dom_paint_time,
            ..RenderMetrics::default()
        };
        self.doc.record_frame_metrics(
            frame_start.elapsed(),
            layout_time,
            stats,
            input,
            allocations,
        );
        self.dispatch_after_frame(events);
        Ok(())
    }

    /// Render a frame the way the terminal renderer does: paint, diff against the
    /// previous frame, and encode the result as terminal output into an in-memory
    /// buffer readable with [`flush_output`](Self::flush_output).
    ///
    /// [`render`](Self::render) stops after painting, which leaves the diff and
    /// flush stages — a large share of a real frame — unexercised and
    /// unassertable. This runs them against a byte sink instead of a tty, so the
    /// escape output a terminal would receive can be measured and inspected
    /// without one. Cell inspection works the same as after `render`.
    ///
    /// Returns `io::Result` rather than [`Result`] because it drives the same
    /// writer-facing code a real terminal does; layout errors are wrapped the
    /// way the event loop wraps them.
    pub fn render_flushed(&mut self) -> io::Result<()> {
        let frame_start = Instant::now();

        let mut allocations = None;
        let layout_start = Instant::now();
        let events = self.lay_out(&mut allocations).map_err(io::Error::other)?;
        let layout_time = layout_start.elapsed();

        // Two grids alternating, like the renderer's: the frame being painted
        // cannot be the frame being diffed against.
        let mut new_grid = match self.spare_grid.take() {
            Some(grid) if grid.width == self.width && grid.height == self.height => grid,
            _ => Grid::new(self.width, self.height),
        };
        let input = self.doc.take_held_input();
        let output = count_allocations(&mut allocations, || {
            render_into_grid(
                &self.doc,
                &mut new_grid,
                &mut self.rgb_cache,
                &mut self.scratch,
            )
        });
        self.cursor = output.cursor;
        self.placed = output.placed.clone();

        let previous = self
            .grid
            .take()
            .filter(|grid| grid.width == self.width && grid.height == self.height);
        // No previous frame means nothing to diff against. A changed clear base
        // does *not* skip the diff — it only invalidates the dirty-span hints, so
        // the scan still runs, just over every row. Conflating the two would hide
        // the diff's cost on exactly the frames where it does the most work.
        let diffable = previous.as_ref();
        let hints_valid = self.flush_clear_base == Some(output.clear_base);

        let instrument = lock::mutex(&self.doc.inner.performance)
            .detail()
            .is_detailed();
        let total_cells = (new_grid.width as usize) * (new_grid.height as usize);

        let mut metrics = RenderMetrics {
            grid_time: output.stats.grid_time,
            dom_collect_time: output.stats.dom_collect_time,
            painted_nodes: output.stats.painted_nodes,
            dom_paint_time: output.stats.dom_paint_time,
            ..RenderMetrics::default()
        };

        self.flush_output.clear();
        let changes = match diffable {
            Some(old) => {
                let diff_start = Instant::now();
                let diff_output = diff_profiled_with_hints(
                    old,
                    &new_grid,
                    instrument,
                    hints_valid.then(|| (old.touched_spans(), new_grid.touched_spans())),
                );
                metrics.diff_time = diff_start.elapsed();
                Some(diff_output.changes)
            }
            None => None,
        };

        let full_redraw = match &changes {
            Some(changes) => should_flush_full(changes.len(), total_cells),
            None => true,
        };

        let outbound = self.doc.take_outbound();
        let flush_start = Instant::now();
        let tmux = self.doc.graphics_through_tmux();
        let graphics = self.kitty_uploads.commands(&output.kitty, tmux);
        let images = self.placed_images.draws(
            &new_grid,
            changes.as_deref().filter(|_| !full_redraw),
            &output.placed,
            tmux,
        );
        match (&changes, full_redraw) {
            (Some(changes), false) => flush_changes_into(
                &mut self.flush_output,
                changes,
                &graphics,
                &images,
                self.cursor,
                &outbound,
            )?,
            _ => flush_full_into(
                &mut self.flush_output,
                &new_grid,
                &graphics,
                &images,
                self.cursor,
                &outbound,
            )?,
        }
        metrics.flush_time = flush_start.elapsed();

        metrics.diff_dirty_cells = changes.as_ref().map_or(total_cells, Vec::len);
        metrics.cells_flushed = if full_redraw {
            total_cells
        } else {
            metrics.diff_dirty_cells
        };
        metrics.flush_mode = if full_redraw {
            FlushMode::FullRedraw
        } else {
            FlushMode::Changes
        };

        self.spare_grid = previous;
        self.grid = Some(new_grid);
        self.flush_clear_base = Some(output.clear_base);

        self.doc.record_frame_metrics(
            frame_start.elapsed(),
            layout_time,
            metrics,
            input,
            allocations,
        );
        self.dispatch_after_frame(events);
        Ok(())
    }

    /// Dispatch what the live loop queues once a frame is painted: the scroll events the
    /// layout's re-clamps owe, then post-frame.
    /// Lay out for a frame as the terminal runtime does: size changes reach their listeners and
    /// layout runs again before the frame paints, up to the same number of rounds. Returns the
    /// events left for after the frame. What layout allocates goes to `allocations`; the size
    /// change listeners run between rounds are left out, as the live loop leaves them out.
    fn lay_out(&mut self, allocations: &mut Option<Allocations>) -> Result<Vec<RuntimeEvent>> {
        let mut deferred = Vec::new();
        for round in 0..=SIZE_CHANGE_ROUNDS {
            let mut events = count_allocations(allocations, || {
                self.doc.compute_layout_for_frame(self.width, self.height)
            })?;
            let size_changes = take_size_changes(&mut events);
            deferred.extend(events);
            if size_changes.is_empty() || round == SIZE_CHANGE_ROUNDS {
                deferred.extend(size_changes);
                break;
            }
            for event in size_changes {
                process_runtime_event(&self.doc, event, &mut self.event_state);
            }
        }
        Ok(deferred)
    }

    fn dispatch_after_frame(&mut self, events: Vec<RuntimeEvent>) {
        for event in events {
            process_runtime_event(&self.doc, event, &mut self.event_state);
        }
        if let Some(event) = self.doc.pending_post_frame_event() {
            process_runtime_event(
                &self.doc,
                RuntimeEvent::PostFrame(Box::new(event)),
                &mut self.event_state,
            );
        }
    }

    /// Return the terminal output the last [`render_flushed`](Self::render_flushed)
    /// produced — the exact bytes a terminal would have received.
    ///
    /// Empty before the first flushed render.
    pub fn flush_output(&self) -> &[u8] {
        &self.flush_output
    }

    /// Return cursor metadata from the last rendered frame.
    ///
    /// Returns `None` before the first render or when no focused input produced
    /// cursor metadata.
    pub fn cursor(&self) -> Option<ScreenCursor> {
        self.cursor.map(ScreenCursor::from_cursor)
    }

    /// Return the last rendered cell at the given screen coordinate.
    ///
    /// Returns `None` before the first render or when the coordinate is outside
    /// the current screen dimensions.
    pub fn cell(&self, x: i32, y: i32) -> Option<ScreenCell> {
        let grid = self.grid.as_ref()?;
        grid_cell(grid, x, y).map(ScreenCell::from_cell)
    }

    /// Return a row-major snapshot of a rectangular screen region.
    ///
    /// The returned region preserves the requested dimensions. Cells outside
    /// the current screen, or all cells before the first render, are returned as
    /// empty cells.
    pub fn screen_region(&self, x: i32, y: i32, width: u16, height: u16) -> ScreenRegion {
        let mut cells = Vec::with_capacity(width as usize * height as usize);
        for row in 0..height {
            for col in 0..width {
                let cell = self
                    .grid
                    .as_ref()
                    .and_then(|grid| grid_cell(grid, x + i32::from(col), y + i32::from(row)))
                    .map(ScreenCell::from_cell)
                    .unwrap_or_else(ScreenCell::empty);
                cells.push(cell);
            }
        }

        ScreenRegion {
            x,
            y,
            width,
            height,
            cells,
        }
    }

    /// Dispatch a simulated key press through the shared runtime-event path.
    pub fn simulate_key(&mut self, code: KeyCode) {
        self.simulate_key_with_modifiers(code, KeyModifiers::empty());
    }

    /// Dispatch a simulated key press with modifiers held.
    ///
    /// Terminals report a control chord as its plain letter plus
    /// [`KeyModifiers::CONTROL`] — ctrl+a is `Char('a')`, not a control character — so
    /// that is how a chord must be simulated for the default actions to see what they
    /// would see in a real terminal.
    pub fn simulate_key_with_modifiers(&mut self, code: KeyCode, modifiers: KeyModifiers) {
        self.simulate_input(RuntimeEvent::KeyPress(KeyEvent::with_modifiers(
            code, modifiers,
        )));
    }

    /// Process simulated input as if the input task had just received it.
    fn simulate_input(&mut self, event: RuntimeEvent) {
        let queued = Queued::received(event, Instant::now());
        process_queued(&self.doc, queued, &mut self.event_state);
    }

    /// Declare what the terminal is, as the probe in [`Document::run`] would have found it.
    ///
    /// Stores it for [`Document::terminal`] and fires `on_terminal_info`. A headless runtime
    /// never probes, so until this is called `terminal()` is `None`.
    pub fn set_terminal_info(&mut self, info: TerminalInfo) {
        process_runtime_event(
            &self.doc,
            RuntimeEvent::TerminalInfo(Box::new(info)),
            &mut self.event_state,
        );
    }

    /// Dispatch a simulated terminal window focus gain.
    ///
    /// The window is not a node: this reaches `on_window_focus` listeners and
    /// leaves DOM focus alone.
    pub fn simulate_window_focus(&mut self) {
        process_runtime_event(&self.doc, RuntimeEvent::WindowFocus, &mut self.event_state);
    }

    /// Dispatch a simulated terminal window focus loss.
    pub fn simulate_window_blur(&mut self) {
        process_runtime_event(&self.doc, RuntimeEvent::WindowBlur, &mut self.event_state);
    }

    /// Dispatch a simulated mouse button press at a screen coordinate.
    ///
    /// Mouse targeting uses the latest committed layout snapshot. Call
    /// [`render`](Self::render) first when the DOM or styles have changed.
    pub fn simulate_mouse_down(&mut self, x: i32, y: i32, button: MouseButton) {
        self.simulate_mouse_down_with_modifiers(x, y, button, KeyModifiers::empty());
    }

    /// Dispatch a simulated mouse button press with modifiers held.
    pub fn simulate_mouse_down_with_modifiers(
        &mut self,
        x: i32,
        y: i32,
        button: MouseButton,
        modifiers: KeyModifiers,
    ) {
        self.simulate_input(RuntimeEvent::MouseDown(MouseEvent::with_modifiers(
            x, y, button, modifiers,
        )));
    }

    /// Dispatch a simulated mouse pointer move at a screen coordinate.
    ///
    /// Moving over a focusable node focuses it through the shared runtime path.
    pub fn simulate_mouse_move(&mut self, x: i32, y: i32) {
        self.simulate_input(RuntimeEvent::MouseMove { x, y, held: None });
    }

    /// Dispatch a simulated drag movement: a pointer move with `button` held down.
    pub fn simulate_mouse_drag_move(&mut self, x: i32, y: i32, button: MouseButton) {
        self.simulate_input(RuntimeEvent::MouseMove {
            x,
            y,
            held: Some(button),
        });
    }

    /// Dispatch a simulated mouse button release at a screen coordinate.
    ///
    /// If it matches the previous simulated mouse down by target, cell, and
    /// button, this also synthesizes a click through the shared runtime path.
    pub fn simulate_mouse_up(&mut self, x: i32, y: i32, button: MouseButton) {
        self.simulate_mouse_up_with_modifiers(x, y, button, KeyModifiers::empty());
    }

    /// Dispatch a simulated mouse button release with modifiers held.
    ///
    /// A synthesized click reports the *press's* modifiers, not these.
    pub fn simulate_mouse_up_with_modifiers(
        &mut self,
        x: i32,
        y: i32,
        button: MouseButton,
        modifiers: KeyModifiers,
    ) {
        self.simulate_input(RuntimeEvent::MouseUp(MouseEvent::with_modifiers(
            x, y, button, modifiers,
        )));
    }

    /// Dispatch a left-button down/up pair at a screen coordinate.
    pub fn simulate_click(&mut self, x: i32, y: i32) {
        self.simulate_click_with_modifiers(x, y, KeyModifiers::empty());
    }

    /// Dispatch a left-button down/up pair with modifiers held for both.
    pub fn simulate_click_with_modifiers(&mut self, x: i32, y: i32, modifiers: KeyModifiers) {
        self.simulate_mouse_down_with_modifiers(x, y, MouseButton::Left, modifiers);
        self.simulate_mouse_up_with_modifiers(x, y, MouseButton::Left, modifiers);
    }

    /// Dispatch a simulated mouse wheel event at a screen coordinate.
    pub fn simulate_wheel(&mut self, x: i32, y: i32, delta: i16) {
        self.simulate_wheel_with_modifiers(x, y, delta, KeyModifiers::empty());
    }

    /// Dispatch a simulated mouse wheel event with modifiers held.
    pub fn simulate_wheel_with_modifiers(
        &mut self,
        x: i32,
        y: i32,
        delta: i16,
        modifiers: KeyModifiers,
    ) {
        self.simulate_input(RuntimeEvent::Wheel(WheelEvent::with_modifiers(
            x, y, delta, modifiers,
        )));
    }

    /// Dispatch a simulated horizontal mouse wheel event at a screen coordinate.
    pub fn simulate_horizontal_wheel(&mut self, x: i32, y: i32, delta: i16) {
        self.simulate_horizontal_wheel_with_modifiers(x, y, delta, KeyModifiers::empty());
    }

    /// Dispatch a simulated horizontal mouse wheel event with modifiers held.
    pub fn simulate_horizontal_wheel_with_modifiers(
        &mut self,
        x: i32,
        y: i32,
        delta: i16,
        modifiers: KeyModifiers,
    ) {
        self.simulate_input(RuntimeEvent::Wheel(WheelEvent::horizontal_with_modifiers(
            x, y, delta, modifiers,
        )));
    }

    /// Dispatch each character in `text` as a simulated key press.
    ///
    /// Uppercase characters carry [`KeyModifiers::SHIFT`], as a terminal reports them —
    /// without it the suite would exercise the default actions against input they never
    /// actually receive.
    pub fn simulate_text(&mut self, text: &str) {
        for ch in text.chars() {
            let modifiers = if ch.is_uppercase() {
                KeyModifiers::SHIFT
            } else {
                KeyModifiers::empty()
            };
            self.simulate_key_with_modifiers(KeyCode::Char(ch), modifiers);
        }
    }

    /// Dispatch a left-button press at `start`, a drag movement to `end`, and a
    /// release at `end` — the sequence a terminal reports for a pointer drag.
    pub fn simulate_mouse_drag(&mut self, start: (i32, i32), end: (i32, i32)) {
        self.simulate_mouse_down(start.0, start.1, MouseButton::Left);
        self.simulate_mouse_drag_move(end.0, end.1, MouseButton::Left);
        self.simulate_mouse_up(end.0, end.1, MouseButton::Left);
    }
}

/// RGBA color captured from a rendered screen cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenColor {
    /// Red channel.
    pub r: u8,
    /// Green channel.
    pub g: u8,
    /// Blue channel.
    pub b: u8,
    /// Alpha channel.
    pub a: u8,
}

impl ScreenColor {
    /// Create an opaque RGB screen color.
    pub fn from_rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }
}

impl From<Rgb> for ScreenColor {
    fn from(value: Rgb) -> Self {
        Self {
            r: value.r,
            g: value.g,
            b: value.b,
            a: value.a,
        }
    }
}

/// Cursor metadata captured from a rendered frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct ScreenCursor {
    /// Screen x coordinate in terminal cells.
    pub x: i32,
    /// Screen y coordinate in terminal cells.
    pub y: i32,
    /// Cursor shape requested by style.
    pub shape: CursorShape,
    /// Cursor color derived from the focused node's resolved foreground color.
    pub color: ScreenColor,
    /// Whether the cursor is shown this frame: false when clipped by the input or the
    /// screen, and in a blink's off phases.
    pub visible: bool,
    /// Whether the terminal draws this cursor. A block cursor in a focused window is painted
    /// as an inverted cell instead, which the screen shows.
    pub native: bool,
    /// Whether the cursor is in the blink that follows the window or its input gaining focus.
    pub blinking: bool,
}

impl ScreenCursor {
    fn from_cursor(cursor: RenderCursor) -> Self {
        Self {
            x: cursor.x,
            y: cursor.y,
            shape: cursor.shape,
            color: ScreenColor::from(cursor.color),
            visible: cursor.visible,
            native: cursor.native,
            blinking: cursor.blinking,
        }
    }
}

/// A rendered terminal cell snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ScreenCell {
    /// Display text for this cell.
    pub text: String,
    /// Foreground color, if one was rendered.
    pub fg: Option<ScreenColor>,
    /// Background color, if one was rendered.
    pub bg: Option<ScreenColor>,
    /// Terminal cell width occupied by this cell's content.
    pub width: u8,
    /// Whether this cell is the continuation cell of a wide glyph.
    pub is_wide_continuation: bool,
    /// Whether this cell's glyph is bold.
    pub bold: bool,
    /// Whether this cell's glyph is italic.
    pub italic: bool,
    /// Whether this cell's glyph is underlined.
    pub underline: bool,
    /// Whether this cell's glyph is struck through.
    pub strikethrough: bool,
    /// Whether this cell's glyph is dim.
    pub dim: bool,
    /// The image this cell shows part of, when images are drawn over cells with sixel or
    /// iTerm2. The cell's text is then a space and its background what lies beneath the image.
    pub image: Option<ScreenImageCell>,
}

/// A cell's place in an image drawn over cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct ScreenImageCell {
    /// The id the image is drawn under; a new one whenever the image, its fit or the cell size
    /// changes.
    pub id: u32,
    /// The cell's column within the image.
    pub column: u16,
    /// The cell's row within the image.
    pub row: u16,
}

impl ScreenCell {
    fn empty() -> Self {
        Self::from_cell(&Cell::empty())
    }

    fn from_cell(cell: &Cell) -> Self {
        Self {
            text: cell.terminal_text().to_string(),
            fg: cell.fg.map(ScreenColor::from),
            bg: cell.bg.map(ScreenColor::from),
            width: cell.content_width(),
            is_wide_continuation: cell.is_wide_continuation(),
            bold: cell.attrs.bold,
            italic: cell.attrs.italic,
            underline: cell.attrs.underline,
            strikethrough: cell.attrs.strikethrough,
            dim: cell.attrs.dim,
            image: match cell.content {
                CellContent::Image { id, column, row } => Some(ScreenImageCell { id, column, row }),
                _ => None,
            },
        }
    }
}

/// Row-major snapshot of a rectangular rendered screen region.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ScreenRegion {
    /// Requested region left edge.
    pub x: i32,
    /// Requested region top edge.
    pub y: i32,
    /// Requested region width.
    pub width: u16,
    /// Requested region height.
    pub height: u16,
    /// Row-major cells for the requested region.
    pub cells: Vec<ScreenCell>,
}

fn grid_cell(grid: &Grid, x: i32, y: i32) -> Option<&Cell> {
    if x < 0 || y < 0 || x >= i32::from(grid.width) || y >= i32::from(grid.height) {
        return None;
    }

    grid.cells
        .get(y as usize)
        .and_then(|row| row.get(x as usize))
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
    use std::thread;

    use super::*;
    use crate::animation::AnimationHandle;
    use crate::animation::{
        AnimatableProperty, AnimationDirection, Easing, KeyframeAnimation, TransitionConfig,
        TransitionProperty,
    };
    use crate::document::SelectionPoint;
    use crate::event::{EventPhase, SelectionEndEvent};
    use crate::id::NodeId;
    use crate::image::base64;
    use crate::lock;
    use crate::runtime_event::{RuntimeEvent, RuntimeEventState, process_runtime_event};
    use crate::spans::{Span, SpanStyle};
    use crate::style::{
        AlignItems, Border, BorderCharset, Color, Display, FlexDirection, Length, Overflow,
        Position, ResolvedColor, ScrollbarCharset, ScrollbarShow, Style, TextWrap,
    };

    #[test]
    fn advancing_frozen_time_interpolates_a_transition_exactly() {
        let doc = Document::new();
        let node = doc.create_box();
        doc.append_child(doc.root(), node).unwrap();
        doc.set_transition(
            node,
            TransitionConfig::new(
                TransitionProperty::Opacity,
                Duration::from_secs(1),
                Easing::Linear,
            ),
        )
        .unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        let doc = runtime.document().clone();
        doc.update_style(node, |style| {
            style.opacity(0.0);
        })
        .unwrap();

        assert_eq!(doc.resolved_style(node).unwrap().opacity, 1.0);

        runtime.advance_time(Duration::from_millis(250));
        assert_eq!(doc.resolved_style(node).unwrap().opacity, 0.75);

        runtime.advance_time(Duration::from_millis(250));
        assert_eq!(doc.resolved_style(node).unwrap().opacity, 0.5);
    }

    #[test]
    fn advancing_past_the_end_settles_on_the_target_and_goes_idle() {
        let doc = Document::new();
        let node = doc.create_box();
        doc.append_child(doc.root(), node).unwrap();
        doc.set_transition(
            node,
            TransitionConfig::new(
                TransitionProperty::Opacity,
                Duration::from_secs(1),
                Easing::Linear,
            ),
        )
        .unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        let doc = runtime.document().clone();
        doc.update_style(node, |style| {
            style.opacity(0.25);
        })
        .unwrap();
        assert!(lock::mutex(&doc.inner.animation).has_active());

        runtime.advance_time(Duration::from_secs(2));

        assert_eq!(doc.resolved_style(node).unwrap().opacity, 0.25);
        assert!(!lock::mutex(&doc.inner.animation).has_active());
    }

    /// A node half a second into a one second fade from opaque to transparent.
    fn half_faded() -> (HeadlessRuntime, NodeId) {
        let doc = Document::new();
        let node = doc.create_box();
        doc.append_child(doc.root(), node).unwrap();
        doc.set_transition(
            node,
            TransitionConfig::new(
                TransitionProperty::Opacity,
                Duration::from_secs(1),
                Easing::Linear,
            ),
        )
        .unwrap();
        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        runtime
            .document()
            .update_style(node, |style| style.opacity(0.0))
            .unwrap();
        runtime.advance_time(Duration::from_millis(500));
        (runtime, node)
    }

    #[test]
    fn a_removed_transition_finishes_and_later_changes_apply_at_once() {
        let (mut runtime, node) = half_faded();
        let doc = runtime.document().clone();
        doc.remove_transition(node, TransitionProperty::Opacity)
            .unwrap();

        // A change to another property leaves it running.
        doc.update_style(node, |style| style.bold(true)).unwrap();
        runtime.advance_time(Duration::from_millis(250));
        assert_eq!(doc.resolved_style(node).unwrap().opacity, 0.25);

        runtime.advance_time(Duration::from_secs(1));
        assert_eq!(doc.resolved_style(node).unwrap().opacity, 0.0);

        doc.update_style(node, |style| style.opacity(1.0)).unwrap();
        assert_eq!(doc.resolved_style(node).unwrap().opacity, 1.0);
        assert!(!lock::mutex(&doc.inner.animation).has_active());
    }

    #[test]
    fn a_change_while_a_removed_transition_runs_applies_at_once() {
        for disabling in [false, true] {
            let (runtime, node) = half_faded();
            let doc = runtime.document().clone();
            let mut disabled = Style::new();
            disabled.opacity(0.75);
            doc.set_disabled_style(node, &disabled).unwrap();
            doc.remove_transition(node, TransitionProperty::Opacity)
                .unwrap();

            if disabling {
                doc.set_disabled(node, true).unwrap();
            } else {
                doc.update_style(node, |style| style.opacity(0.75)).unwrap();
            }

            assert_eq!(doc.resolved_style(node).unwrap().opacity, 0.75);
            assert!(!lock::mutex(&doc.inner.animation).has_active());
        }
    }

    #[test]
    fn a_background_transition_interpolates_in_oklch() {
        let doc = Document::new();
        let node = doc.create_box();
        doc.append_child(doc.root(), node).unwrap();
        let mut style = Style::new();
        style.background(Color::red());
        doc.set_style(node, &style).unwrap();
        doc.set_transition(
            node,
            TransitionConfig::new(
                TransitionProperty::Background,
                Duration::from_secs(1),
                Easing::Linear,
            ),
        )
        .unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        let doc = runtime.document().clone();
        doc.update_style(node, |style| {
            style.background(Color::blue());
        })
        .unwrap();

        runtime.advance_time(Duration::from_millis(500));
        let expected = ResolvedColor::red().mix(ResolvedColor::blue(), 0.5);
        assert_eq!(doc.resolved_style(node).unwrap().background, Some(expected));

        runtime.advance_time(Duration::from_secs(1));
        assert_eq!(
            doc.resolved_style(node).unwrap().background,
            Some(ResolvedColor::blue())
        );
    }

    #[test]
    fn a_width_transition_reflows_siblings_per_frame() {
        let doc = Document::new();
        let a = doc.create_box();
        let b = doc.create_box();
        doc.append_child(doc.root(), a).unwrap();
        doc.append_child(doc.root(), b).unwrap();
        let mut a_style = Style::new();
        a_style.width(Length::Cells(2));
        a_style.height(Length::Cells(1));
        a_style.flex_shrink(0.0);
        doc.set_style(a, &a_style).unwrap();
        let mut b_style = Style::new();
        b_style.width(Length::Cells(1));
        b_style.height(Length::Cells(1));
        doc.set_style(b, &b_style).unwrap();
        doc.set_transition(
            a,
            TransitionConfig::new(
                TransitionProperty::Width,
                Duration::from_secs(1),
                Easing::Linear,
            ),
        )
        .unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 20, 3);
        runtime.render().unwrap();
        let doc = runtime.document().clone();
        assert_eq!(doc.node(b).unwrap().layout.unwrap().rect.x, 2);

        doc.update_style(a, |style| {
            style.width(Length::Cells(10));
        })
        .unwrap();

        runtime.advance_time(Duration::from_millis(250));
        runtime.render().unwrap();
        assert_eq!(doc.node(a).unwrap().layout.unwrap().rect.width, 4);
        assert_eq!(doc.node(b).unwrap().layout.unwrap().rect.x, 4);

        // 300ms in, the interpolated width is 4.4 cells — it stays 4 on screen
        // until the fraction crosses the rounding boundary.
        runtime.advance_time(Duration::from_millis(50));
        runtime.render().unwrap();
        assert_eq!(doc.node(a).unwrap().layout.unwrap().rect.width, 4);

        runtime.advance_time(Duration::from_secs(1));
        runtime.render().unwrap();
        assert_eq!(doc.node(a).unwrap().layout.unwrap().rect.width, 10);
        assert_eq!(doc.node(b).unwrap().layout.unwrap().rect.x, 10);
        assert!(!lock::mutex(&doc.inner.animation).has_active());
        assert!(
            lock::mutex(&doc.inner.animation)
                .layout_animating_nodes()
                .is_empty()
        );
    }

    #[test]
    fn an_absolute_position_transition_glides_across_cells() {
        let doc = Document::new();
        let node = doc.create_box();
        doc.append_child(doc.root(), node).unwrap();
        let mut style = Style::new();
        style.width(Length::Cells(1));
        style.height(Length::Cells(1));
        style.background(Color::red());
        style.position(Position::Absolute { x: 0, y: 0 });
        doc.set_style(node, &style).unwrap();
        doc.set_transition(
            node,
            TransitionConfig::new(
                TransitionProperty::Position,
                Duration::from_secs(1),
                Easing::Linear,
            ),
        )
        .unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 12, 3);
        runtime.render().unwrap();
        let doc = runtime.document().clone();
        doc.update_style(node, |style| {
            style.position(Position::Absolute { x: 8, y: 0 });
        })
        .unwrap();

        runtime.advance_time(Duration::from_millis(500));
        runtime.render().unwrap();
        let midway = runtime.cell(4, 0).unwrap().bg.unwrap();
        assert!(midway.r > midway.g && midway.r > midway.b);
        assert!(runtime.cell(0, 0).unwrap().bg.is_none());

        runtime.advance_time(Duration::from_secs(1));
        runtime.render().unwrap();
        let settled = runtime.cell(8, 0).unwrap().bg.unwrap();
        assert!(settled.r > settled.g && settled.r > settled.b);
        assert!(runtime.cell(4, 0).unwrap().bg.is_none());
    }

    #[test]
    fn focus_change_transitions_the_focus_style() {
        let doc = Document::new();
        let node = doc.create_box();
        doc.append_child(doc.root(), node).unwrap();
        doc.set_focusable(node, true).unwrap();
        let mut focus_style = Style::new();
        focus_style.opacity(0.5);
        doc.set_focus_style(node, &focus_style).unwrap();
        doc.set_transition(
            node,
            TransitionConfig::new(
                TransitionProperty::Opacity,
                Duration::from_secs(1),
                Easing::Linear,
            ),
        )
        .unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        let doc = runtime.document().clone();

        doc.focus(node).unwrap();
        assert_eq!(doc.resolved_style(node).unwrap().opacity, 1.0);

        runtime.advance_time(Duration::from_millis(500));
        assert_eq!(doc.resolved_style(node).unwrap().opacity, 0.75);

        // Blurring reverses from the displayed value — and as a pure reversal it
        // covers the half already traveled in half the duration.
        doc.blur();
        runtime.advance_time(Duration::from_millis(250));
        assert_eq!(doc.resolved_style(node).unwrap().opacity, 0.875);

        runtime.advance_time(Duration::from_millis(250));
        assert_eq!(doc.resolved_style(node).unwrap().opacity, 1.0);
        assert!(!lock::mutex(&doc.inner.animation).has_active());
    }

    #[test]
    fn disabling_a_container_transitions_a_configured_descendant() {
        let doc = Document::new();
        let container = doc.create_box();
        let child = doc.create_box();
        doc.append_child(doc.root(), container).unwrap();
        doc.append_child(container, child).unwrap();
        let mut disabled_style = Style::new();
        disabled_style.opacity(0.3);
        doc.set_disabled_style(child, &disabled_style).unwrap();
        doc.set_transition(
            child,
            TransitionConfig::new(
                TransitionProperty::Opacity,
                Duration::from_secs(1),
                Easing::Linear,
            ),
        )
        .unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        let doc = runtime.document().clone();

        doc.set_disabled(container, true).unwrap();
        runtime.advance_time(Duration::from_millis(500));
        assert_eq!(doc.resolved_style(child).unwrap().opacity, 0.65);

        runtime.advance_time(Duration::from_secs(1));
        assert_eq!(doc.resolved_style(child).unwrap().opacity, 0.3);
    }

    #[test]
    fn pressing_a_node_transitions_the_active_style() {
        let doc = Document::new();
        let node = doc.create_box();
        doc.append_child(doc.root(), node).unwrap();
        let mut active_style = Style::new();
        active_style.opacity(0.6);
        doc.set_active_style(node, &active_style).unwrap();
        doc.set_transition(
            node,
            TransitionConfig::new(
                TransitionProperty::Opacity,
                Duration::from_secs(1),
                Easing::Linear,
            ),
        )
        .unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        let doc = runtime.document().clone();

        doc.set_active(node, true).unwrap();
        runtime.advance_time(Duration::from_millis(500));
        assert_eq!(doc.resolved_style(node).unwrap().opacity, 0.8);
    }

    #[test]
    fn a_pseudo_style_not_touching_the_property_starts_no_transition() {
        let doc = Document::new();
        let node = doc.create_box();
        doc.append_child(doc.root(), node).unwrap();
        doc.set_focusable(node, true).unwrap();
        let mut focus_style = Style::new();
        focus_style.bold(true);
        doc.set_focus_style(node, &focus_style).unwrap();
        doc.set_transition(
            node,
            TransitionConfig::new(
                TransitionProperty::Opacity,
                Duration::from_secs(1),
                Easing::Linear,
            ),
        )
        .unwrap();

        let _runtime = HeadlessRuntime::new(doc.clone(), 10, 3);
        doc.focus(node).unwrap();

        assert!(!lock::mutex(&doc.inner.animation).has_active());
    }

    #[test]
    fn a_keyframe_animation_samples_between_keyframes() {
        let doc = Document::new();
        let node = doc.create_box();
        doc.append_child(doc.root(), node).unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        let doc = runtime.document().clone();
        doc.animate(
            node,
            KeyframeAnimation::new(Duration::from_secs(1))
                .keyframe(0.0, [AnimatableProperty::Opacity(1.0)])
                .keyframe(50.0, [AnimatableProperty::Opacity(0.2)])
                .keyframe(100.0, [AnimatableProperty::Opacity(1.0)]),
        )
        .unwrap();

        runtime.advance_time(Duration::from_millis(250));
        assert!((doc.resolved_style(node).unwrap().opacity - 0.6).abs() < 1e-9);

        runtime.advance_time(Duration::from_millis(250));
        assert!((doc.resolved_style(node).unwrap().opacity - 0.2).abs() < 1e-9);

        // After the last iteration the animation is removed and the node
        // returns to its underlying style.
        runtime.advance_time(Duration::from_secs(1));
        assert_eq!(doc.resolved_style(node).unwrap().opacity, 1.0);
        assert!(!lock::mutex(&doc.inner.animation).has_active());
    }

    #[test]
    fn alternate_direction_reverses_odd_iterations() {
        let doc = Document::new();
        let node = doc.create_box();
        doc.append_child(doc.root(), node).unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        let doc = runtime.document().clone();
        doc.animate(
            node,
            KeyframeAnimation::from_to(
                Duration::from_secs(1),
                [AnimatableProperty::Opacity(0.0)],
                [AnimatableProperty::Opacity(1.0)],
            )
            .iterations(4)
            .direction(AnimationDirection::Alternate),
        )
        .unwrap();

        runtime.advance_time(Duration::from_millis(500));
        assert!((doc.resolved_style(node).unwrap().opacity - 0.5).abs() < 1e-9);

        // 1.25s in: the second iteration plays backward, so 25% in reads 0.75.
        runtime.advance_time(Duration::from_millis(750));
        assert!((doc.resolved_style(node).unwrap().opacity - 0.75).abs() < 1e-9);
    }

    #[test]
    fn an_infinite_animation_stays_active_and_coalesces_iterations() {
        let doc = Document::new();
        let node = doc.create_box();
        doc.append_child(doc.root(), node).unwrap();
        let iterations = Arc::new(Mutex::new(Vec::new()));
        let seen = iterations.clone();
        doc.on_animation_iteration(node, move |event| {
            seen.lock().unwrap().push(event.iteration);
        })
        .unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        let doc = runtime.document().clone();
        doc.animate(
            node,
            KeyframeAnimation::from_to(
                Duration::from_secs(1),
                [AnimatableProperty::Opacity(0.0)],
                [AnimatableProperty::Opacity(1.0)],
            )
            .infinite(),
        )
        .unwrap();

        // Ten iterations pass within one upkeep: boundaries coalesce into a
        // single event carrying the latest count, and the animation stays active.
        runtime.advance_time(Duration::from_millis(10_500));
        assert_eq!(*iterations.lock().unwrap(), vec![10]);
        assert!(lock::mutex(&doc.inner.animation).has_active());
    }

    #[test]
    fn pausing_freezes_values_and_resuming_continues() {
        let doc = Document::new();
        let node = doc.create_box();
        doc.append_child(doc.root(), node).unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        let doc = runtime.document().clone();
        let handle = doc
            .animate(
                node,
                KeyframeAnimation::from_to(
                    Duration::from_secs(1),
                    [AnimatableProperty::Opacity(0.0)],
                    [AnimatableProperty::Opacity(1.0)],
                ),
            )
            .unwrap();

        runtime.advance_time(Duration::from_millis(250));
        assert!(doc.pause_animation(handle));

        // A paused animation holds its value and drives no frames.
        runtime.advance_time(Duration::from_secs(5));
        assert!((doc.resolved_style(node).unwrap().opacity - 0.25).abs() < 1e-9);
        assert!(!lock::mutex(&doc.inner.animation).has_active());

        assert!(doc.resume_animation(handle));
        runtime.advance_time(Duration::from_millis(250));
        assert!((doc.resolved_style(node).unwrap().opacity - 0.5).abs() < 1e-9);
    }

    #[test]
    fn cancelling_restores_the_underlying_style_without_an_end_event() {
        let doc = Document::new();
        let node = doc.create_box();
        doc.append_child(doc.root(), node).unwrap();
        let ends = Arc::new(Mutex::new(0));
        let seen = ends.clone();
        doc.on_animation_end(doc.root(), move |_| {
            *seen.lock().unwrap() += 1;
        })
        .unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        let doc = runtime.document().clone();
        let handle = doc
            .animate(
                node,
                KeyframeAnimation::from_to(
                    Duration::from_secs(1),
                    [AnimatableProperty::Opacity(0.0)],
                    [AnimatableProperty::Opacity(1.0)],
                ),
            )
            .unwrap();

        runtime.advance_time(Duration::from_millis(500));
        assert!(doc.cancel_animation(handle));
        assert!(!doc.cancel_animation(handle));

        assert_eq!(doc.resolved_style(node).unwrap().opacity, 1.0);
        runtime.advance_time(Duration::from_secs(2));
        assert_eq!(*ends.lock().unwrap(), 0);
    }

    #[test]
    fn animation_end_fires_once_and_bubbles_with_the_handle() {
        let doc = Document::new();
        let node = doc.create_box();
        doc.append_child(doc.root(), node).unwrap();
        let ends = Arc::new(Mutex::new(Vec::new()));
        let seen = ends.clone();
        doc.on_animation_end(doc.root(), move |event| {
            seen.lock()
                .unwrap()
                .push((event.target(), event.phase(), event.handle));
        })
        .unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        let doc = runtime.document().clone();
        let handle = doc
            .animate(
                node,
                KeyframeAnimation::from_to(
                    Duration::from_secs(1),
                    [AnimatableProperty::Opacity(0.0)],
                    [AnimatableProperty::Opacity(1.0)],
                )
                .iterations(2),
            )
            .unwrap();

        runtime.advance_time(Duration::from_millis(2_100));
        assert_eq!(
            *ends.lock().unwrap(),
            vec![(node, EventPhase::Bubble, handle)]
        );

        runtime.advance_time(Duration::from_secs(1));
        assert_eq!(ends.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_lone_keyframe_uses_the_underlying_value_as_implicit_endpoints() {
        let doc = Document::new();
        let node = doc.create_box();
        doc.append_child(doc.root(), node).unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        let doc = runtime.document().clone();
        doc.animate(
            node,
            KeyframeAnimation::new(Duration::from_secs(1))
                .keyframe(50.0, [AnimatableProperty::Opacity(0.0)]),
        )
        .unwrap();

        // Base opacity is 1.0: the track dips to 0 at 50% and returns.
        runtime.advance_time(Duration::from_millis(250));
        assert!((doc.resolved_style(node).unwrap().opacity - 0.5).abs() < 1e-9);
        runtime.advance_time(Duration::from_millis(500));
        assert!((doc.resolved_style(node).unwrap().opacity - 0.5).abs() < 1e-9);
    }

    #[test]
    fn animations_override_transitions_on_conflict() {
        let doc = Document::new();
        let node = doc.create_box();
        doc.append_child(doc.root(), node).unwrap();
        doc.set_transition(
            node,
            TransitionConfig::new(
                TransitionProperty::Opacity,
                Duration::from_secs(1),
                Easing::Linear,
            ),
        )
        .unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        let doc = runtime.document().clone();
        doc.update_style(node, |style| {
            style.opacity(0.0);
        })
        .unwrap();
        doc.animate(
            node,
            KeyframeAnimation::from_to(
                Duration::from_secs(1),
                [AnimatableProperty::Opacity(0.9)],
                [AnimatableProperty::Opacity(0.7)],
            ),
        )
        .unwrap();

        runtime.advance_time(Duration::from_millis(500));
        assert!((doc.resolved_style(node).unwrap().opacity - 0.8).abs() < 1e-9);
    }

    #[test]
    fn a_keyframe_width_animation_drives_layout() {
        let doc = Document::new();
        let node = doc.create_box();
        doc.append_child(doc.root(), node).unwrap();
        let mut style = Style::new();
        style.width(Length::Cells(4));
        style.height(Length::Cells(1));
        doc.set_style(node, &style).unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 20, 3);
        runtime.render().unwrap();
        let doc = runtime.document().clone();
        doc.animate(
            node,
            KeyframeAnimation::from_to(
                Duration::from_secs(1),
                [AnimatableProperty::Width(Length::Cells(2))],
                [AnimatableProperty::Width(Length::Cells(10))],
            ),
        )
        .unwrap();

        runtime.advance_time(Duration::from_millis(500));
        runtime.render().unwrap();
        assert_eq!(doc.node(node).unwrap().layout.unwrap().rect.width, 6);

        // Ending settles layout back on the underlying width.
        runtime.advance_time(Duration::from_secs(1));
        runtime.render().unwrap();
        assert_eq!(doc.node(node).unwrap().layout.unwrap().rect.width, 4);
    }

    #[test]
    fn a_frames_node_advances_exactly_on_interval_boundaries() {
        let doc = Document::new();
        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        let doc = runtime.document().clone();
        let spinner = doc.create_frames(["A", "B", "C"], Duration::from_millis(100));
        doc.append_child(doc.root(), spinner).unwrap();

        runtime.render().unwrap();
        assert_eq!(doc.current_frame(spinner).unwrap(), 0);
        assert_eq!(runtime.cell(0, 0).unwrap().text, "A");

        // One nanosecond short of the boundary still shows the first frame.
        runtime.advance_time(Duration::from_millis(100) - Duration::from_nanos(1));
        runtime.render().unwrap();
        assert_eq!(runtime.cell(0, 0).unwrap().text, "A");

        runtime.advance_time(Duration::from_nanos(1));
        runtime.render().unwrap();
        assert_eq!(doc.current_frame(spinner).unwrap(), 1);
        assert_eq!(runtime.cell(0, 0).unwrap().text, "B");

        // The cycle wraps: 350ms in, the fourth flip returns to the first frame.
        runtime.advance_time(Duration::from_millis(250));
        runtime.render().unwrap();
        assert_eq!(doc.current_frame(spinner).unwrap(), 0);
        assert_eq!(runtime.cell(0, 0).unwrap().text, "A");
    }

    #[test]
    fn a_frames_node_is_measured_on_its_largest_frame() {
        let doc = Document::new();
        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        let doc = runtime.document().clone();
        let spinner = doc.create_frames([".", "..."], Duration::from_millis(100));
        doc.append_child(doc.root(), spinner).unwrap();

        runtime.render().unwrap();
        assert_eq!(doc.node(spinner).unwrap().layout.unwrap().rect.width, 3);

        // Replacing the frames re-measures on the new largest frame.
        doc.set_frames(spinner, ["....."]).unwrap();
        runtime.render().unwrap();
        assert_eq!(doc.node(spinner).unwrap().layout.unwrap().rect.width, 5);
    }

    #[test]
    fn a_lone_frames_node_paces_by_its_interval_not_the_tick() {
        let doc = Document::new();
        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        let doc = runtime.document().clone();
        let spinner = doc.create_frames(["A", "B"], Duration::from_millis(100));
        doc.append_child(doc.root(), spinner).unwrap();

        {
            let driver = lock::mutex(&doc.inner.animation);
            assert!(driver.has_active());
            assert!(!driver.has_smooth_active());
            let flip = driver.next_frames_flip(doc.now()).unwrap();
            assert_eq!(flip.duration_since(doc.now()), Duration::from_millis(100));
        }

        // Mid-interval, the next flip is the remainder — not a fixed tick.
        runtime.advance_time(Duration::from_millis(30));
        let driver = lock::mutex(&doc.inner.animation);
        let flip = driver.next_frames_flip(doc.now()).unwrap();
        assert_eq!(flip.duration_since(doc.now()), Duration::from_millis(70));
    }

    #[test]
    fn a_single_frame_or_zero_interval_drives_no_rendering() {
        let doc = Document::new();
        let runtime = HeadlessRuntime::new(doc, 10, 3);
        let doc = runtime.document().clone();

        let still = doc.create_frames(["only"], Duration::from_millis(100));
        doc.append_child(doc.root(), still).unwrap();
        assert!(!lock::mutex(&doc.inner.animation).has_active());

        let frozen = doc.create_frames(["a", "b"], Duration::ZERO);
        doc.append_child(doc.root(), frozen).unwrap();
        assert!(!lock::mutex(&doc.inner.animation).has_active());
        assert_eq!(doc.current_frame(frozen).unwrap(), 0);
    }

    fn span_frames() -> [Vec<crate::spans::Span>; 2] {
        let red = crate::spans::SpanStyle::default().color(crate::style::Color::red());
        let blue = crate::spans::SpanStyle::default().color(crate::style::Color::blue());
        [
            vec![
                crate::spans::Span::new("a", red.clone()),
                crate::spans::Span::new("b", blue.clone()),
            ],
            vec![
                crate::spans::Span::new("a", blue),
                crate::spans::Span::new("b", red),
            ],
        ]
    }

    #[test]
    fn span_frames_paint_each_cell_in_its_run_color_and_flip() {
        let doc = Document::new();
        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        let doc = runtime.document().clone();
        let node = doc.create_frames_spans(span_frames(), Duration::from_millis(100));
        doc.append_child(doc.root(), node).unwrap();
        runtime.render().unwrap();
        let fg = |runtime: &HeadlessRuntime, x| runtime.cell(x, 0).unwrap().fg.unwrap();
        assert!(fg(&runtime, 0).r > 200 && fg(&runtime, 1).b > 200);

        runtime.advance_time(Duration::from_millis(100));
        runtime.render().unwrap();
        assert!(fg(&runtime, 0).b > 200 && fg(&runtime, 1).r > 200);
    }

    #[test]
    fn setting_identical_frames_requests_no_frame() {
        let doc = Document::new();
        let node = doc.create_frames_spans(span_frames(), Duration::from_millis(100));
        let plain = doc.create_frames(["a", "b"], Duration::from_millis(100));
        let requests = || {
            doc.inner
                .frame_requests
                .load(std::sync::atomic::Ordering::Relaxed)
        };
        let before = requests();
        doc.set_frames_spans(node, span_frames()).unwrap();
        doc.set_frames(plain, ["a", "b"]).unwrap();
        doc.set_frames_interval(plain, Duration::from_millis(100))
            .unwrap();
        assert_eq!(requests(), before);

        doc.set_frames_interval(plain, Duration::from_millis(50))
            .unwrap();
        assert!(requests() > before);
    }

    #[test]
    fn restyling_frames_repaints_without_a_relayout() {
        let doc = Document::new();
        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        let doc = runtime.document().clone();
        let node = doc.create_frames_spans(span_frames(), Duration::from_millis(100));
        doc.append_child(doc.root(), node).unwrap();
        runtime.render().unwrap();

        let before = doc
            .inner
            .frame_requests
            .load(std::sync::atomic::Ordering::Relaxed);
        let [first, second] = span_frames();
        doc.set_frames_spans(node, [second, first]).unwrap();
        assert!(!crate::lock::mutex(&doc.inner.layout).needs_compute(10, 3));
        assert_eq!(
            doc.inner
                .frame_requests
                .load(std::sync::atomic::Ordering::Relaxed),
            before + 1
        );
        runtime.render().unwrap();
        assert!(runtime.cell(0, 0).unwrap().fg.unwrap().b > 200);
    }

    #[test]
    fn string_frames_report_empty_runs_per_frame() {
        let doc = Document::new();
        let node = doc.create_frames(["a", "b", "c"], Duration::from_millis(100));
        let crate::NodeKindView::Frames { frames, runs, .. } = doc.node(node).unwrap().kind else {
            panic!("not frames");
        };
        assert_eq!(frames.len(), 3);
        assert_eq!(runs.len(), 3);
        assert!(runs.iter().all(Vec::is_empty));
    }

    #[test]
    fn frames_apis_reject_non_frames_nodes() {
        let doc = Document::new();
        let text = doc.create_text("plain");

        assert!(matches!(
            doc.current_frame(text),
            Err(crate::TuidomError::NodeNotFrames { .. })
        ));
        assert!(matches!(
            doc.set_frames(text, ["a"]),
            Err(crate::TuidomError::NodeNotFrames { .. })
        ));
        assert!(matches!(
            doc.set_frames_spans(text, [[crate::spans::Span::plain("a")]]),
            Err(crate::TuidomError::NodeNotFrames { .. })
        ));
    }

    #[test]
    fn transition_end_fires_once_at_completion_and_bubbles() {
        let doc = Document::new();
        let container = doc.create_box();
        let node = doc.create_box();
        doc.append_child(doc.root(), container).unwrap();
        doc.append_child(container, node).unwrap();
        doc.set_transition(
            node,
            TransitionConfig::new(
                TransitionProperty::Opacity,
                Duration::from_secs(1),
                Easing::Linear,
            ),
        )
        .unwrap();

        let fired = Arc::new(Mutex::new(Vec::new()));
        let on_node = fired.clone();
        doc.on_transition_end(node, move |event| {
            on_node.lock().unwrap().push(("node", event.phase()));
        })
        .unwrap();
        let on_container = fired.clone();
        doc.on_transition_end(container, move |event| {
            assert_eq!(event.target(), node);
            assert_eq!(event.current_target(), container);
            on_container
                .lock()
                .unwrap()
                .push(("container", event.phase()));
        })
        .unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        runtime
            .document()
            .update_style(node, |style| {
                style.opacity(0.0);
            })
            .unwrap();

        runtime.advance_time(Duration::from_millis(500));
        assert!(fired.lock().unwrap().is_empty());

        runtime.advance_time(Duration::from_millis(600));
        assert_eq!(
            *fired.lock().unwrap(),
            vec![
                ("node", EventPhase::Target),
                ("container", EventPhase::Bubble)
            ]
        );

        runtime.advance_time(Duration::from_secs(1));
        assert_eq!(fired.lock().unwrap().len(), 2);
    }

    #[test]
    fn removing_a_node_mid_transition_fires_no_end_event() {
        let doc = Document::new();
        let node = doc.create_box();
        doc.append_child(doc.root(), node).unwrap();
        doc.set_transition(
            node,
            TransitionConfig::new(
                TransitionProperty::Opacity,
                Duration::from_secs(1),
                Easing::Linear,
            ),
        )
        .unwrap();

        let fired = Arc::new(Mutex::new(0));
        let fired_in_handler = fired.clone();
        doc.on_transition_end(doc.root(), move |_| {
            *fired_in_handler.lock().unwrap() += 1;
        })
        .unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        let doc = runtime.document().clone();
        doc.update_style(node, |style| {
            style.opacity(0.0);
        })
        .unwrap();

        doc.remove_node(node).unwrap();
        runtime.advance_time(Duration::from_secs(2));

        assert_eq!(*fired.lock().unwrap(), 0);
    }

    #[test]
    fn pump_runs_a_flush_requested_off_thread() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::thread;

        let doc = Document::new();
        let runs = Arc::new(AtomicUsize::new(0));
        let runs_in_hook = runs.clone();
        doc.set_runtime_flush_hook(Arc::new(move || {
            runs_in_hook.fetch_add(1, Ordering::Relaxed);
        }));

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        let doc = runtime.document().clone();

        let writer = doc.clone();
        thread::spawn(move || writer.request_runtime_flush())
            .join()
            .unwrap();

        // Queued, not yet run: nothing drains the runtime queue until the pump.
        assert_eq!(runs.load(Ordering::Relaxed), 0);

        runtime.pump();
        assert_eq!(runs.load(Ordering::Relaxed), 1);

        // A second pump with nothing queued is a no-op.
        runtime.pump();
        assert_eq!(runs.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn render_exposes_cells_for_inspection() {
        let doc = Document::new();
        let text = doc.create_text("Hi");
        doc.append_child(doc.root(), text).unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        runtime.render().unwrap();

        assert_eq!(runtime.cell(0, 0).unwrap().text, "H");
        assert_eq!(runtime.cell(1, 0).unwrap().text, "i");
        assert_eq!(runtime.cell(10, 0), None);
    }

    #[test]
    fn a_flushed_render_emits_the_frame_then_diffs_the_next_one_away() {
        let doc = Document::new();
        let text = doc.create_text("Hi");
        doc.append_child(doc.root(), text).unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 80, 24);
        runtime.render_flushed().unwrap();

        let first = runtime.flush_output().len();
        assert!(String::from_utf8_lossy(runtime.flush_output()).contains("Hi"));
        // Cell inspection reads the frame that was just flushed, like `render`.
        assert_eq!(runtime.cell(0, 0).unwrap().text, "H");

        // Nothing changed, so the diff finds no cells and the flush carries only
        // the frame's cursor bookkeeping — a fraction of a full redraw.
        runtime.render_flushed().unwrap();
        assert!(
            runtime.flush_output().len() * 10 < first,
            "unchanged frame flushed {} bytes against a {first}-byte redraw",
            runtime.flush_output().len()
        );
    }

    #[test]
    fn a_flushed_render_patches_only_the_changed_cells() {
        let doc = Document::new();
        let text = doc.create_text("ab");
        doc.append_child(doc.root(), text).unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 80, 24);
        runtime.render_flushed().unwrap();
        let full = runtime.flush_output().len();

        runtime.document().set_text_content(text, "aZ").unwrap();
        runtime.render_flushed().unwrap();

        let patch = String::from_utf8_lossy(runtime.flush_output()).into_owned();
        assert!(patch.contains('Z'));
        // Only the second cell changed: the patch must not redraw the whole grid.
        assert!(
            runtime.flush_output().len() * 10 < full,
            "one-cell patch flushed {} bytes against a {full}-byte redraw",
            runtime.flush_output().len()
        );
        assert_eq!(runtime.cell(1, 0).unwrap().text, "Z");
    }

    #[test]
    fn screen_region_preserves_requested_bounds_and_pads_out_of_bounds() {
        let doc = Document::new();
        let text = doc.create_text("A");
        doc.append_child(doc.root(), text).unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 2, 1);
        runtime.render().unwrap();

        let region = runtime.screen_region(-1, 0, 3, 1);

        assert_eq!(region.x, -1);
        assert_eq!(region.y, 0);
        assert_eq!(region.width, 3);
        assert_eq!(region.height, 1);
        assert_eq!(region.cells.len(), 3);
        assert_eq!(region.cells[0].text, " ");
        assert_eq!(region.cells[1].text, "A");
        assert_eq!(region.cells[2].text, " ");
    }

    #[test]
    fn rendered_background_color_is_exposed() {
        let doc = Document::new();
        let node = doc.create_box();
        let mut style = Style::new();
        style.width(Length::Cells(1));
        style.height(Length::Cells(1));
        style.background(Color::red());
        doc.set_style(node, &style).unwrap();
        doc.append_child(doc.root(), node).unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 3, 3);
        runtime.render().unwrap();

        let bg = runtime.cell(0, 0).unwrap().bg.unwrap();
        assert_eq!(bg.a, 255);
        assert!(bg.r > bg.g);
        assert!(bg.r > bg.b);
    }

    #[test]
    fn resize_updates_dimensions_and_dispatches_resize_event() {
        let doc = Document::new();
        let seen = Arc::new(Mutex::new(None));
        let seen_for_handler = seen.clone();
        doc.on_resize(move |event| {
            *seen_for_handler.lock().unwrap() = Some((event.width, event.height));
        });

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        runtime.resize(20, 5);

        assert_eq!(runtime.width(), 20);
        assert_eq!(runtime.height(), 5);
        assert_eq!(*seen.lock().unwrap(), Some((20, 5)));
    }

    #[test]
    fn render_dispatches_post_frame_with_frame_metrics() {
        let doc = Document::new();
        let text = doc.create_text("Hi");
        doc.append_child(doc.root(), text).unwrap();

        let frames = Arc::new(Mutex::new(Vec::new()));
        let frames_for_handler = frames.clone();
        doc.on_post_frame(move |event| {
            frames_for_handler
                .lock()
                .unwrap()
                .push(event.metrics.frame_time);
        });

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        assert!(frames.lock().unwrap().is_empty());

        runtime.render().unwrap();
        runtime.render().unwrap();

        assert_eq!(frames.lock().unwrap().len(), 2);
        assert_eq!(runtime.document().performance_snapshot().frame_count, 2);
    }

    #[test]
    fn frames_count_the_nodes_laid_out_and_the_nodes_painted() {
        let doc = Document::new();
        let list = doc.create_box();
        let mut style = Style::new();
        style.flex_direction(FlexDirection::Column);
        style.height(Length::Cells(2));
        style.overflow_y(Overflow::Scroll);
        style.scrollbar_show(ScrollbarShow::Never);
        doc.set_style(list, &style).unwrap();
        doc.append_child(doc.root(), list).unwrap();
        for i in 0..4 {
            let line = doc.create_text(format!("line{i}"));
            doc.append_child(list, line).unwrap();
        }

        let hidden = doc.create_box();
        let mut style = Style::new();
        style.display(Display::None);
        doc.set_style(hidden, &style).unwrap();
        let inside = doc.create_text("hidden");
        doc.append_child(hidden, inside).unwrap();
        doc.append_child(doc.root(), hidden).unwrap();
        doc.create_text("detached");

        let mut runtime = HeadlessRuntime::new(doc, 10, 4);
        runtime.render().unwrap();
        let doc = runtime.document().clone();
        let frame = doc.performance_snapshot().latest.unwrap();
        assert_eq!(doc.node_count(), 9);
        // The root, the list and its four lines; two lines lie below the list's clip.
        assert_eq!(frame.laid_out_nodes, 6);
        assert_eq!(frame.render.painted_nodes, 4);

        runtime.render().unwrap();
        let frame = doc.performance_snapshot().latest.unwrap();
        assert_eq!(frame.laid_out_nodes, 6);
        assert_eq!(doc.performance_snapshot().averages.laid_out_nodes, 6.0);
    }

    #[test]
    fn frames_report_the_events_handled_since_the_last_one_and_their_time() {
        let doc = Document::new();
        doc.on_key_press(doc.root(), |_| thread::sleep(Duration::from_millis(5)))
            .unwrap();
        let mut runtime = HeadlessRuntime::new(doc, 10, 1);
        runtime.render().unwrap();

        runtime.simulate_key(KeyCode::Char('a'));
        runtime.simulate_key(KeyCode::Char('b'));
        runtime.render().unwrap();
        let frame = runtime.document().performance_snapshot().latest.unwrap();
        assert_eq!(frame.events_handled, 2);
        assert!(frame.event_time >= Duration::from_millis(10));

        runtime.render().unwrap();
        let frame = runtime.document().performance_snapshot().latest.unwrap();
        assert_eq!(frame.events_handled, 0);
        assert_eq!(frame.event_time, Duration::ZERO);
    }

    #[test]
    fn a_frame_reports_how_long_the_input_it_shows_waited() {
        let doc = Document::new();
        let text = doc.create_text("before");
        doc.append_child(doc.root(), text).unwrap();
        let handler_doc = doc.clone();
        doc.on_key_press(doc.root(), move |_| {
            thread::sleep(Duration::from_millis(5));
            handler_doc.set_text_content(text, "after").unwrap();
        })
        .unwrap();
        let mut runtime = HeadlessRuntime::new(doc, 10, 1);
        runtime.render().unwrap();
        let snapshot = runtime.document().performance_snapshot();
        assert_eq!(snapshot.latest.unwrap().input_latency, None);
        assert_eq!(snapshot.averages.input_latency, None);

        runtime.simulate_key(KeyCode::Char('a'));
        runtime.render().unwrap();
        let latency = runtime
            .document()
            .performance_snapshot()
            .latest
            .unwrap()
            .input_latency
            .unwrap();
        assert!(latency >= Duration::from_millis(5));

        // Frames without input leave the average alone.
        for _ in 0..3 {
            runtime.render().unwrap();
        }
        let snapshot = runtime.document().performance_snapshot();
        assert_eq!(snapshot.latest.unwrap().input_latency, None);
        assert!(snapshot.averages.input_latency.unwrap() >= Duration::from_millis(5));
    }

    #[test]
    fn input_that_changes_nothing_is_not_reported_by_a_later_frame() {
        let doc = Document::new();
        let mut runtime = HeadlessRuntime::new(doc, 10, 1);
        runtime.render().unwrap();

        runtime.simulate_key(KeyCode::Char('a'));
        runtime.simulate_mouse_move(3, 0);
        runtime.render().unwrap();
        let frame = runtime.document().performance_snapshot().latest.unwrap();
        assert_eq!(frame.input_latency, None);
    }

    #[test]
    fn removed_post_frame_listener_stops_firing() {
        let doc = Document::new();
        let calls = Arc::new(Mutex::new(0));
        let calls_for_handler = calls.clone();
        let handle = doc.on_post_frame(move |_| {
            *calls_for_handler.lock().unwrap() += 1;
        });

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        runtime.render().unwrap();
        assert!(runtime.document().remove_listener(handle));
        runtime.render().unwrap();

        assert_eq!(*calls.lock().unwrap(), 1);
    }

    #[test]
    fn simulated_mouse_move_focuses_focusable_node_under_pointer() {
        let doc = Document::new();
        let text = doc.create_text("A");
        doc.append_child(doc.root(), text).unwrap();
        doc.set_focusable(text, true).unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        runtime.render().unwrap();
        runtime.simulate_mouse_move(0, 0);

        assert_eq!(runtime.document().focused(), Some(text));
    }

    #[test]
    fn simulated_mouse_move_focuses_focusable_ancestor_of_hit_node() {
        let doc = Document::new();
        let parent = doc.create_box();
        let text = doc.create_text("A");
        doc.append_child(doc.root(), parent).unwrap();
        doc.append_child(parent, text).unwrap();
        doc.set_focusable(parent, true).unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        runtime.render().unwrap();
        runtime.simulate_mouse_move(0, 0);

        assert_eq!(runtime.document().focused(), Some(parent));
    }

    #[test]
    fn a_pointer_move_bubbles_from_the_node_under_it_without_focusing_anything() {
        let doc = Document::new();
        let list = doc.create_box();
        let row = doc.create_text("A");
        doc.append_child(doc.root(), list).unwrap();
        doc.append_child(list, row).unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen_by_list = seen.clone();
        doc.on_pointer_move(list, move |event| {
            seen_by_list.lock().unwrap().push((
                event.target(),
                event.current_target(),
                event.x,
                event.y,
            ));
        })
        .unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        runtime.render().unwrap();
        runtime.simulate_mouse_move(0, 0);

        assert_eq!(*seen.lock().unwrap(), vec![(row, list, 0, 0)]);
        assert_eq!(runtime.document().focused(), None);
    }

    #[test]
    fn a_held_move_fires_no_pointer_move() {
        let doc = Document::new();
        let text = doc.create_text("AB");
        doc.append_child(doc.root(), text).unwrap();
        let moves = Arc::new(Mutex::new(0));
        let moves_seen = moves.clone();
        doc.on_pointer_move(text, move |_| *moves_seen.lock().unwrap() += 1)
            .unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        runtime.render().unwrap();
        runtime.simulate_mouse_down(0, 0, MouseButton::Left);
        runtime.simulate_mouse_drag_move(1, 0, MouseButton::Left);
        assert_eq!(*moves.lock().unwrap(), 0);
    }

    #[test]
    fn drag_movement_does_not_move_hover_focus() {
        let doc = Document::new();
        let first = doc.create_text("A");
        let second = doc.create_text("B");
        doc.append_child(doc.root(), first).unwrap();
        doc.append_child(doc.root(), second).unwrap();
        doc.set_focusable(first, true).unwrap();
        doc.set_focusable(second, true).unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        runtime.render().unwrap();
        runtime.simulate_mouse_move(0, 0);
        assert_eq!(runtime.document().focused(), Some(first));

        runtime.simulate_mouse_down(0, 0, MouseButton::Left);
        runtime.simulate_mouse_drag_move(1, 0, MouseButton::Left);
        assert_eq!(runtime.document().focused(), Some(first));
    }

    #[test]
    fn simulated_click_targets_rendered_node() {
        let doc = Document::new();
        let text = doc.create_text("A");
        doc.append_child(doc.root(), text).unwrap();

        let seen = Arc::new(Mutex::new(None));
        let seen_for_handler = seen.clone();
        doc.on_click(text, move |event| {
            *seen_for_handler.lock().unwrap() = Some(event.target());
        })
        .unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        runtime.render().unwrap();
        runtime.simulate_click(0, 0);

        assert_eq!(*seen.lock().unwrap(), Some(text));
    }

    #[test]
    fn simulated_click_uses_stop_propagation() {
        let doc = Document::new();
        let root = doc.root();
        let text = doc.create_text("A");
        doc.append_child(root, text).unwrap();

        let calls = Arc::new(Mutex::new(Vec::new()));
        let child_calls = calls.clone();
        doc.on_click(text, move |event| {
            child_calls.lock().unwrap().push("child");
            event.stop_propagation();
        })
        .unwrap();

        let root_calls = calls.clone();
        doc.on_click(root, move |_| {
            root_calls.lock().unwrap().push("root");
        })
        .unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        runtime.render().unwrap();
        runtime.simulate_click(0, 0);

        assert_eq!(*calls.lock().unwrap(), vec!["child"]);
    }

    #[test]
    fn a_drag_that_selects_text_is_not_a_click() {
        let doc = Document::new();
        let text = doc.create_text("hello");
        doc.append_child(doc.root(), text).unwrap();
        let calls = Arc::new(Mutex::new(0));
        let calls_for_handler = calls.clone();
        doc.on_click(doc.root(), move |_| {
            *calls_for_handler.lock().unwrap() += 1;
        })
        .unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        runtime.render().unwrap();
        runtime.simulate_mouse_drag((0, 0), (1, 0));

        assert!(runtime.document().selection().is_some());
        assert_eq!(*calls.lock().unwrap(), 0);
    }

    #[test]
    fn a_press_on_unselectable_text_selects_nothing_and_clicks_on_the_same_node() {
        let doc = Document::new();
        let mut unselectable = Style::new();
        unselectable.selectable(false);
        doc.set_style(doc.root(), &unselectable).unwrap();
        let left = doc.create_text("ab");
        let right = doc.create_text("cd");
        doc.append_child(doc.root(), left).unwrap();
        doc.append_child(doc.root(), right).unwrap();
        let clicks = Arc::new(Mutex::new(Vec::new()));
        let clicks_for_handler = clicks.clone();
        doc.on_click(doc.root(), move |event| {
            clicks_for_handler.lock().unwrap().push(event.target());
        })
        .unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        runtime.render().unwrap();
        runtime.simulate_mouse_drag((0, 0), (1, 0));
        assert_eq!(runtime.document().selection(), None);
        assert_eq!(*clicks.lock().unwrap(), vec![left]);

        runtime.simulate_mouse_drag((0, 0), (2, 0));
        assert_eq!(runtime.document().selection(), None);
        assert_eq!(*clicks.lock().unwrap(), vec![left]);
    }

    #[test]
    fn a_selection_leaves_out_unselectable_text() {
        let doc = Document::new();
        let hello = doc.create_text("hello");
        let skipped = doc.create_box();
        let mut unselectable = Style::new();
        unselectable.selectable(false);
        doc.set_style(skipped, &unselectable).unwrap();
        let tab = doc.create_text("tab");
        let world = doc.create_text("world");
        doc.append_child(doc.root(), hello).unwrap();
        doc.append_child(doc.root(), skipped).unwrap();
        doc.append_child(skipped, tab).unwrap();
        doc.append_child(doc.root(), world).unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 20, 3);
        runtime.render().unwrap();
        runtime.simulate_mouse_drag((0, 0), (12, 0));
        assert_eq!(
            runtime.document().selected_text().as_deref(),
            Some("helloworld")
        );
    }

    #[test]
    fn drag_selects_across_sibling_text_nodes() {
        let doc = Document::new();
        let hello = doc.create_text("hello");
        let world = doc.create_text("world");
        doc.append_child(doc.root(), hello).unwrap();
        doc.append_child(doc.root(), world).unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 20, 3);
        runtime.render().unwrap();
        runtime.simulate_mouse_drag((1, 0), (7, 0));

        let (start, end) = runtime.document().selection().unwrap();
        assert_eq!(
            start,
            SelectionPoint {
                node: hello,
                offset: 1
            }
        );
        assert_eq!(
            end,
            SelectionPoint {
                node: world,
                offset: 3
            }
        );
    }

    #[test]
    fn reverse_drag_produces_the_same_ordered_range() {
        let doc = Document::new();
        let hello = doc.create_text("hello");
        let world = doc.create_text("world");
        doc.append_child(doc.root(), hello).unwrap();
        doc.append_child(doc.root(), world).unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 20, 3);
        runtime.render().unwrap();
        runtime.simulate_mouse_drag((7, 0), (1, 0));

        let (start, end) = runtime.document().selection().unwrap();
        // Both endpoint cells are included regardless of drag direction: the range
        // starts at the earlier cell and ends past the glyph under the later one.
        assert_eq!(
            start,
            SelectionPoint {
                node: hello,
                offset: 1
            }
        );
        assert_eq!(
            end,
            SelectionPoint {
                node: world,
                offset: 3
            }
        );
    }

    #[test]
    fn drag_is_confined_to_its_selection_boundary() {
        let doc = Document::new();
        let mut boundary_style = Style::new();
        boundary_style.selection_boundary(true);

        let sidebar = doc.create_box();
        doc.set_style(sidebar, &boundary_style).unwrap();
        let main = doc.create_box();
        doc.set_style(main, &boundary_style).unwrap();
        let side_text = doc.create_text("side");
        let main_text = doc.create_text("main content");
        doc.append_child(doc.root(), sidebar).unwrap();
        doc.append_child(doc.root(), main).unwrap();
        doc.append_child(sidebar, side_text).unwrap();
        doc.append_child(main, main_text).unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 30, 3);
        runtime.render().unwrap();
        // "side" occupies x 0..4, "main content" starts at x 4. Drag well into main.
        runtime.simulate_mouse_drag((1, 0), (8, 0));

        let (start, end) = runtime.document().selection().unwrap();
        assert_eq!(start.node, side_text);
        assert_eq!(end.node, side_text);
        // The focus snapped to the end of the boundary's text, not into `main`.
        assert_eq!(end.offset, 4);
    }

    #[test]
    fn two_columns_in_a_shared_boundary_select_the_dom_order_range() {
        let doc = Document::new();
        let left = doc.create_box();
        let right = doc.create_box();
        let one = doc.create_text("one\ntwo\nthree");
        let four = doc.create_text("four\nfive\nsix");
        doc.append_child(doc.root(), left).unwrap();
        doc.append_child(doc.root(), right).unwrap();
        doc.append_child(left, one).unwrap();
        doc.append_child(right, four).unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 20, 4);
        runtime.render().unwrap();
        // Anchor after "tw" in the left column, focus after "fi" in the right one.
        // Left column is 5 wide ("three"), so the right column starts at x 5.
        runtime.simulate_mouse_drag((2, 1), (6, 1));

        let (start, end) = runtime.document().selection().unwrap();
        // Everything between the two points in DOM order: the tail of the left
        // column and the head of the right one, including "three" untouched by the
        // pointer — browser semantics.
        assert_eq!(
            start,
            SelectionPoint {
                node: one,
                offset: 6
            }
        );
        assert_eq!(
            end,
            SelectionPoint {
                node: four,
                offset: 7
            }
        );
    }

    #[test]
    fn drag_from_empty_space_snaps_to_nearest_text() {
        let doc = Document::new();
        let text = doc.create_text("hello");
        doc.append_child(doc.root(), text).unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 20, 5);
        runtime.render().unwrap();
        // Anchor below the text and past its end, focus on the first glyph.
        runtime.simulate_mouse_drag((8, 2), (0, 0));

        let (start, end) = runtime.document().selection().unwrap();
        assert_eq!(
            start,
            SelectionPoint {
                node: text,
                offset: 0
            }
        );
        // The anchor snapped to the line's end offset.
        assert_eq!(
            end,
            SelectionPoint {
                node: text,
                offset: 5
            }
        );
    }

    #[test]
    fn drag_over_wide_glyph_continuation_selects_the_glyph() {
        let doc = Document::new();
        let text = doc.create_text("日本");
        doc.append_child(doc.root(), text).unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        runtime.render().unwrap();
        // x=1 is the continuation cell of 日 (width 2). Drag within the one glyph.
        runtime.simulate_mouse_down(0, 0, MouseButton::Left);
        runtime.simulate_mouse_drag_move(1, 0, MouseButton::Left);
        runtime.simulate_mouse_up(1, 0, MouseButton::Left);

        let (start, end) = runtime.document().selection().unwrap();
        assert_eq!(
            start,
            SelectionPoint {
                node: text,
                offset: 0
            }
        );
        assert_eq!(
            end,
            SelectionPoint {
                node: text,
                offset: "日".len()
            }
        );
    }

    #[test]
    fn selected_text_renders_reverse_video_by_default() {
        let doc = Document::new();
        let text = doc.create_text("hello");
        let mut style = Style::new();
        style.color(Color::white());
        style.background(Color::black());
        doc.set_style(text, &style).unwrap();
        doc.append_child(doc.root(), text).unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 20, 3);
        runtime.render().unwrap();
        runtime.simulate_mouse_drag((0, 0), (2, 0));
        runtime.render().unwrap();

        let selected = runtime.cell(1, 0).unwrap();
        assert_eq!(selected.fg, Some(ScreenColor::from_rgb(0, 0, 0)));
        assert_eq!(selected.bg, Some(ScreenColor::from_rgb(255, 255, 255)));

        let unselected = runtime.cell(4, 0).unwrap();
        assert_eq!(unselected.fg, Some(ScreenColor::from_rgb(255, 255, 255)));
        assert_eq!(unselected.bg, Some(ScreenColor::from_rgb(0, 0, 0)));
    }

    #[test]
    fn selected_text_uses_explicit_selection_colors() {
        let doc = Document::new();
        let text = doc.create_text("hello");
        let mut style = Style::new();
        style.color(Color::black());
        style.background(Color::white());
        style.selection_bg(Color::black());
        style.selection_fg(Color::white());
        doc.set_style(text, &style).unwrap();
        doc.append_child(doc.root(), text).unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 20, 3);
        runtime.render().unwrap();
        runtime.simulate_mouse_drag((0, 0), (2, 0));
        runtime.render().unwrap();

        let selected = runtime.cell(1, 0).unwrap();
        assert_eq!(selected.fg, Some(ScreenColor::from_rgb(255, 255, 255)));
        assert_eq!(selected.bg, Some(ScreenColor::from_rgb(0, 0, 0)));

        let unselected = runtime.cell(4, 0).unwrap();
        assert_eq!(unselected.fg, Some(ScreenColor::from_rgb(0, 0, 0)));
        assert_eq!(unselected.bg, Some(ScreenColor::from_rgb(255, 255, 255)));
    }

    #[test]
    fn a_crlf_line_selects_and_highlights_only_its_painted_text() {
        let doc = Document::new();
        let text = doc.create_text("ab\r\ncd");
        let mut style = Style::new();
        style.width(Length::Cells(10));
        style.color(Color::white());
        style.background(Color::black());
        doc.set_style(text, &style).unwrap();
        doc.append_child(doc.root(), text).unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 20, 3);
        runtime.render().unwrap();
        runtime.simulate_mouse_drag((0, 0), (5, 0));
        runtime.render().unwrap();

        let (_, end) = runtime.document().selection().unwrap();
        assert_eq!(
            end,
            SelectionPoint {
                node: text,
                offset: 2
            }
        );
        assert_eq!(runtime.document().selected_text().as_deref(), Some("ab"));
        let selected = runtime.cell(1, 0).unwrap();
        assert_eq!(selected.bg, Some(ScreenColor::from_rgb(255, 255, 255)));
        let past_the_text = runtime.cell(2, 0).unwrap();
        assert_eq!(past_the_text.bg, Some(ScreenColor::from_rgb(0, 0, 0)));
    }

    #[test]
    fn wide_glyph_selection_highlights_both_cells() {
        let doc = Document::new();
        let text = doc.create_text("日本");
        let mut style = Style::new();
        style.color(Color::white());
        style.background(Color::black());
        doc.set_style(text, &style).unwrap();
        doc.append_child(doc.root(), text).unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        runtime.render().unwrap();
        // Select only 日 (cells 0 and 1).
        runtime.simulate_mouse_down(0, 0, MouseButton::Left);
        runtime.simulate_mouse_drag_move(1, 0, MouseButton::Left);
        runtime.simulate_mouse_up(1, 0, MouseButton::Left);
        runtime.render().unwrap();

        // Head and continuation cell both carry the swapped background.
        let head = runtime.cell(0, 0).unwrap();
        let continuation = runtime.cell(1, 0).unwrap();
        assert_eq!(head.bg, Some(ScreenColor::from_rgb(255, 255, 255)));
        assert_eq!(continuation.bg, Some(ScreenColor::from_rgb(255, 255, 255)));

        // 本 stays unswapped.
        let outside = runtime.cell(2, 0).unwrap();
        assert_eq!(outside.bg, Some(ScreenColor::from_rgb(0, 0, 0)));
    }

    #[test]
    fn drag_inside_input_drives_input_selection() {
        let doc = Document::new();
        let input = doc.create_input("hello world");
        doc.append_child(doc.root(), input).unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 20, 3);
        runtime.render().unwrap();
        runtime.simulate_mouse_drag((0, 0), (4, 0));

        let doc = runtime.document();
        // Terminal-inclusive endpoints: cells 0..=4 select bytes 0..5.
        assert_eq!(doc.input_selection(input).unwrap(), Some(0..5));
        // The cursor follows the drag's focus end.
        assert_eq!(doc.input_cursor(input).unwrap(), 4);
        // The input is its own boundary: no document selection exists.
        assert_eq!(doc.selection(), None);
        assert_eq!(doc.selected_text(), None);
    }

    #[test]
    fn click_positions_input_cursor() {
        let doc = Document::new();
        let input = doc.create_input("hello");
        doc.append_child(doc.root(), input).unwrap();
        doc.set_input_selection(input, 0..4).unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 20, 3);
        runtime.render().unwrap();
        runtime.simulate_click(3, 0);

        let doc = runtime.document();
        assert_eq!(doc.input_cursor(input).unwrap(), 3);
        assert_eq!(doc.input_selection(input).unwrap(), None);
    }

    #[test]
    fn document_drag_does_not_cross_into_an_input() {
        let doc = Document::new();
        let text = doc.create_text("label");
        let input = doc.create_input("value");
        doc.append_child(doc.root(), text).unwrap();
        doc.append_child(doc.root(), input).unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 20, 3);
        runtime.render().unwrap();
        // "label" is cells 0..5, the input starts at cell 5. Drag deep into it.
        runtime.simulate_mouse_drag((1, 0), (8, 0));

        let doc = runtime.document();
        let (start, end) = doc.selection().unwrap();
        assert_eq!(start.node, text);
        assert_eq!(end.node, text);
        assert_eq!(end.offset, 5);
        // The input's own selection is untouched by a document drag.
        assert_eq!(doc.input_selection(input).unwrap(), None);
    }

    #[test]
    fn focused_masked_input_renders_selection_over_mask_glyphs() {
        let doc = Document::new();
        let input = doc.create_input("secret");
        doc.set_input_mask(input, Some('*')).unwrap();
        let mut style = Style::new();
        style.color(Color::white());
        style.background(Color::black());
        doc.set_style(input, &style).unwrap();
        doc.append_child(doc.root(), input).unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 20, 3);
        runtime.render().unwrap();
        runtime.document().focus(input).unwrap();
        runtime.simulate_mouse_drag((0, 0), (2, 0));
        runtime.render().unwrap();

        // Selected mask glyphs render reverse video; the value stays masked.
        let selected = runtime.cell(1, 0).unwrap();
        assert_eq!(selected.text, "*");
        assert_eq!(selected.bg, Some(ScreenColor::from_rgb(255, 255, 255)));

        let unselected = runtime.cell(4, 0).unwrap();
        assert_eq!(unselected.text, "*");
        assert_eq!(unselected.bg, Some(ScreenColor::from_rgb(0, 0, 0)));
    }

    #[test]
    fn drag_in_a_scrolled_container_selects_the_scrolled_content() {
        let doc = Document::new();
        let container = doc.create_box();
        let mut style = Style::new();
        style.flex_direction(crate::style::FlexDirection::Column);
        style.overflow_y(crate::style::Overflow::Scroll);
        style.scrollbar_show(crate::style::ScrollbarShow::Never);
        doc.set_style(container, &style).unwrap();
        doc.append_child(doc.root(), container).unwrap();

        let mut lines = Vec::new();
        for i in 0..8 {
            let text = doc.create_text(format!("line{i}"));
            doc.append_child(container, text).unwrap();
            lines.push(text);
        }

        let mut runtime = HeadlessRuntime::new(doc, 10, 4);
        runtime.render().unwrap();
        runtime.document().scroll_to(container, 0, 2).unwrap();
        runtime.render().unwrap();
        assert_eq!(runtime.cell(4, 0).unwrap().text, "2");

        // Screen row 0 now shows "line2": the mapping works on scroll-translated
        // paint geometry, so the drag lands in the node that scrolled into view.
        runtime.simulate_mouse_drag((0, 0), (3, 0));

        let (start, end) = runtime.document().selection().unwrap();
        assert_eq!(
            start,
            SelectionPoint {
                node: lines[2],
                offset: 0
            }
        );
        assert_eq!(
            end,
            SelectionPoint {
                node: lines[2],
                offset: 4
            }
        );
    }

    #[test]
    fn removing_a_selected_node_clears_the_selection() {
        let doc = Document::new();
        let text = doc.create_text("hello");
        doc.append_child(doc.root(), text).unwrap();

        let events = Arc::new(Mutex::new(Vec::new()));
        let events_for_handler = events.clone();
        doc.on_selection_change(move |event| {
            events_for_handler
                .lock()
                .unwrap()
                .push(event.selection.is_some());
        });

        let mut runtime = HeadlessRuntime::new(doc, 20, 3);
        runtime.render().unwrap();
        runtime.simulate_mouse_drag((0, 0), (3, 0));
        assert!(runtime.document().selection().is_some());

        let doc = runtime.document();
        doc.remove_node(text).unwrap();
        assert_eq!(doc.selection(), None);
        assert_eq!(*events.lock().unwrap(), vec![true, false]);
    }

    #[test]
    fn shrinking_selected_text_clamps_or_clears_the_selection() {
        let doc = Document::new();
        let text = doc.create_text("hello world");
        doc.append_child(doc.root(), text).unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 20, 3);
        runtime.render().unwrap();
        runtime.simulate_mouse_drag((2, 0), (8, 0));
        let doc = runtime.document();
        assert_eq!(doc.selection().unwrap().1.offset, 9);

        // Shrink but keep part of the range: offsets clamp to the new content.
        doc.set_text_content(text, "hell").unwrap();
        let (start, end) = doc.selection().unwrap();
        assert_eq!(start.offset, 2);
        assert_eq!(end.offset, 4);

        // Shrink past the whole range: the collapsed selection is cleared.
        doc.set_text_content(text, "h").unwrap();
        assert_eq!(doc.selection(), None);
    }

    #[test]
    fn selected_text_joins_rows_with_newlines() {
        let doc = Document::new();
        let mut column = Style::new();
        column.flex_direction(crate::style::FlexDirection::Column);
        doc.set_style(doc.root(), &column).unwrap();

        let first = doc.create_text("first line");
        let second = doc.create_text("second");
        doc.append_child(doc.root(), first).unwrap();
        doc.append_child(doc.root(), second).unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 20, 4);
        runtime.render().unwrap();
        runtime.simulate_mouse_drag((6, 0), (2, 1));

        assert_eq!(
            runtime.document().selected_text().as_deref(),
            Some("line\nsec")
        );
    }

    #[test]
    fn selected_text_concatenates_nodes_sharing_a_row() {
        let doc = Document::new();
        let hello = doc.create_text("hello ");
        let world = doc.create_text("world");
        doc.append_child(doc.root(), hello).unwrap();
        doc.append_child(doc.root(), world).unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 20, 3);
        runtime.render().unwrap();
        runtime.simulate_mouse_drag((0, 0), (10, 0));

        assert_eq!(
            runtime.document().selected_text().as_deref(),
            Some("hello world")
        );
    }

    #[test]
    fn selection_change_event_fires_on_change_and_clear_only() {
        let doc = Document::new();
        let text = doc.create_text("hello");
        doc.append_child(doc.root(), text).unwrap();

        let events = Arc::new(Mutex::new(Vec::new()));
        let events_for_handler = events.clone();
        doc.on_selection_change(move |event| {
            events_for_handler
                .lock()
                .unwrap()
                .push(event.selection.is_some());
        });

        let mut runtime = HeadlessRuntime::new(doc, 20, 3);
        runtime.render().unwrap();

        // A click with nothing selected clears nothing: no event.
        runtime.simulate_click(0, 0);
        assert_eq!(events.lock().unwrap().len(), 0);

        // One drag move → one change event; the release changes nothing.
        runtime.simulate_mouse_drag((0, 0), (3, 0));
        assert_eq!(*events.lock().unwrap(), vec![true]);

        // Clearing a non-empty selection fires with `None`.
        runtime.document().clear_selection();
        assert_eq!(*events.lock().unwrap(), vec![true, false]);

        // Clearing again is a no-op.
        runtime.document().clear_selection();
        assert_eq!(events.lock().unwrap().len(), 2);
    }

    #[test]
    fn click_clears_the_selection() {
        let doc = Document::new();
        let text = doc.create_text("hello");
        doc.append_child(doc.root(), text).unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 20, 3);
        runtime.render().unwrap();
        runtime.simulate_mouse_drag((0, 0), (3, 0));
        assert!(runtime.document().selection().is_some());

        runtime.simulate_click(2, 0);
        assert!(runtime.document().selection().is_none());
    }

    #[test]
    fn prevent_default_on_mouse_down_keeps_the_selection() {
        let doc = Document::new();
        let text = doc.create_text("hello");
        let button = doc.create_text("[ok]");
        doc.append_child(doc.root(), text).unwrap();
        doc.append_child(doc.root(), button).unwrap();
        doc.on_mouse_down(button, |event| event.prevent_default())
            .unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 20, 3);
        runtime.render().unwrap();
        runtime.simulate_mouse_drag((0, 0), (3, 0));
        let selected = runtime.document().selection();
        assert!(selected.is_some());

        // A press whose default is prevented neither clears nor restarts selection.
        runtime.simulate_click(6, 0);
        assert_eq!(runtime.document().selection(), selected);
    }

    fn record_selection_ends(doc: &Document) -> Arc<Mutex<Vec<SelectionEndEvent>>> {
        let ends = Arc::new(Mutex::new(Vec::new()));
        let ends_for_handler = ends.clone();
        doc.on_selection_end(move |event| ends_for_handler.lock().unwrap().push(event.clone()));
        ends
    }

    #[test]
    fn a_selection_drag_ends_once_on_release_with_where_it_ended() {
        let doc = Document::new();
        let text = doc.create_text("hello world");
        doc.append_child(doc.root(), text).unwrap();
        let ends = record_selection_ends(&doc);

        let mut runtime = HeadlessRuntime::new(doc, 20, 3);
        runtime.render().unwrap();
        runtime.simulate_mouse_down(1, 0, MouseButton::Left);
        runtime.simulate_mouse_drag_move(3, 0, MouseButton::Left);
        runtime.simulate_mouse_drag_move(6, 0, MouseButton::Left);
        assert!(ends.lock().unwrap().is_empty());
        runtime.simulate_mouse_up_with_modifiers(6, 0, MouseButton::Left, KeyModifiers::SHIFT);

        let ends = ends.lock().unwrap();
        assert_eq!(ends.len(), 1);
        assert_eq!(Some(ends[0].selection), runtime.document().selection());
        assert_eq!((ends[0].x, ends[0].y), (6, 0));
        assert_eq!(ends[0].modifiers, KeyModifiers::SHIFT);
        assert_eq!(
            runtime.document().selected_text().as_deref(),
            Some("ello w")
        );
    }

    #[test]
    fn presses_that_leave_nothing_selected_and_keyboard_extension_end_nothing() {
        let doc = Document::new();
        let mut column = Style::new();
        column.flex_direction(FlexDirection::Column);
        doc.set_style(doc.root(), &column).unwrap();
        let text = doc.create_text("hello");
        let input = doc.create_input("abc");
        let empty = doc.create_box();
        let mut boundary = Style::new();
        boundary.selection_boundary(true);
        boundary.height(Length::Cells(1));
        doc.set_style(empty, &boundary).unwrap();
        for node in [text, input, empty] {
            doc.append_child(doc.root(), node).unwrap();
        }
        let ends = record_selection_ends(&doc);

        let mut runtime = HeadlessRuntime::new(doc, 20, 3);
        runtime.render().unwrap();

        runtime.simulate_mouse_drag((0, 1), (2, 1));
        assert_eq!(
            runtime.document().input_selection(input).unwrap(),
            Some(0..3)
        );
        runtime.simulate_mouse_drag((0, 2), (3, 2));
        assert!(ends.lock().unwrap().is_empty());

        runtime.simulate_mouse_drag((0, 0), (1, 0));
        assert_eq!(ends.lock().unwrap().len(), 1);
        runtime.simulate_key_with_modifiers(KeyCode::Right, KeyModifiers::SHIFT);
        assert_eq!(runtime.document().selected_text().as_deref(), Some("hel"));
        // A press that only clears the selection.
        runtime.simulate_click(3, 0);
        assert_eq!(runtime.document().selection(), None);
        assert_eq!(ends.lock().unwrap().len(), 1);
    }

    /// A line of text and an Input under it, rendered and flushed once so later flushes hold
    /// only what changed.
    fn text_over_input(copy_on_select: bool) -> (HeadlessRuntime, NodeId) {
        let doc = Document::new();
        let mut column = Style::new();
        column.flex_direction(FlexDirection::Column);
        doc.set_style(doc.root(), &column).unwrap();
        let text = doc.create_text("hello world");
        let input = doc.create_input("typed");
        doc.append_child(doc.root(), text).unwrap();
        doc.append_child(doc.root(), input).unwrap();
        doc.set_copy_on_select(copy_on_select);
        let mut runtime = HeadlessRuntime::new(doc, 20, 3);
        runtime.render_flushed().unwrap();
        (runtime, input)
    }

    #[test]
    fn copy_on_select_copies_a_released_drag() {
        let (mut runtime, _) = text_over_input(true);

        runtime.simulate_mouse_drag((1, 0), (4, 0));
        runtime.render_flushed().unwrap();

        // "ello"
        assert_eq!(clipboard_writes_in(runtime.flush_output()), ["ZWxsbw=="]);
    }

    #[test]
    fn copy_on_select_copies_what_the_selection_end_listeners_left() {
        let (mut runtime, _) = text_over_input(true);
        let doc = runtime.document().clone();
        let d = doc.clone();
        doc.on_selection_end(move |_| d.clear_selection());

        runtime.simulate_mouse_drag((1, 0), (4, 0));
        runtime.render_flushed().unwrap();

        assert!(clipboard_writes_in(runtime.flush_output()).is_empty());
    }

    #[test]
    fn without_copy_on_select_a_released_drag_copies_nothing() {
        let (mut runtime, _) = text_over_input(false);

        runtime.simulate_mouse_drag((1, 0), (4, 0));
        runtime.render_flushed().unwrap();

        assert_eq!(runtime.document().selected_text().as_deref(), Some("ello"));
        assert!(clipboard_writes_in(runtime.flush_output()).is_empty());
    }

    #[test]
    fn copy_on_select_leaves_clicks_input_drags_and_keyboard_extension_alone() {
        let (mut runtime, input) = text_over_input(true);

        runtime.simulate_click(2, 0);
        runtime.simulate_mouse_drag((0, 1), (3, 1));
        assert!(runtime.document().input_selection(input).unwrap().is_some());
        runtime.simulate_mouse_down(1, 0, MouseButton::Left);
        runtime.simulate_mouse_up(1, 0, MouseButton::Left);
        runtime.render_flushed().unwrap();
        assert!(clipboard_writes_in(runtime.flush_output()).is_empty());

        runtime.simulate_mouse_drag((1, 0), (2, 0));
        runtime.render_flushed().unwrap();
        runtime.simulate_key_with_modifiers(KeyCode::Right, KeyModifiers::SHIFT);
        assert_eq!(runtime.document().selected_text().as_deref(), Some("ell"));
        runtime.render_flushed().unwrap();
        assert!(clipboard_writes_in(runtime.flush_output()).is_empty());
    }

    /// Two Text lines in a column, the second starting with a wide glyph, with "ello" and
    /// the wide glyph selected.
    fn selected_lines() -> (HeadlessRuntime, NodeId, NodeId) {
        let doc = Document::new();
        let mut column = Style::new();
        column.flex_direction(FlexDirection::Column);
        doc.set_style(doc.root(), &column).unwrap();
        let first = doc.create_text("hello");
        let second = doc.create_text("中b");
        doc.append_child(doc.root(), first).unwrap();
        doc.append_child(doc.root(), second).unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 4);
        runtime.render().unwrap();
        assert!(!runtime.document().selection_contains(1, 0));
        runtime.simulate_mouse_drag((1, 0), (1, 1));
        assert_eq!(
            runtime.document().selected_text().as_deref(),
            Some("ello\n中")
        );
        (runtime, first, second)
    }

    #[test]
    fn selection_contains_is_true_on_exactly_the_cells_painted_as_selected() {
        let (mut runtime, _, _) = selected_lines();
        let doc = runtime.document().clone();
        for (x, y) in [(1, 0), (4, 0), (0, 1), (1, 1)] {
            assert!(doc.selection_contains(x, y), "({x}, {y})");
        }
        // Unselected text, past the end of a selected line, and off any text.
        for (x, y) in [(0, 0), (5, 0), (2, 1), (0, 3)] {
            assert!(!doc.selection_contains(x, y), "({x}, {y})");
        }

        let overlay = doc.create_box();
        let mut over = Style::new();
        over.position(Position::Absolute { x: 2, y: 0 });
        over.width(Length::Cells(1));
        over.height(Length::Cells(1));
        doc.set_style(overlay, &over).unwrap();
        doc.append_child(doc.root(), overlay).unwrap();
        runtime.render().unwrap();
        assert!(!doc.selection_contains(2, 0));
        assert!(doc.selection_contains(3, 0));
    }

    /// Each selection press seen on `node` as its target, current target and button.
    fn record_selection_presses(
        doc: &Document,
        node: NodeId,
    ) -> Arc<Mutex<Vec<(NodeId, NodeId, MouseButton)>>> {
        let presses = Arc::new(Mutex::new(Vec::new()));
        let presses_for_handler = presses.clone();
        doc.on_selection_press(node, move |event| {
            presses_for_handler.lock().unwrap().push((
                event.target(),
                event.current_target(),
                event.button,
            ));
        })
        .unwrap();
        presses
    }

    fn count_clicks(doc: &Document, node: NodeId) -> Arc<Mutex<usize>> {
        let clicks = Arc::new(Mutex::new(0));
        let clicks_for_handler = clicks.clone();
        doc.on_click(node, move |_| *clicks_for_handler.lock().unwrap() += 1)
            .unwrap();
        clicks
    }

    #[test]
    fn a_press_on_the_selection_bubbles_from_the_text_and_still_clicks() {
        let (mut runtime, first, _) = selected_lines();
        let doc = runtime.document().clone();
        let presses = record_selection_presses(&doc, doc.root());
        let clicks = count_clicks(&doc, first);
        let selected = doc.selection();

        runtime.simulate_mouse_down(2, 0, MouseButton::Right);
        runtime.simulate_mouse_up(2, 0, MouseButton::Right);
        assert_eq!(
            *presses.lock().unwrap(),
            vec![(first, doc.root(), MouseButton::Right)]
        );
        assert_eq!(doc.selection(), selected);
        assert_eq!(*clicks.lock().unwrap(), 1);

        // A left press clears the selection once its listeners have run.
        runtime.simulate_click(2, 0);
        assert_eq!(presses.lock().unwrap().len(), 2);
        assert_eq!(doc.selection(), None);
        assert_eq!(*clicks.lock().unwrap(), 2);
    }

    #[test]
    fn preventing_a_left_selection_press_keeps_the_selection_and_starts_no_drag() {
        let (mut runtime, first, _) = selected_lines();
        let doc = runtime.document().clone();
        doc.on_selection_press(first, |event| event.prevent_default())
            .unwrap();
        let clicks = count_clicks(&doc, first);
        let selected = doc.selection();

        runtime.simulate_mouse_drag((2, 0), (4, 0));
        assert_eq!(doc.selection(), selected);
        runtime.simulate_click(2, 0);
        assert_eq!(doc.selection(), selected);
        assert_eq!(*clicks.lock().unwrap(), 2);
    }

    #[test]
    fn presses_off_the_selection_or_claimed_first_send_no_selection_press() {
        let (mut runtime, first, second) = selected_lines();
        let doc = runtime.document().clone();
        let presses = record_selection_presses(&doc, doc.root());

        runtime.simulate_mouse_down(0, 0, MouseButton::Right);
        runtime.simulate_mouse_down(5, 0, MouseButton::Right);

        let prevent = doc
            .on_mouse_down(first, |event| event.prevent_default())
            .unwrap();
        runtime.simulate_mouse_down(2, 0, MouseButton::Right);
        doc.remove_listener(prevent);

        let drag = doc.on_drag(second, |_| {}).unwrap();
        runtime.simulate_mouse_down(0, 1, MouseButton::Right);
        doc.remove_listener(drag);

        let modal = doc.create_box();
        let mut trap = Style::new();
        trap.stacking_context(true);
        trap.position(Position::Absolute { x: 0, y: 3 });
        trap.width(Length::Cells(2));
        trap.height(Length::Cells(1));
        doc.set_style(modal, &trap).unwrap();
        doc.append_child(doc.root(), modal).unwrap();
        runtime.render().unwrap();
        doc.push_focus_context(modal).unwrap();
        runtime.simulate_mouse_down(2, 0, MouseButton::Right);
        doc.pop_focus_context().unwrap();
        assert!(presses.lock().unwrap().is_empty());

        // Unclaimed again, the same press is one.
        runtime.simulate_mouse_down(2, 0, MouseButton::Right);
        assert_eq!(presses.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_selection_cleared_by_the_mouse_up_ends_nothing() {
        let doc = Document::new();
        let text = doc.create_text("hello");
        doc.append_child(doc.root(), text).unwrap();
        let clearing = doc.clone();
        doc.on_mouse_up(doc.root(), move |_| clearing.clear_selection())
            .unwrap();
        let ends = record_selection_ends(&doc);

        let mut runtime = HeadlessRuntime::new(doc, 20, 3);
        runtime.render().unwrap();
        runtime.simulate_mouse_drag((0, 0), (3, 0));

        assert_eq!(runtime.document().selection(), None);
        assert!(ends.lock().unwrap().is_empty());
    }

    #[test]
    fn simulated_scroll_targets_and_bubbles() {
        let doc = Document::new();
        let root = doc.root();
        let text = doc.create_text("A");
        doc.append_child(root, text).unwrap();

        let seen = Arc::new(Mutex::new(None));
        let seen_for_handler = seen.clone();
        doc.on_wheel(root, move |event| {
            *seen_for_handler.lock().unwrap() =
                Some((event.target(), event.current_target(), event.delta));
        })
        .unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        runtime.render().unwrap();
        runtime.simulate_wheel(0, 0, -2);

        assert_eq!(*seen.lock().unwrap(), Some((text, root, -2)));
    }

    #[test]
    fn simulated_key_and_text_dispatch_key_presses() {
        let doc = Document::new();
        let seen = Arc::new(Mutex::new(String::new()));
        let seen_for_handler = seen.clone();
        doc.on_key_press(doc.root(), move |event| {
            if let KeyCode::Char(ch) = event.code {
                seen_for_handler.lock().unwrap().push(ch);
            }
        })
        .unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        runtime.simulate_key(KeyCode::Char('a'));
        runtime.simulate_text("bc");

        assert_eq!(&*seen.lock().unwrap(), "abc");
    }

    #[test]
    fn simulated_text_fires_one_input_event_per_character() {
        let doc = Document::new();
        let input = doc.create_input("");
        doc.append_child(doc.root(), input).unwrap();
        doc.focus(input).unwrap();

        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        doc.on_input(input, move |event| {
            sink.lock().unwrap().push(event.value.clone());
        })
        .unwrap();

        let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 3);
        runtime.simulate_text("hey");

        // Each character is its own edit, carrying the value as of that keystroke — a
        // downstream binding sees every intermediate state, not just the final one.
        assert_eq!(
            &*seen.lock().unwrap(),
            &["h".to_string(), "he".to_string(), "hey".to_string()]
        );
        assert_eq!(doc.input_value(input).unwrap(), "hey");
    }

    /// A control chord reaches us as its plain letter, so without a modifier guard the
    /// insert arm would type ctrl+a as `a`.
    #[test]
    fn control_chords_do_not_type_into_an_input() {
        let doc = Document::new();
        let input = doc.create_input("");
        doc.append_child(doc.root(), input).unwrap();
        doc.focus(input).unwrap();

        let edits = Arc::new(Mutex::new(0usize));
        let sink = edits.clone();
        doc.on_input(input, move |_| {
            *sink.lock().unwrap() += 1;
        })
        .unwrap();

        let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 3);
        for chord in ['a', 'c', 'v', 'w', 'z'] {
            runtime.simulate_key_with_modifiers(KeyCode::Char(chord), KeyModifiers::CONTROL);
        }
        runtime.simulate_key_with_modifiers(KeyCode::Char('b'), KeyModifiers::ALT);

        assert_eq!(doc.input_value(input).unwrap(), "");
        assert_eq!(*edits.lock().unwrap(), 0);
    }

    /// The counterpart to the guard above: terminals report a capital as its uppercase
    /// char *plus* shift, so shift must not read as a chord.
    #[test]
    fn shifted_capitals_still_type_into_an_input() {
        let doc = Document::new();
        let input = doc.create_input("");
        doc.append_child(doc.root(), input).unwrap();
        doc.focus(input).unwrap();

        let mut runtime = HeadlessRuntime::new(doc.clone(), 20, 3);
        runtime.simulate_text("Hello There");

        assert_eq!(doc.input_value(input).unwrap(), "Hello There");
    }

    #[test]
    fn key_listeners_observe_modifiers() {
        let doc = Document::new();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        doc.on_key_press(doc.root(), move |event| {
            sink.lock().unwrap().push((event.code, event.modifiers));
        })
        .unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 3);
        runtime.simulate_key_with_modifiers(KeyCode::Char('c'), KeyModifiers::CONTROL);

        // Ctrl+C has no default action and no signal behind it — raw mode clears ISIG —
        // so a listener seeing the modifier is the only way it can be bound at all.
        assert_eq!(
            &*seen.lock().unwrap(),
            &[(KeyCode::Char('c'), KeyModifiers::CONTROL)]
        );
    }

    #[test]
    fn a_chorded_tab_does_not_move_focus() {
        let doc = Document::new();
        let first = doc.create_box();
        let second = doc.create_box();
        doc.append_child(doc.root(), first).unwrap();
        doc.append_child(doc.root(), second).unwrap();
        doc.set_focusable(first, true).unwrap();
        doc.set_focusable(second, true).unwrap();
        doc.focus(first).unwrap();

        let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 5);
        runtime.simulate_key_with_modifiers(KeyCode::Tab, KeyModifiers::CONTROL);
        assert_eq!(doc.focused(), Some(first));

        runtime.simulate_key(KeyCode::Tab);
        assert_eq!(doc.focused(), Some(second));
    }

    #[test]
    fn mouse_listeners_observe_modifiers() {
        let doc = Document::new();
        let target = doc.create_box();
        let mut style = Style::new();
        style.width(Length::Cells(6));
        style.height(Length::Cells(2));
        doc.set_style(target, &style).unwrap();
        doc.append_child(doc.root(), target).unwrap();

        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        doc.on_mouse_down(target, move |event| {
            sink.lock().unwrap().push(event.modifiers);
        })
        .unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 5);
        runtime.render().unwrap();
        runtime.simulate_mouse_down_with_modifiers(1, 0, MouseButton::Left, KeyModifiers::CONTROL);

        assert_eq!(&*seen.lock().unwrap(), &[KeyModifiers::CONTROL]);
    }

    /// A click is synthesized from the press/release pair, and reports the press's
    /// modifiers — releasing ctrl before the button still reads as a ctrl+click.
    #[test]
    fn a_click_reports_the_press_modifiers_not_the_release() {
        let doc = Document::new();
        let target = doc.create_box();
        let mut style = Style::new();
        style.width(Length::Cells(6));
        style.height(Length::Cells(2));
        doc.set_style(target, &style).unwrap();
        doc.append_child(doc.root(), target).unwrap();

        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        doc.on_click(target, move |event| {
            sink.lock().unwrap().push(event.modifiers);
        })
        .unwrap();

        let mut runtime = HeadlessRuntime::new(doc, 10, 5);
        runtime.render().unwrap();
        runtime.simulate_mouse_down_with_modifiers(1, 0, MouseButton::Left, KeyModifiers::CONTROL);
        runtime.simulate_mouse_up(1, 0, MouseButton::Left);

        assert_eq!(&*seen.lock().unwrap(), &[KeyModifiers::CONTROL]);
    }

    /// Modifiers are reported, not acted on: a chorded wheel still scrolls, leaving
    /// downstream to `prevent_default` if it wants the chord for something else.
    #[test]
    fn a_chorded_wheel_still_scrolls_by_default() {
        let doc = Document::new();
        let scroller = doc.create_box();
        let mut style = Style::new();
        style.flex_direction(crate::style::FlexDirection::Column);
        style.overflow_y(crate::style::Overflow::Scroll);
        doc.set_style(scroller, &style).unwrap();
        doc.append_child(doc.root(), scroller).unwrap();
        for i in 0..10 {
            let row = doc.create_text(format!("row{i}"));
            doc.append_child(scroller, row).unwrap();
        }

        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        doc.on_wheel(scroller, move |event| {
            sink.lock().unwrap().push(event.modifiers);
        })
        .unwrap();

        let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 5);
        runtime.render().unwrap();
        runtime.simulate_wheel_with_modifiers(1, 1, -1, KeyModifiers::CONTROL);

        assert_eq!(&*seen.lock().unwrap(), &[KeyModifiers::CONTROL]);
        assert!(doc.scroll_offset(scroller).y > 0);
    }

    const BEL: u8 = 0x07;

    fn bells_in(output: &[u8]) -> usize {
        output.iter().filter(|byte| **byte == BEL).count()
    }

    #[test]
    fn a_bell_rides_the_next_flush_and_leads_it() {
        let doc = Document::new();
        let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 3);

        doc.bell();
        runtime.render_flushed().unwrap();

        assert_eq!(bells_in(runtime.flush_output()), 1);
        assert_eq!(
            runtime.flush_output().first(),
            Some(&BEL),
            "the bell must lead the frame, not wait behind its cell writes"
        );
    }

    #[test]
    fn several_bells_before_one_frame_ring_once() {
        let doc = Document::new();
        let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 3);

        doc.bell();
        doc.bell();
        doc.bell();
        runtime.render_flushed().unwrap();

        assert_eq!(bells_in(runtime.flush_output()), 1);
    }

    #[test]
    fn a_bell_is_claimed_by_one_frame_only() {
        let doc = Document::new();
        let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 3);

        doc.bell();
        runtime.render_flushed().unwrap();
        assert_eq!(bells_in(runtime.flush_output()), 1);

        runtime.render_flushed().unwrap();
        assert_eq!(
            bells_in(runtime.flush_output()),
            0,
            "a rung bell must not echo on every later frame"
        );
    }

    #[test]
    fn a_bell_reaches_the_terminal_when_nothing_on_screen_changed() {
        let doc = Document::new();
        let text = doc.create_text("Hi");
        doc.append_child(doc.root(), text).unwrap();

        let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 3);
        // Settle the screen, so the next frame diffs to nothing at all.
        runtime.render_flushed().unwrap();

        doc.bell();
        runtime.render_flushed().unwrap();

        assert_eq!(bells_in(runtime.flush_output()), 1);
        assert!(
            !String::from_utf8_lossy(runtime.flush_output()).contains("Hi"),
            "this frame should have had no cell writes of its own"
        );
    }

    #[test]
    fn a_full_redraw_carries_the_bell_too() {
        let doc = Document::new();
        let text = doc.create_text("Hi");
        doc.append_child(doc.root(), text).unwrap();

        let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 3);
        doc.bell();
        // The first frame has no previous grid to diff against, so it redraws fully.
        runtime.render_flushed().unwrap();

        assert_eq!(bells_in(runtime.flush_output()), 1);
        assert_eq!(runtime.flush_output().first(), Some(&BEL));
    }

    fn clipboard_writes_in(output: &[u8]) -> Vec<String> {
        let output = String::from_utf8_lossy(output);
        output
            .split("\x1b]52;c;")
            .skip(1)
            .filter_map(|rest| {
                rest.split_once('\x07')
                    .map(|(payload, _)| payload.to_string())
            })
            .collect()
    }

    #[test]
    fn a_clipboard_write_rides_one_flush_only() {
        let doc = Document::new();
        let text = doc.create_text("Hi");
        doc.append_child(doc.root(), text).unwrap();
        let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 3);
        runtime.render_flushed().unwrap();

        doc.copy_to_clipboard("copied text");
        runtime.render_flushed().unwrap();
        assert_eq!(
            clipboard_writes_in(runtime.flush_output()),
            ["Y29waWVkIHRleHQ="]
        );

        runtime.render_flushed().unwrap();
        assert!(clipboard_writes_in(runtime.flush_output()).is_empty());
    }

    #[test]
    fn the_last_clipboard_write_before_a_flush_wins() {
        let doc = Document::new();
        let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 3);

        doc.copy_to_clipboard("first");
        doc.copy_to_clipboard("second");
        runtime.render_flushed().unwrap();

        assert_eq!(clipboard_writes_in(runtime.flush_output()), ["c2Vjb25k"]);
    }

    /// The devtools observation loop, end to end: a post-frame listener snapshots the
    /// document, a mutation lands between frames, and the next snapshot sees it.
    ///
    /// This is the evidence that `on_post_frame` plus `snapshot` is a complete change
    /// observation story, rather than a claim that one. It also pins something load-bearing
    /// and easy to break: `snapshot` takes the tree lock, so this only works because
    /// listeners are dispatched with no node guard held. A change that started dispatching
    /// post-frame from inside a guard would hang here rather than fail somewhere subtler.
    #[test]
    fn a_post_frame_listener_can_snapshot_the_document_it_was_told_about() {
        let doc = Document::new();
        let host = doc.create_box();
        doc.append_child(doc.root(), host).unwrap();

        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen_for_handler = seen.clone();
        let doc_for_handler = doc.clone();
        doc.on_post_frame(move |_| {
            let snapshot = doc_for_handler.snapshot();
            seen_for_handler.lock().unwrap().push(snapshot.nodes.len());
        });

        let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 3);
        runtime.render().unwrap();

        let text = doc.create_text("added");
        doc.append_child(host, text).unwrap();
        runtime.render().unwrap();

        // Root + host, then root + host + text: the listener observed the mutation without
        // being told anything about it beyond "a frame happened".
        assert_eq!(*seen.lock().unwrap(), vec![2, 3]);
    }

    // -- Composite opacity ------------------------------------------------------

    /// White text on black under a chain of boxes with the given opacities, outermost
    /// first; the text itself takes `own`. Returns the painted color of its first cell.
    fn faded_text(boxes: &[f64], own: f64) -> Option<ScreenColor> {
        let doc = Document::new();
        let mut black = Style::new();
        black.background(Color::black());
        doc.set_style(doc.root(), &black).unwrap();
        let mut parent = doc.root();
        for &opacity in boxes {
            let node = doc.create_box();
            let mut style = Style::new();
            style.opacity(opacity);
            doc.set_style(node, &style).unwrap();
            doc.append_child(parent, node).unwrap();
            parent = node;
        }
        let text = doc.create_text("x");
        let mut style = Style::new();
        style.color(Color::white());
        style.opacity(own);
        doc.set_style(text, &style).unwrap();
        doc.append_child(parent, text).unwrap();
        let mut runtime = HeadlessRuntime::new(doc, 2, 1);
        runtime.render().unwrap();
        runtime.cell(0, 0).unwrap().fg
    }

    #[test]
    fn a_nodes_opacity_fades_everything_inside_it() {
        assert_eq!(faded_text(&[0.5], 1.0), faded_text(&[], 0.5));
        assert_ne!(faded_text(&[0.5], 1.0), faded_text(&[], 1.0));
    }

    #[test]
    fn opacities_down_the_tree_multiply() {
        assert_eq!(faded_text(&[0.5, 0.5], 1.0), faded_text(&[], 0.25));
        assert_eq!(faded_text(&[0.5], 0.5), faded_text(&[], 0.25));
    }

    #[test]
    fn an_animated_opacity_fades_the_subtree_too() {
        let doc = Document::new();
        let mut black = Style::new();
        black.background(Color::black());
        doc.set_style(doc.root(), &black).unwrap();
        let parent = doc.create_box();
        doc.append_child(doc.root(), parent).unwrap();
        let text = doc.create_text("x");
        let mut white = Style::new();
        white.color(Color::white());
        doc.set_style(text, &white).unwrap();
        doc.append_child(parent, text).unwrap();

        let mut runtime = HeadlessRuntime::new(doc.clone(), 2, 1);
        doc.animate(
            parent,
            KeyframeAnimation::from_to(
                Duration::from_secs(1),
                [AnimatableProperty::Opacity(1.0)],
                [AnimatableProperty::Opacity(0.0)],
            ),
        )
        .unwrap();
        runtime.advance_time(Duration::from_millis(500));
        runtime.render().unwrap();
        assert_eq!(runtime.cell(0, 0).unwrap().fg, faded_text(&[], 0.5));
    }

    // -- Animation end ----------------------------------------------------------

    /// A node animating its opacity from 1 to 0.2 over 100ms, in `direction` for `iterations`.
    fn ending_animation(
        direction: AnimationDirection,
        iterations: u32,
    ) -> (Document, NodeId, AnimationHandle) {
        let doc = Document::new();
        let node = doc.create_box();
        doc.append_child(doc.root(), node).unwrap();
        let mut runtime = HeadlessRuntime::new(doc.clone(), 4, 1);
        runtime.render().unwrap();
        let animation = KeyframeAnimation::from_to(
            Duration::from_millis(100),
            [AnimatableProperty::Opacity(1.0)],
            [AnimatableProperty::Opacity(0.2)],
        )
        .direction(direction)
        .iterations(iterations);
        let handle = doc.animate(node, animation).unwrap();
        doc.advance_manual_time(Duration::from_millis(100 * u64::from(iterations) + 50));
        (doc, node, handle)
    }

    #[test]
    fn an_ended_animation_holds_its_last_frame_until_its_end_event_is_dispatched() {
        let (doc, node, handle) = ending_animation(AnimationDirection::Normal, 1);
        let events = doc.run_animation_upkeep();
        assert_eq!(events.len(), 1);
        // What the render task would paint before the event task gets to the end event.
        assert_eq!(doc.resolved_style(node).unwrap().opacity, 0.2);
        assert!(!lock::mutex(&doc.inner.animation).has_active());
        assert!(doc.run_animation_upkeep().is_empty());
        assert!(!doc.cancel_animation(handle));

        let mut state = RuntimeEventState::default();
        for event in events {
            process_runtime_event(&doc, event, &mut state);
        }
        assert_eq!(doc.resolved_style(node).unwrap().opacity, 1.0);
    }

    #[test]
    fn an_end_listener_change_replaces_the_held_frame() {
        let (doc, node, _) = ending_animation(AnimationDirection::Normal, 1);
        let d = doc.clone();
        doc.on_animation_end(node, move |_| {
            let _ = d.update_style(node, |s| s.opacity(0.0));
        })
        .unwrap();
        let mut state = RuntimeEventState::default();
        for event in doc.run_animation_upkeep() {
            process_runtime_event(&doc, event, &mut state);
        }
        assert_eq!(doc.resolved_style(node).unwrap().opacity, 0.0);
    }

    #[test]
    fn the_held_frame_is_where_the_last_iteration_finished() {
        let (doc, node, _) = ending_animation(AnimationDirection::Alternate, 2);
        doc.run_animation_upkeep();
        assert_eq!(doc.resolved_style(node).unwrap().opacity, 1.0);

        let (doc, node, _) = ending_animation(AnimationDirection::Reverse, 1);
        doc.run_animation_upkeep();
        assert_eq!(doc.resolved_style(node).unwrap().opacity, 1.0);

        let (doc, node, _) = ending_animation(AnimationDirection::Alternate, 1);
        doc.run_animation_upkeep();
        assert_eq!(doc.resolved_style(node).unwrap().opacity, 0.2);
    }

    #[test]
    fn a_late_upkeep_reports_no_iteration_past_the_last() {
        let doc = Document::new();
        let node = doc.create_box();
        doc.append_child(doc.root(), node).unwrap();
        let mut runtime = HeadlessRuntime::new(doc.clone(), 4, 1);
        runtime.render().unwrap();
        let animation = KeyframeAnimation::from_to(
            Duration::from_millis(100),
            [AnimatableProperty::Opacity(1.0)],
            [AnimatableProperty::Opacity(0.2)],
        )
        .iterations(3);
        doc.animate(node, animation).unwrap();
        doc.advance_manual_time(Duration::from_millis(1000));

        let events = doc.run_animation_upkeep();
        let iterations: Vec<u64> = events
            .iter()
            .filter_map(|event| match event {
                RuntimeEvent::AnimationIteration { iteration, .. } => Some(*iteration),
                _ => None,
            })
            .collect();
        assert_eq!(iterations, vec![2]);
        assert!(matches!(
            events.last(),
            Some(RuntimeEvent::AnimationEnd { .. })
        ));
    }

    /// Every control character a line of text can hold; a newline would end the line.
    fn control_chars() -> impl Iterator<Item = char> {
        ('\0'..='\u{9f}').filter(|ch| ch.is_control() && *ch != '\n')
    }

    /// Sequences that write the clipboard, clear the screen and set the title, in both the
    /// escaped and the C1 forms, and the characters that move the cursor.
    const HOSTILE: &str =
        "a\x1b]52;c;ZXZpbA==\x07b\x1b[2Jc\u{9b}2Jd\u{9d}0;t\u{9c}e\tf\rg\x7fh\u{85}i\0j";

    fn blanked(text: &str) -> String {
        text.replace(char::is_control, " ")
    }

    type Show = fn(&Document, NodeId, &str);

    /// Each kind of node that shows text, empty, and how to give it text.
    fn text_nodes(doc: &Document) -> Vec<(&'static str, NodeId, Show)> {
        let multiline = doc.create_input("");
        doc.set_input_multiline(multiline, true).unwrap();
        let interval = Duration::from_secs(1);
        vec![
            ("text", doc.create_text(""), |doc, node, text| {
                doc.set_text_content(node, text).unwrap();
            }),
            ("spans", doc.create_text(""), |doc, node, text| {
                let spans = text.chars().enumerate().map(|(index, ch)| {
                    let style = SpanStyle {
                        bold: index % 5 == 0,
                        ..SpanStyle::default()
                    };
                    Span::new(ch, style)
                });
                doc.set_text_spans(node, spans).unwrap();
            }),
            ("input", doc.create_input(""), |doc, node, text| {
                doc.set_input_value(node, text).unwrap();
            }),
            ("multiline input", multiline, |doc, node, text| {
                doc.set_input_value(node, text).unwrap();
            }),
            (
                "frames",
                doc.create_frames([""], interval),
                |doc, node, text| doc.set_frames(node, [text]).unwrap(),
            ),
            (
                "span frames",
                doc.create_frames([""], interval),
                |doc, node, text| {
                    let frame = [Span::plain(text)];
                    doc.set_frames_spans(node, [frame]).unwrap();
                },
            ),
        ]
    }

    /// What a node of the `kind`th kind sends the terminal for `text`, shown from the first frame
    /// on, which is a full redraw, or from the second on, which is a diff.
    fn sent(kind: usize, text: &str, mode: FlushMode) -> String {
        let doc = Document::new();
        let (_, node, show) = text_nodes(&doc).swap_remove(kind);
        doc.append_child(doc.root(), node).unwrap();
        let mut runtime = HeadlessRuntime::new(doc.clone(), 100, 24);
        if mode == FlushMode::Changes {
            runtime.render_flushed().unwrap();
        }
        show(&doc, node, text);
        runtime.render_flushed().unwrap();
        let latest = doc.performance_snapshot().latest.unwrap();
        assert_eq!(latest.render.flush_mode, mode);
        String::from_utf8(runtime.flush_output().to_vec()).unwrap()
    }

    fn assert_sends_controls_as_spaces(mode: FlushMode) {
        let kinds = text_nodes(&Document::new());
        for (kind, (name, ..)) in kinds.iter().enumerate() {
            let safe = sent(kind, &blanked(HOSTILE), mode);
            assert!(safe.contains('j'), "{name}: {safe:?}");
            assert_eq!(sent(kind, HOSTILE, mode), safe, "{name}");
            for ch in control_chars() {
                let text = format!("x{ch}y");
                assert_eq!(
                    sent(kind, &text, mode),
                    sent(kind, "x y", mode),
                    "{name}: {ch:?}"
                );
            }
        }
    }

    #[test]
    fn a_full_redraw_sends_control_characters_in_text_as_spaces() {
        assert_sends_controls_as_spaces(FlushMode::FullRedraw);
    }

    #[test]
    fn a_diff_sends_control_characters_in_text_as_spaces() {
        assert_sends_controls_as_spaces(FlushMode::Changes);
    }

    #[test]
    fn a_control_character_is_drawn_as_wide_as_it_is_measured() {
        for wrap in [TextWrap::NoWrap, TextWrap::Wrap] {
            for ch in control_chars() {
                let doc = Document::new();
                let mut root = Style::new();
                root.flex_direction(FlexDirection::Column);
                root.align_items(AlignItems::FlexStart);
                doc.set_style(doc.root(), &root).unwrap();
                let nodes = text_nodes(&doc);
                let mut style = Style::new();
                style.text_wrap(wrap);
                for (_, node, show) in &nodes {
                    show(&doc, *node, &format!("x{ch}y"));
                    doc.set_style(*node, &style).unwrap();
                    doc.append_child(doc.root(), *node).unwrap();
                }

                let mut runtime = HeadlessRuntime::new(doc.clone(), 20, 10);
                runtime.render().unwrap();
                for (name, node, _) in nodes {
                    let rect = doc.screen_rect(node).unwrap();
                    assert_eq!((rect.width, rect.height), (3, 1), "{name}: {ch:?}");
                    let row: Vec<String> = (0..4)
                        .map(|x| runtime.cell(x, rect.y).unwrap().text)
                        .collect();
                    assert_eq!(row, ["x", " ", "y", " "], "{name}: {ch:?}");
                }
            }
        }
    }

    #[test]
    fn a_control_character_is_blank_in_its_texts_own_style() {
        let doc = Document::new();
        let text = doc.create_text("");
        let marked = SpanStyle::default()
            .underline()
            .background(Color::rgb(255, 0, 0));
        doc.set_text_spans(text, [Span::new("a\tb", marked), Span::plain("c")])
            .unwrap();
        doc.append_child(doc.root(), text).unwrap();
        let mut runtime = HeadlessRuntime::new(doc, 10, 1);
        runtime.render().unwrap();

        let (letter, tab) = (runtime.cell(0, 0).unwrap(), runtime.cell(1, 0).unwrap());
        assert_eq!(tab.text, " ");
        assert!(tab.underline);
        assert_eq!((tab.fg, tab.bg), (letter.fg, letter.bg));
    }

    #[test]
    fn control_characters_set_as_drawing_characters_are_sent_as_spaces() {
        let frame = |ch: char, mask: bool| {
            let doc = Document::new();
            let input = doc.create_input("secret");
            if mask {
                doc.set_input_mask(input, Some(ch)).unwrap();
            }
            let mut style = Style::new();
            style.width(Length::Cells(12));
            style.height(Length::Cells(4));
            let charset = BorderCharset {
                top: ch,
                right: ch,
                bottom: ch,
                left: ch,
                top_left: ch,
                top_right: ch,
                bottom_left: ch,
                bottom_right: ch,
            };
            style.border(Border::new(charset));
            doc.set_style(input, &style).unwrap();
            doc.append_child(doc.root(), input).unwrap();
            let mut runtime = HeadlessRuntime::new(doc, 20, 6);
            runtime.render_flushed().unwrap();
            String::from_utf8(runtime.flush_output().to_vec()).unwrap()
        };
        // A newline used as a mask puts each grapheme on a line of its own.
        assert_eq!(frame('\n', false), frame(' ', false));
        for ch in control_chars() {
            assert_eq!(frame(ch, true), frame(' ', true), "{ch:?}");
        }
    }

    #[test]
    fn control_characters_in_a_scrollbar_are_sent_as_spaces() {
        let frame = |ch: char| {
            let doc = Document::new();
            let area = doc.create_box();
            let mut style = Style::new();
            style.width(Length::Cells(8));
            style.height(Length::Cells(4));
            style.overflow_y(Overflow::Scroll);
            style.scrollbar_show(ScrollbarShow::Always);
            style.scrollbar_charset(ScrollbarCharset {
                vertical_track: ch,
                vertical_thumb: ch,
                horizontal_track: ch,
                horizontal_thumb: ch,
            });
            doc.set_style(area, &style).unwrap();
            let text = doc.create_text("1\n2\n3\n4\n5\n6\n7\n8");
            doc.append_child(area, text).unwrap();
            doc.append_child(doc.root(), area).unwrap();
            let mut runtime = HeadlessRuntime::new(doc, 20, 6);
            runtime.render_flushed().unwrap();
            String::from_utf8(runtime.flush_output().to_vec()).unwrap()
        };
        // A vertical bar is one line per cell, so a carriage return is part of each line's break.
        for ch in control_chars().filter(|&ch| ch != '\r') {
            assert_eq!(frame(ch), frame(' '), "{ch:?}");
        }
    }

    #[test]
    fn text_with_control_characters_is_stored_and_copied_as_given() {
        let doc = Document::new();
        doc.set_copy_on_select(true);
        let given = "a\tb\x1b]0;t\x07c";
        let text = doc.create_text(given);
        doc.append_child(doc.root(), text).unwrap();
        let input = doc.create_input("");
        doc.set_input_value(input, given).unwrap();
        assert_eq!(doc.input_value(input).unwrap(), given);
        assert_eq!(doc.input_cursor(input).unwrap(), given.len());

        let mut runtime = HeadlessRuntime::new(doc.clone(), 20, 2);
        runtime.render_flushed().unwrap();
        runtime.simulate_mouse_drag((0, 0), (9, 0));
        assert_eq!(doc.selected_text().as_deref(), Some(given));
        assert_eq!(
            doc.text_offset_at(2, 0),
            Some(SelectionPoint {
                node: text,
                offset: 2
            })
        );

        runtime.render_flushed().unwrap();
        let copied = format!("\x1b]52;c;{}\x07", base64(given.as_bytes()));
        let output = String::from_utf8(runtime.flush_output().to_vec()).unwrap();
        let frame = output.strip_prefix(copied.as_str());
        assert!(
            frame.is_some_and(|frame| !frame.contains("\x1b]0;")),
            "{output:?}"
        );

        doc.copy_to_clipboard("by hand\t");
        runtime.render_flushed().unwrap();
        let copied = format!("\x1b]52;c;{}\x07", base64(b"by hand\t"));
        assert!(runtime.flush_output().starts_with(copied.as_bytes()));
    }

    #[test]
    fn a_crlf_in_a_single_line_input_takes_one_cell() {
        let doc = Document::new();
        let input = doc.create_input("a\r\nb");
        let mut root = Style::new();
        root.align_items(AlignItems::FlexStart);
        doc.set_style(doc.root(), &root).unwrap();
        doc.append_child(doc.root(), input).unwrap();
        doc.focus(input).unwrap();
        let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 1);
        runtime.render().unwrap();

        assert_eq!(runtime.cell(2, 0).unwrap().text, "b");
        assert_eq!(runtime.cursor().unwrap().x, 3);
        assert_eq!(doc.input_value(input).unwrap(), "a\r\nb");
        runtime.simulate_click(2, 0);
        assert_eq!(doc.input_cursor(input).unwrap(), 3);
    }
}
