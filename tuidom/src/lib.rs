//! A DOM-based terminal UI engine: a tree of nodes, and the layout, styling, painting, event
//! dispatch, focus, scrolling, selection and animation for it.
//!
//! Everything goes through a [`Document`]. It creates nodes and returns a [`NodeId`] for each, takes
//! their [`Style`](style::Style)s and listeners, and draws them until something calls
//! [`quit`](Document::quit):
//!
//! ```no_run
//! use tuidom::event::KeyCode;
//! use tuidom::{Document, style};
//!
//! #[tokio::main]
//! async fn main() -> Result<(), Box<dyn std::error::Error>> {
//!     let doc = Document::new();
//!
//!     let hello = doc.create_text("Press q to quit");
//!     doc.set_style(hello, &style! { color: oklch(0.8, 0.1, 260), bold: true })?;
//!     doc.append_child(doc.root(), hello)?;
//!
//!     let d = doc.clone();
//!     doc.on_key_press(doc.root(), move |key| {
//!         if key.code == KeyCode::Char('q') {
//!             d.quit();
//!         }
//!     })?;
//!
//!     doc.run().await?;
//!     Ok(())
//! }
//! ```
//!
//! The engine has no signals, templates or widgets. The `tuidom-ui` crate adds the first two, and
//! `tuidom-components` the third.
//!
//! # Where to look
//!
//! - [`mod@style`]: properties, colors and [`style!`].
//! - [`event`]: what listeners receive.
//! - [`animation`]: transitions and keyframes.
//! - [`canvas`] and [`image`]: cells and pixels the app provides.
//! - [`virtualize`]: window math for large collections.
//! - [`headless`]: rendering and simulated input without a terminal, for tests.
//!
//! The [guides](https://github.com/norpie/tuidom/blob/main/docs/README.md) explain each area,
//! starting with [getting started](https://github.com/norpie/tuidom/blob/main/docs/getting-started.md).
//!
//! # Features
//!
//! - `decode` (default): read PNG, JPEG, GIF and WebP into an [`ImageData`](image::ImageData).

#![warn(missing_docs)]
#![warn(missing_debug_implementations)]

// `style!` expands to absolute `::tuidom::…` paths, which are not otherwise a valid way to
// name this crate from inside itself. The engine's own tests use the macro, so it has to be.
extern crate self as tuidom;

// Compiles the programs in the README.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;

// Counts the test binary's allocations, so the heap metrics can be tested.
#[cfg(test)]
#[global_allocator]
static ALLOC: performance::CountingAllocator = performance::CountingAllocator::system();

/// Animation driver and types.
pub mod animation;
pub mod canvas;
/// Error types returned by tuidom APIs.
mod error;
/// Event types and dispatch.
pub mod event;
/// Render + event loop.
mod event_loop;
/// Centering and other geometry helpers.
pub mod geometry;
/// Headless runtime and screen inspection APIs.
pub mod headless;
/// Node handle types.
mod id;
pub mod image;
/// Internal document state.
mod inner;
/// Taffy-based flexbox layout.
pub(crate) mod layout;
mod lock;
/// Node data storage and views.
mod node;
mod paint_order;
mod panic;
/// Runtime performance metrics.
pub mod performance;
/// Screen buffer and rendering.
pub(crate) mod render;
mod runtime_event;

pub mod spans;
/// What the terminal is and what it can do.
pub mod terminal;
mod text;
/// Virtualization primitives: window range math for large collections.
pub mod virtualize;

/// The [`Document`] type and public API.
mod document;
/// Style system: [`Color`](style::Color), [`Style`](style::Style), [`StyleValue`](style::StyleValue), and supporting types.
pub mod style;

pub use document::{Document, DocumentSnapshot, NodeSnapshot, SelectionPoint};
pub use error::{Result, TuidomError};
pub use id::NodeId;
pub use node::{LayoutRect, LayoutView, NodeKindView, NodeView, ScrollOffset};
pub use panic::catch_handler_panic;
pub use tuidom_macros::style;
