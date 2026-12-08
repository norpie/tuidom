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

## Findings
