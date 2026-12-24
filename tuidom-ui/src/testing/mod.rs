//! A headless harness for component tests: mount a view, drive it with simulated input, and
//! assert on the screen or on signals.
//!
//! [`Harness`] wires its root through [`App::mount_on`], so a test exercises the same session
//! wiring a real app uses, and each harness has its own session, so tests using it run in
//! parallel. It keeps the screen **settled**: every action settles before and after, and every
//! read settles first. Settling pumps queued flushes, then renders until two consecutive frames
//! match, since a frame can schedule work that only shows on the next one (a virtualized list
//! learning its viewport, for instance). A write from the test body, which runs outside any
//! event-task span and so defers like an off-thread write, is therefore in place before the next
//! action and visible on the next read, with nothing to call.
//!
//! ```
//! use tuidom_ui::testing::Harness;
//! use tuidom_ui::tuidom::event::KeyCode;
//! use tuidom_ui::{state, view};
//!
//! let saves = state(0);
//! let mut h = Harness::new(16, 1, move || {
//!     view! {
//!         box {
//!             focusable: true,
//!             on_click: move || saves.update(|n| *n += 1),
//!             on_key_press: move |key| {
//!                 if key.code == KeyCode::Enter {
//!                     saves.update(|n| *n += 1);
//!                 }
//!             },
//!             text("saves: "),
//!             text(saves.get()),
//!         }
//!     }
//! });
//! h.press(KeyCode::Tab);
//! h.press(KeyCode::Enter);
//! assert_eq!(saves.get(), 1);
//! h.click_text("saves");
//! assert_eq!(h.row(0), "saves: 2");
//! ```
//!
//! # Finding things
//!
//! A component body never sees the `NodeId`s it creates, so tests locate what they need from
//! outside. [`find_text`](Harness::find_text) and [`click_text`](Harness::click_text) work from
//! what is on screen, the way a user would. [`find_attr`](Harness::find_attr) finds a node tagged
//! with an attribute in `view!` (`"test_id": "save"`), for engine calls that need the node itself,
//! such as [`focus`](Harness::focus) or `scroll_to` through [`document`](Harness::document).
//!
//! # Time
//!
//! The document clock is frozen. [`advance`](Harness::advance) steps it exactly, so transitions,
//! keyframe animations, and `Frames` nodes can be asserted partway through. Timers inside spawned
//! tasks run on Tokio's clock instead; use `#[tokio::test(start_paused = true)]` for those.
//!
//! # Unsettled state
//!
//! [`document`](Harness::document) and [`runtime`](Harness::runtime) reach the underlying pieces
//! for tests that need to observe a state before it settles.
//!
//! # Panics
//!
//! Unlike the rest of the crate, the harness panics on failure instead of returning `Result`:
//! it only runs in tests, where a failed setup or render is a test failure like any assertion.
//! Messages say which harness step failed.
//!
//! Enabled by the `testing` feature.

use std::fmt;
use std::time::Duration;

use tuidom::Document;
use tuidom::NodeId;
use tuidom::event::{KeyCode, KeyModifiers, MouseButton};
use tuidom::headless::{HeadlessRuntime, ScreenCell, ScreenCursor, ScreenRegion};

use crate::app::{App, AppSession};
use crate::view::View;

/// Frames a settle may render before it gives up on the screen ever matching the last frame.
/// With the clock frozen, a settled UI stops changing within a frame or two; reaching this means
/// something re-renders on every frame.
const MAX_SETTLE_FRAMES: usize = 16;

/// A mounted app on a headless document, kept settled between steps of a test.
///
/// Dropping it tears the app down: the root scope is disposed and its session removed.
pub struct Harness {
    _session: AppSession,
    rt: HeadlessRuntime,
    doc: Document,
}

impl fmt::Debug for Harness {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Harness")
            .field("width", &self.rt.width())
            .field("height", &self.rt.height())
            .finish_non_exhaustive()
    }
}

