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

- 16:55. Built as specced in one step (b0ca9ad): `KeyHint` takes `priority: i32` (default 0, higher
  kept longer), `StatusBar` takes `left_min: u16` (default 20). Existing callers compile unchanged.
- How it measures: the bar provides a `BarHints` context; the private `HintSide` component around
  `right` re-provides it as `Hints`, so only hints in `right` register (a hint on the left, as the old
  harness test has, is plain content). Each `KeyHint` registers id, priority and its key and label
  width, and hides itself with `Display::None` when the fit lists it. The right box's
  `on_size_change` reads every registered hint's rect from the same layout snapshot, so the width of
  the side's other content (`Ln 4`) comes out right whichever hints were shown, and a hint's padding
  is learned as its `extra` and kept while hidden. The left side is an unshrinking box inside a
  clipping (`overflow_x: Clip`, `min_width: 0`) one, followed by a muted `…` shown when the fit says
  the left is cut; the bar now has a 2-column flex gap so the sides never touch.
- Limits, written in the docs: a hint nested in another box inside `right` is not hidden (gap counting
  assumes hints are direct items); a margin in a hint's `style` is not counted; the left side is cut
  mid-character-run with no word rule.
- Tests (`status_bar/tests.rs`): four on the pure `fit` (drop order with priority ties, left cut to
  its minimum before a hint goes, other right content never hidden, nothing changed when it fits)
  and five harness ones: 40 columns with five hints keeps `q quit  ? help  tab switch` whole; a 43-
  column left with two hints at 40 columns shows `a very long file na…` and both hints, the `…` muted;
  80 columns shows all five and no `…`; widening 40 to 80 brings the hints back; a padded hint plus
  `Ln 4` keeps `Ln 4` and the higher-priority hint. Rebased onto main 56eee0c (derived needs
  `PartialEq`; `Fit` derives it). Lint clean; `cargo test --workspace` all pass (components 565).

### Docs to add

- `docs/components.md`, after the `StatusBar` paragraph (line ~716): "A bar too narrow for both sides
  makes room in a fixed order. The left side is cut to `left_min` columns (20 unless given) first,
  ending in a muted `…`; then `KeyHint`s placed directly in `right` are hidden whole, the lowest
  `priority` first (0 unless given; among equal ones the later hint goes first), until the left at
  that minimum fits beside the rest; only then is the left cut further. Other content in `right` is
  never hidden, and a hint on the left or nested in another box is cut with its side. So give the
  hints an app most needs, quit and help, the highest priority, and widening the bar brings the
  others back."
- `docs/FEATURES.md` line 719: `StatusBar` (no fill of its own; fits a narrow width by cutting its
  left side with `…` and hiding the lowest-priority hints) and `KeyHint` (bright key, muted action,
  a `priority`).
- `docs/GLOSSARY.md`: no new term needed.
- `docs/code.md`: nothing; the component keeps its files.
- `.plans/ISSUES.md`: mark "`StatusBar` content runs past its edge" fixed at b0ca9ad.
