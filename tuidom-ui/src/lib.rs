//! A reactive framework for terminal UIs on the [`tuidom`] engine.
//!
//! State lives in signals. A component describes its nodes once with [`view!`], and a change to a
//! signal reruns only the bindings that read it. [`App`] owns the document and runs it:
//!
//! ```no_run
//! use tuidom_ui::tuidom::event::KeyCode;
//! use tuidom_ui::{App, View, component, node_ref, on_mount, state, use_document, view};
//!
//! #[component]
//! fn Counter(start: i32) -> View {
//!     let count = state(start.get());
//!     let counter = node_ref();
//!     on_mount(move || counter.focus());
//!
//!     view! {
//!         box {
//!             ref: counter,
//!             focusable: true,
//!             on_key_press: move |key| match key.code {
//!                 KeyCode::Char('+') => count.update(|n| *n += 1),
//!                 KeyCode::Char('q') => {
//!                     if let Some(doc) = use_document() {
//!                         doc.quit();
//!                     }
//!                 }
//!                 _ => {}
//!             },
//!             text("+ to count, q to quit: "),
//!             text(count.get()),
//!         }
//!     }
//! }
//!
//! #[tokio::main]
//! async fn main() -> std::io::Result<()> {
//!     App::new(|| view! { Counter { start: 0 } }).run().await
//! }
//! ```
//!
//! The template's grammar is in the docs of [`view!`], and what a component's parameters can be in
//! those of [`#[component]`](macro@component).
//!
//! # Signals
//!
//! The signal runtime under the views touches no document, and can be used and tested without one:
//!
//! ```
//! use tuidom_ui::{batch, derived, effect, state};
//!
//! let count = state(0);
//! let doubled = derived(move || count.get() * 2);
//! let seen = state(Vec::new());
//!
//! effect(move || {
//!     let value = doubled.get();
//!     seen.update(|seen| seen.push(value));
//! });
//!
//! // Both writes reach the effect as one change.
//! batch(|| {
//!     count.set(1);
//!     count.set(2);
//! });
//! assert_eq!(seen.get(), [0, 4]);
//! ```
//!
//! The [reactive UI guide](https://github.com/norpie/tuidom/blob/main/docs/reactive-ui.md)
//! explains signals, scopes, templates and components in order.
//!
//! # Features
//!
//! - `testing`: the `testing` module, whose `Harness` mounts a view without a terminal and drives it
//!   with simulated input. Enable it in your dev-dependencies.
#![warn(missing_docs)]
#![warn(missing_debug_implementations)]

// Compiles the programs in the README.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;

// The `view!` macro expands to absolute paths: the name a downstream manifest gives this crate,
// and `::tuidom_ui` here, which this alias is what makes resolve.
extern crate self as tuidom_ui;

mod app;
mod callback;
mod lock;
mod prop;
mod runtime;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
mod view;

/// The engine this crate is built on, so an app needs no dependency of its own on it and
/// cannot pick another version of it.
pub use tuidom;

pub use app::{App, AppSession};
pub use callback::Callback;
pub use prop::{Bound, ComponentProps, WithChildren};
pub use runtime::{
    Derived, Scope, Signal, batch, derived, effect, on_cleanup, provide_context, spawn, state,
    untracked, use_context,
};
/// Support for code `view!` and `#[component]` expand to. Not public API.
#[doc(hidden)]
pub mod __private {
    pub use crate::prop::{
        Assign, AssignAny, AssignEq, ComponentBody, FromPropExpr, PropValue, prop_expr,
    };
    pub use crate::view::template::{
        FramesFromSpans, FramesFromStrings, SpanFrame, TextFromSpans, TextFromString,
    };
    pub use crate::view::{__dyn_frames_content, __dyn_text_content, FramesContent, TextContent};
}

// `component` names two things in two namespaces: the attribute macro (macro namespace) that
// rewrites a component function, and the `view::component` value (below) it lowers to. They
// coexist under one path — `#[component]` finds the macro, `component(..)` the function.
pub use tuidom_ui_macros::{component, view};
pub use view::{
    Children, Element, Frames, Mounted, NodeRef, Text, View, VirtualGrid, VirtualGridRef,
    VirtualList, VirtualListRef, boxed, canvas, component, dyn_frames, dyn_span_frames, dyn_spans,
    dyn_text, dynamic, fragment, frames, image, input, keyed, mount, node_ref, on_mount,
    on_selection_end, portal, span_frames, spans, text, use_document, use_selection, virtual_grid,
    virtual_grid_ref, virtual_list, virtual_list_ref,
};

/// A [`Derived`] computing `expr`: shorthand for `derived(move || expr)`.
#[macro_export]
macro_rules! derived {
    ($expr:expr $(,)?) => {
        $crate::derived(move || $expr)
    };
}

/// `handle` itself, unchanged: a [`Signal`] or [`Derived`] passed along rather than read.
///
/// It does nothing to its argument. In a `#[component(reactive)]` body, where a signal's name
/// stands for its value, it keeps the handle.
#[macro_export]
macro_rules! signal {
    ($handle:expr $(,)?) => {
        $handle
    };
}
