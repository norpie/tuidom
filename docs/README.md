# tuidom documentation

Five kinds of documentation live here, and each answers a different question. Knowing
which is which is most of the value — it is why none of them repeat each other, and the
rule that keeps them from drifting.

| Ask | Read |
|---|---|
| *What does this word mean here?* | [`GLOSSARY.md`](GLOSSARY.md) |
| *How do I do X?* | the guides below |
| *Why is it built this way, and what is left out?* | [`design.md`](design.md) |
| *Does it exist yet?* | [`FEATURES.md`](FEATURES.md) |
| *What does this signature do?* | rustdoc — `cargo doc --open` |

And one more, for contributors: [`STYLE.md`](STYLE.md) — the conventions every change to
the codebase follows.

## The split rule

**The glossary defines. The guides explain. Neither does the other's job.**

A glossary entry is one or two sentences: enough to recognize the term and know which
guide owns it. It does not carry rationale, and it does not carry code.

A guide is task-ordered prose with code. When it needs a concept, it links to the glossary
rather than re-defining it. When it finds itself explaining what a term *means* for more
than a sentence, that belongs in the glossary and the guide should link instead.

This matters because the two drift silently otherwise: the same idea explained twice ages
at two different rates, and a reader has no way to tell which copy is current. One home
per fact.

`FEATURES.md` is checkboxes and nothing else. If it starts explaining *why* something
works the way it does, that reasoning belongs in a guide.

`design.md` holds goals and rejected alternatives that cross several areas. A reason that
concerns one area goes in that area's guide, and `design.md` links to it.

## Guides

There is one for each area of the engine and one for each crate above it, and
[look and feel](look-and-feel.md) on laying out an app in the components' style.

- [**Getting started**](getting-started.md) — build a first application: document, tree,
  style, focus, input, and how to test it without a terminal
- [**Architecture**](architecture.md) — what a `Document` actually is, where state lives,
  how a frame happens, and the concurrency rules that follow from it

- [**Styling**](styling.md) — `Style`, inheritance, pseudo-states, borders, half-block
  edges, and node attributes
- [**Colors**](colors.md) — OKLCH, variables, derivations, and the resolution order that
  makes `current_bg()` non-circular
- [**Layout**](layout.md) — flexbox in terminal cells, positioning, reading computed
  geometry, and centering when the space is odd

- [**Events**](events.md) — dispatch and propagation, default actions and
  `prevent_default`, coalescing, and the events that report what the engine did
- [**Focus and selection**](focus-and-selection.md) — focus contexts and the focus stack,
  inert versus disabled, spatial navigation, and screen-wide text selection

- [**Scrolling**](scrolling.md) — overflow and what it does to layout, scroll offsets,
  wheel chaining, culling, and scrollbars
- [**Virtualization**](virtualization.md) — the spacer pattern, window math, measurement
  caches, and anchoring
- [**Animation**](animation.md) — transitions, keyframe animations, frames nodes, and the
  tick that only exists while something moves
- [**Rendering**](rendering.md) — paint order and z-index, the cell grid, canvases, images,
  diffing, and the cursor
- [**Testing**](testing.md) — the headless runtime, frozen time, simulated input, and
  screen inspection

- [**Reactive UI**](reactive-ui.md) — `tuidom-ui`: signals, scopes, the `view!` template,
  components, reaching nodes, virtual lists and grids, and testing with `Harness`
- [**Components**](components.md) — `tuidom-components`: themes, the conventions the
  components share, and a tour of the catalogue
- [**Look and feel**](look-and-feel.md) — the native style for an app built on the
  components: colors by role, surfaces without borders, the accent bar, spacing, and opencode's
  screens as layout sketches
- [**Routing**](routing.md) — `tuidom-router`: the route enum, layout chains, what
  navigation keeps, retention, and back
- [**Charts**](charts.md) — `tuidom-charts`: drawing charts into a canvas, scales and
  ticks, axes, and the themed chart components

## Reading order

If you are new to tuidom, `README.md` in the repo root says what it is and why it exists.
From there the glossary is unusually readable front-to-back — it is organized by area
(core concepts, layout, styling, colors, events, focus, animation, rendering, then the
reactive UI, components, routing and charts), not alphabetically, so reading a section is a decent tour of
that part of the code.

For how the pieces fit together at runtime rather than what they are called,
`examples/demo.rs` exercises most of the surface in one file. For the framework layer,
`tuidom-components/examples/showcase.rs` shows each component and `tracker.rs` an app
built from them, `tuidom-router/examples/mail.rs` is a routed app, and
`tuidom-charts/examples/dashboard.rs` plots live data.

## A note on code in these docs

Snippets in the guides are illustrative and are not compiled. They are checked against real
signatures when written, but they can fall behind the API without anything failing. The programs in
the READMEs and the examples in rustdoc are compiled as doc tests, except those in the two macro
crates, which are fenced as `ignore`. **The signatures in rustdoc and the test suite are
authoritative; these guides are not.** If a snippet and a signature disagree,
the signature is right and the snippet is a bug worth reporting.
