# Design

What tuidom sets out to be, what it leaves to the code built on it, and the alternatives that were
considered and rejected. Reasons that belong to one area are in that area's guide; this page has
the ones that cross several.

## What it is

An engine that keeps a tree of nodes and draws it in a terminal, with a framework, a component
library, a router and charts in crates above it. The [README](../README.md#crates) shows how the
crates depend on each other.

Each crate uses only the public API of the ones below it. That keeps the engine usable without the
framework, and it means another framework could be built on the engine the same way `tuidom-ui`
is.

## What the engine leaves out

**Widgets.** The engine has six kinds of node: box, text, input, frames, canvas and image. Lists,
trees and tables differ in what selecting, expanding or sorting a row means, so a generic
collection node would fit none of them well. The engine provides what they have in common, such as
[window math](virtualization.md), scrolling and
[anchored positioning](layout.md#anchored-positioning), and the components are built from that.

**A modal node.** A modal needs its content drawn on top, focus kept inside it, and a way to
notice a press outside. Dropdowns, menus and dialogs need the same in different combinations, so
the engine has [focus contexts](focus-and-selection.md#focus-contexts) and paint order, and
`Modal` is a component.

**A debug overlay.** What one would show is available as data, through
[performance metrics](rendering.md#performance-metrics) and `doc.snapshot()`. An app can draw it
with ordinary nodes.

## Signals instead of a virtual DOM

The engine keeps scroll offsets, focus, selection and running animations by node, so replacing a
node [loses them](architecture.md#where-state-lives). A framework that rebuilds a subtree on each
change would reset the user's place in it. In `tuidom-ui`, a component's body runs once, and a
changed signal reruns only the bindings that read it, each of which updates a live node.

Signals are small `Copy` handles to values the runtime stores. Engine listeners have to be
`Send + Sync`, because the event task that runs them can move between threads, so a signal built
on `Rc` could not be captured in one. With a `Copy` handle, a closure can capture a signal without
cloning it first.

## One template syntax

`view!` is the only template for building a tree, and it belongs to the framework. A second macro
for the bare engine was dropped: code that uses the engine alone has the `create_*` and
`append_child` calls, and [`style!`](styling.md#the-style-macro) for the part that is verbose
without a macro.

Each macro crate serves one layer and expands only to that layer's types and the ones below.
`tuidom-macros` holds `style!`, and `tuidom-ui-macros` holds `view!` and `#[component]`. In a
single shared crate, an engine macro could come to depend on the framework without anyone
noticing.

## The components and the router are separate

`tuidom-components` and `tuidom-router` never depend on each other. A router that used themed
components would bring them into every routed app, and a component that knew about routes would be
no use without a router. An app that wants a link that navigates sets its route in the
component's click handler.

The router is also a test of the framework's public API. It is an ordinary user of `tuidom-ui`, so
anything it could not do from outside would show that the API is missing something.

## Routes are an enum

A `match` over the app's own enum already gives typed parameters and a compile error for a
missing screen. The router adds what `match` cannot do, which is to keep a
[chain of layouts](routing.md#chains) mounted while the screen inside them changes.

Chains are compared by position, without keys. Keys help when items change order, and the layouts
around a screen don't.

One rejected alternative needed no chains: `view!` would have kept a `match` arm mounted while its
variant stayed the same, and handed the variant's fields to the arm as signals. Those signals have
no value once the route moves to another variant. And a `match` written slightly differently from
what the macro expected would still have compiled and drawn correctly, while losing the user's
scroll position on each navigation.

## Left out on purpose

- **Key release and repeat events**: most terminals never send them. See
  [keyboard](events.md#keyboard).
- **Subscriptions to document changes**, and **`serde` on snapshots**: see
  [where state lives](architecture.md#where-state-lives).
- **Router history**: a history is a `Vec` of routes the app keeps. See [back](routing.md#back).
- **Leave guards**: only the app navigates, so it can ask before it does. See
  [leaving a screen](routing.md#leaving-a-screen).
- **A resource type for async data**: a spawned task and a signal cover it. See
  [scopes](reactive-ui.md#scopes-own-everything).