impl Harness {
    /// Mount `root` on a fresh headless document of `width` × `height` cells and settle.
    ///
    /// `root` is the same kind of closure [`App::new`] takes, run once as the root component.
    /// The document clock is frozen from the start and moves only through
    /// [`advance`](Self::advance).
    pub fn new<F, V>(width: u16, height: u16, root: F) -> Harness
    where
        F: FnOnce() -> V + Send + Sync + 'static,
        V: Into<View>,
    {
        let doc = Document::new();
        // The runtime freezes the clock, so it is created before anything mounts and could start
        // a transition against the wall clock.
        let rt = HeadlessRuntime::new(doc.clone(), width, height);
        let session = App::new(root)
            .mount_on(&doc)
            .unwrap_or_else(|err| panic!("harness: mounting the root: {err}"));
        let mut harness = Harness {
            _session: session,
            rt,
            doc,
        };
        harness.settle();
        harness
    }

    /// Press a key on the focused node.
    pub fn press(&mut self, code: KeyCode) {
        self.act(|rt| rt.simulate_key(code));
    }

    /// Press a key with modifiers held.
    pub fn press_with(&mut self, code: KeyCode, modifiers: KeyModifiers) {
        self.act(|rt| rt.simulate_key_with_modifiers(code, modifiers));
    }

    /// Type `text` into the focused node, one key press per character.
    pub fn type_text(&mut self, text: &str) {
        self.act(|rt| rt.simulate_text(text));
    }

    /// Click the cell at `(x, y)`.
    pub fn click(&mut self, x: i32, y: i32) {
        self.act(|rt| rt.simulate_click(x, y));
    }

    /// Click the cell at `(x, y)` with modifiers held.
    pub fn click_with(&mut self, x: i32, y: i32, modifiers: KeyModifiers) {
        self.act(|rt| rt.simulate_click_with_modifiers(x, y, modifiers));
    }

    /// Press and release the right button at `(x, y)`, settling after each.
    pub fn right_click(&mut self, x: i32, y: i32) {
        self.act(|rt| rt.simulate_mouse_down(x, y, MouseButton::Right));
        self.act(|rt| rt.simulate_mouse_up(x, y, MouseButton::Right));
    }

    /// Move the pointer to `(x, y)` with no button held.
    pub fn hover(&mut self, x: i32, y: i32) {
        self.act(|rt| rt.simulate_mouse_move(x, y));
    }

    /// Press the left button at `from`, move to each of `through` in turn with it held, and
    /// release at the last point, settling after every step so each move sees the layout the
    /// previous one produced.
    pub fn drag(&mut self, from: (i32, i32), through: &[(i32, i32)]) {
        self.act(|rt| rt.simulate_mouse_down(from.0, from.1, MouseButton::Left));
        for &(x, y) in through {
            self.act(|rt| rt.simulate_mouse_drag_move(x, y, MouseButton::Left));
        }
        let (x, y) = through.last().copied().unwrap_or(from);
        self.act(|rt| rt.simulate_mouse_up(x, y, MouseButton::Left));
    }

    /// Turn the mouse wheel over `(x, y)`; a negative `delta` scrolls down, a positive one up.
    pub fn wheel(&mut self, x: i32, y: i32, delta: i16) {
        self.act(|rt| rt.simulate_wheel(x, y, delta));
    }

    /// Resize the screen.
    pub fn resize(&mut self, width: u16, height: u16) {
        self.act(|rt| rt.resize(width, height));
    }

    /// Advance the frozen document clock by exactly `delta`.
    ///
    /// Transitions, keyframe animations, and `Frames` nodes move forward by `delta`, and ones
    /// that finish dispatch their end events. A transition caught partway paints the same frame
    /// until the next advance, so settling mid-animation still terminates.
    ///
    /// This is the engine clock only. Timers inside spawned tasks run on Tokio's clock, which
    /// `#[tokio::test(start_paused = true)]` and `tokio::time::advance` control.
    pub fn advance(&mut self, delta: Duration) {
        self.act(|rt| rt.advance_time(delta));
    }

    /// Move focus to `node`.
    ///
    /// # Panics
    ///
    /// If the node does not exist or cannot take focus.
    pub fn focus(&mut self, node: NodeId) {
        self.settle();
        self.doc
            .focus(node)
            .unwrap_or_else(|err| panic!("harness: focusing {node:?}: {err}"));
        self.settle();
    }

    /// The text of row `y`, trailing blanks trimmed. Empty for a row off the screen.
    pub fn row(&mut self, y: i32) -> String {
        self.settle();
        self.row_text(y)
    }

