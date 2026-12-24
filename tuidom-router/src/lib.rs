//! Layout chains for `tuidom-ui`: frames that stay mounted while the screen inside them changes.
//!
//! There is no path matcher and no route table: an application's route is its own enum, and a
//! `match` over it builds a [`Chain`], the layouts a route shows plus its leaf. [`routed`] mounts
//! the chain a closure produces and follows it as the route changes, keeping the layouts two
//! routes share mounted.
//!
//! ```
//! use tuidom_router::{Chain, routed};
//! use tuidom_ui::{Children, View, component, state, view};
//!
//! #[derive(Clone, Copy, Default, PartialEq)]
//! enum Route {
//!     #[default]
//!     Inbox,
//!     Message(usize),
//! }
//!
//! #[component]
//! fn Shell(children: Children) -> View {
//!     view! { box { text("Mail"), { children } } }
//! }
//!
//! #[component]
//! fn Inbox() -> View {
//!     view! { text("No messages") }
//! }
//!
//! #[component]
//! fn Message(id: usize) -> View {
//!     view! { text(id.get()) }
//! }
//!
//! fn chain(route: Route) -> Chain {
//!     let shell = Chain::layout(|| Shell::builder().build());
//!     match route {
//!         Route::Inbox => shell.leaf(|| Inbox::builder().build()),
//!         Route::Message(id) => shell.leaf(move || Message::builder().id(state(id)).build()),
//!     }
//! }
//!
//! let route = state(Route::default());
//! let ui = routed(move || chain(route.get()));
//!
//! // Navigating is a write. The shell stays mounted.
//! route.set(Route::Message(4));
//! ```
//!
//! The [routing guide](https://github.com/norpie/tuidom/blob/main/docs/routing.md) covers what
//! navigation keeps, retained screens, focus and going back. The crate uses `tuidom-ui`'s public API
//! alone.
#![warn(missing_docs)]
#![warn(missing_debug_implementations)]

// Compiles the programs in the README.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;

mod chain;
mod routed;
#[cfg(test)]
mod tests;

pub use chain::{Chain, Layouts};
pub use routed::routed;
