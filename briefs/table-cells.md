# Brief: `Table`: a column that grows, and cells as spans

Role: worker. Branch: `worktree-table-cells` from `main`. Files it may touch: `tuidom-components/src/table/`, `tuidom-components/src/lib.rs` (exports).

Shared files: `docs/components.md`, `docs/GLOSSARY.md`, `docs/FEATURES.md` and `docs/code.md` are the lead's
while several workers run. Don't edit them; write the text you'd add or change into Findings under
"Docs to add", and the lead puts it in on landing. A `pub use` line in `tuidom-components/src/lib.rs` is
fine; the lead resolves those at rebase.

## The symptom

From `.plans/ISSUES.md`, "`Table` columns can't grow", and the entry "`Table` cells are plain text" (found in `claude-tui`, `~/repos/claude`). Read that entry in full.

The user chose (2026-12-08) both: a column that takes the room left (a `grow` flag, or a minimum width plus flex; pick and say why) and cells as spans (an optional `cell_spans` beside `cell`, or a change to `cell`; pick the one with less churn for callers), kept off the selected row's colours as `row_tone` is. Mind the horizontal scroll and the virtual grid the table is built on (`tuidom-ui/src/view/virtual_grid.rs`, read only).

## The evidence

See the issue entry, and the component's sources and tests under the paths above.

## What was ruled out, and how

Nothing yet.

## What a good answer looks like

Tests: a growing last column fills a wide table and shrinks to its minimum on a narrow one; a cell with two spans in two colours draws both, and the selected row draws them in the selection's colours. The workspace lint and tests from `CLAUDE.md` pass.

## Steps

Files for every step: `tuidom-components/src/table/mod.rs`, `tuidom-components/src/table/tests.rs`,
`tuidom-components/src/lib.rs` (exports only). Each step ends with its tests and the workspace lint passing.

1. **A column that grows.** `Column` gains `grow: bool` and a `.grow()` builder; a growing column's `width`
   is its minimum. The table measures its own content width (`on_size_change` on the frame) and hands the
   room the columns leave, less the bar's lead column and one cell kept free at the right (where the body's
   vertical scrollbar draws over the rows and the header's resize line sits), to the growing columns,
   split evenly, the first ones taking any remainder. `width_of`, the grid's spans, the header and
   sideways scrolling all use these shown widths; `widths` overrides a growing column's minimum, and a
   drag starts from the width it shows. Tests: a growing last column fills a wide table (its text uncut,
   its right edge one cell short of the table's) and on a narrow one is its minimum, with the table
   scrolling sideways as before; a growing column after a resize still fills.
2. **Cells as spans.** A `cell_spans: Callback<(usize, usize), Vec<Span>>` prop beside `cell` (both
   default). A cell is drawn from `cell_spans` when it gives any spans, else from `cell`'s text, so an app
   can give spans for one column and text for the rest. Spans are cut to the column with `…` and padded,
   as text is. On the selected row their `color` and `background` are dropped, so the row draws in the
   selection's colours as `row_tone` is kept off it. Tests: two spans in two colours draw both; selected,
   both take the selection's foreground; a long span run is cut with `…`; a column without spans falls
   back to `cell`.

Who builds: two code steps, so I build them myself (fewer than three; no coder).

## Findings
