//! # tuidom
//!
//! A DOM-based terminal UI library for Rust.
//!
//! tuidom is the browser engine layer for terminal UIs — providing the fundamental primitives
//! for building sophisticated TUI applications.

#![warn(missing_docs)]
#![warn(missing_debug_implementations)]

// `style!` expands to absolute `::tuidom::…` paths, which are not otherwise a valid way to
// name this crate from inside itself. The engine's own tests use the macro, so it has to be.
extern crate self as tuidom;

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
pub mod document;
/// Style system: [`Color`](style::Color), [`Style`](style::Style), [`StyleValue`](style::StyleValue), and supporting types.
pub mod style;

pub use document::{Document, DocumentSnapshot, NodeSnapshot, SelectionPoint};
pub use error::{Result, TuidomError};
pub use id::NodeId;
pub use node::{LayoutRect, LayoutView, NodeKindView, NodeView, ScrollOffset};
pub use tuidom_macros::style;
