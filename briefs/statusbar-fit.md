# Brief: `StatusBar` fits its width by dropping hints and cutting the left side

Role: worker. Branch: `worktree-statusbar-fit` from `main`. Files it may touch: `tuidom-components/src/status_bar/`, `tuidom-components/src/lib.rs` (exports).

Shared files: `docs/components.md`, `docs/GLOSSARY.md`, `docs/FEATURES.md` and `docs/code.md` are the lead's
while several workers run. Don't edit them; write the text you'd add or change into Findings under
"Docs to add", and the lead puts it in on landing. A `pub use` line in `tuidom-components/src/lib.rs` is
fine; the lead resolves those at rebase.

## The symptom

From `.plans/ISSUES.md`, "`StatusBar` content runs past its edge instead of fitting" (found in `claude-tui`, `~/repos/claude`). Read that entry in full.

The user chose (2026-12-08) to fix it: hints get a priority and the lowest are dropped whole while the bar is too narrow, and the left side is cut with `…` before the right loses anything. Decide the exact rule (for example: cut the left down to a minimum first, then drop hints lowest first, then cut the left further) and write it into the component docs. `KeyHint` is public; adding a priority must not break callers that don't give one. The bar's width comes from layout, so it likely needs `on_size_change` (as `Table` now does for its growing column, `tuidom-components/src/table/mod.rs`).

## The evidence

See the issue entry, and the component's sources and tests under the paths above.

## What was ruled out, and how

Nothing yet.

## What a good answer looks like

Tests: a bar of 40 columns with five hints keeps whole hints only, the highest-priority ones; a long left fact is cut with `…` before any hint goes; a wide bar shows everything unchanged. The workspace lint and tests from `CLAUDE.md` pass.

## Steps

The rule (goes into `StatusBar`'s docs): hints are `KeyHint`s placed directly in `right`, each with a
`priority` (default 0, higher kept longer; ties drop the later hint first). While the bar is too narrow,
the left side is first cut to `left_min` columns (a prop, default 20, or its own width if less); then
hints are dropped whole, lowest priority first, until left at that minimum plus the right side fit;
then, with every hint gone, the left side is cut further. A cut left side ends in `…`. The two sides
keep 2 columns between them. Right-side content that is not a `KeyHint` is never dropped.

How: the bar provides a hint registry (context) to its right side only, through a private component
wrapping `right`. Each `KeyHint` registers its id, priority and text width there and hides itself
(`Display::None`) when the bar's fit says so. The bar measures its content width, the left content's
natural width (an unshrinking box inside a clipping one) and the right side's width with the hints laid
out, all from `on_size_change` and the layout snapshot; a pure function picks the hidden hints and
whether the left is cut.

1. Pure fit function `fit(width, left, others, hints, left_min) -> Fit { hidden, cut }` in
   `status_bar/mod.rs`, with unit tests in `status_bar/tests.rs`. Check: its tests pass.
2. Registry, `KeyHint` `priority`, the right-side wrapper, the clipping left side with `…`, the bar's
   measuring, and the docs. Files: `status_bar/mod.rs`, `status_bar/tests.rs`. Check: the brief's three
   harness tests (40 columns, five hints keep the highest-priority whole hints; a long left is cut with
   `…` before any hint goes; a wide bar unchanged) plus the existing ones, and the workspace lint and tests.

Built by me: two code steps, small and in one file pair, under the three-step threshold for a coder.

## Findings