    /// Every row of the screen, trailing blanks trimmed, joined with newlines.
    pub fn screen(&mut self) -> String {
        self.settle();
        (0..i32::from(self.rt.height()))
            .map(|y| self.row_text(y))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The painted cell at `(x, y)`, or `None` off the screen.
    pub fn cell(&mut self, x: i32, y: i32) -> Option<ScreenCell> {
        self.settle();
        self.rt.cell(x, y)
    }

    /// Where `needle` first appears on screen, as the `(x, y)` of the cell it starts in.
    ///
    /// Rows are searched top to bottom and each left to right; a match never spans rows. `None`
    /// when the text is not on screen, or when `needle` is empty.
    pub fn find_text(&mut self, needle: &str) -> Option<(i32, i32)> {
        self.settle();
        if needle.is_empty() {
            return None;
        }
        (0..i32::from(self.rt.height())).find_map(|y| {
            let (text, starts) = self.row_cells(y);
            let at = text.find(needle)?;
            // The cell whose text begins at or before the match's first byte.
            let cell = starts.partition_point(|&(offset, _)| offset <= at) - 1;
            Some((starts[cell].1, y))
        })
    }

    /// Click the first cell of the first place `needle` appears on screen.
    ///
    /// # Panics
    ///
    /// If `needle` is not on screen.
    pub fn click_text(&mut self, needle: &str) {
        let Some((x, y)) = self.find_text(needle) else {
            panic!(
                "harness: no {needle:?} on screen to click:\n{}",
                self.screen()
            );
        };
        self.click(x, y);
    }

    /// The first node in document order whose attribute `key` is `value`, such as one tagged
    /// `"test_id": "save"` in `view!`.
    pub fn find_attr(&mut self, key: &str, value: &str) -> Option<NodeId> {
        self.settle();
        self.doc
            .snapshot()
            .nodes
            .into_iter()
            .find(|node| node.attrs.get(key).is_some_and(|v| v == value))
            .map(|node| node.id)
    }

    /// The document the app is mounted on.
    pub fn document(&self) -> &Document {
        &self.doc
    }

    /// The headless runtime, for anything the harness does not wrap. Nothing it does is settled
    /// until the next harness action or read.
    pub fn runtime(&mut self) -> &mut HeadlessRuntime {
        &mut self.rt
    }

    /// Run one action between two settles, so it sees every earlier write and its own effects
    /// are in place before the next step.
    fn act(&mut self, action: impl FnOnce(&mut HeadlessRuntime)) {
        self.settle();
        action(&mut self.rt);
        self.settle();
    }

    /// Pump queued flushes and render until the screen stops changing.
    fn settle(&mut self) {
        let mut last = None;
        for _ in 0..MAX_SETTLE_FRAMES {
            self.rt.pump();
            if let Err(err) = self.rt.render() {
                panic!("harness: rendering a frame: {err}");
            }
            let frame = self.frame();
            if last.as_ref() == Some(&frame) {
                return;
            }
            last = Some(frame);
        }
        panic!(
            "harness: the screen was still changing after {MAX_SETTLE_FRAMES} frames; \
             something re-renders on every frame"
        );
    }

    fn frame(&self) -> (ScreenRegion, Option<ScreenCursor>) {
        let region = self
            .rt
            .screen_region(0, 0, self.rt.width(), self.rt.height());
        (region, self.rt.cursor())
    }

    fn row_text(&self, y: i32) -> String {
        self.row_cells(y).0.trim_end().to_string()
    }

    /// Row `y`'s joined cell text, plus the byte offset and column where each cell's text
    /// starts. A wide glyph's continuation cell contributes no text, so offsets and columns
    /// drift apart after one and the map is how a match finds its column.
    fn row_cells(&self, y: i32) -> (String, Vec<(usize, i32)>) {
        let mut text = String::new();
        let mut starts = Vec::new();
        for x in 0..self.rt.width() as i32 {
            let Some(cell) = self.rt.cell(x, y) else {
                continue;
            };
            if cell.is_wide_continuation {
                continue;
            }
            starts.push((text.len(), x));
            text.push_str(&cell.text);
        }
        (text, starts)
    }
}

#[cfg(test)]
mod tests;
