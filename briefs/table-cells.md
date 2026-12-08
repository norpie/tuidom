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

Both steps built and committed: 78e8605 (grow), 2f47158 (spans). Six new tests in
`tuidom-components/src/table/tests.rs`; lint clean; workspace tests all pass (14 ignored, the doc examples).

- **Grow is a flag, `Column::grow()`, with `width` as the minimum.** The virtual grid the body is built on
  takes each column's width as a number (`tuidom-ui/src/view/virtual_grid.rs`), so taffy flex can't size
  the cells; the table has to compute widths itself either way. A flag covers the case seen (one free-text
  column taking the rest) without inventing flex weights nobody has asked for; several growing columns
  split the room evenly, the first ones taking the remainder.
- **How the room is measured.** `on_size_change` on the table's frame gives its content width; the
  growing columns get that, less the other columns and separators, less the bar's lead column under
  `RowHighlight::Bar`, less one cell kept free at the right. That cell is where the body's vertical
  scrollbar draws over the rows (it takes no layout, so it would cover the grown column's last cell) and
  where the header's last resize line sits when `widths` is given. Before the first size report the
  growing columns are their minimum. The scrollport doesn't depend on the content width (overflow scroll
  drops the content-size floor), so there is no feedback loop.
- **With `widths`:** an entry for a growing column is its minimum; a drag on its line starts from the
  width it shows. Dragging a growing column narrower therefore shows no change while it still has room to
  grow into (it grows back); dragging it wider makes it wider than the room and the rows scroll sideways.
  Dragging a fixed column wider shrinks the growing one.
- **Spans are `cell_spans: Callback<(usize, usize), Vec<Span>>` beside `cell`; both are now
  `#[prop(default)]`.** No caller changes. A cell is drawn from `cell_spans` where it returns spans, else
  from `cell`'s text, so an app can give spans for one column only. `Option<Callback>` as a prop would
  have gone through the signal-prop conversion (`tuidom-ui/src/prop.rs`), which needs `PartialEq`; an
  empty `Vec` as "none" avoids that. Every cell is now a spans text node (`dyn_spans`), a plain cell one
  unstyled span; content, layout and the existing tests are unchanged by it.
- **Spans are cut and padded like text**: `fit_spans` cuts at the column width less one and adds `…` in
  the style of the span it cut.
- **On the selected row a span's `color` and `background` are dropped** (bold, italic and the rest are
  kept), so the row draws in the selection's foreground on its fill, as `row_tone` is kept off it. Only
  cells whose spans carry a colour read `selected`, so plain and colourless cells don't re-run on a
  selection move; coloured cells do (the callback is asked again), as `Derived` doesn't stop equal values.

### Docs to add

`docs/components.md`, under `Table` (data):

> A column made with `Column::new(title, width).grow()` takes the room the other columns leave: `width`
> is its minimum, and several growing columns share the room evenly. The table keeps one cell free at
> its right edge, where the scrollbar draws and the last resize line sits. In a table narrower than its
> columns a growing column is its minimum, and the rows scroll sideways as usual. Given `widths`, a
> growing column's entry is its minimum.
>
> `cell_spans` gives a cell as `Span`s (`tuidom::spans`), each in its own colours, beside `cell`; a cell
> it returns no spans for is `cell`'s text, so spans can be given for one column only. Spans are cut with
> `…` and padded to the column as text is. On the selected row their colours and backgrounds are
> dropped, so the row draws in the selection's colours, as `row_tone` is.

`docs/FEATURES.md`, under the table's items: `- [x] A column that grows into the room left
(`Column::grow`)` and `- [x] Cells as spans (`cell_spans`), kept off the selection's colours`.

`docs/GLOSSARY.md`: nothing new; no new term.

`.plans/ISSUES.md`: "`Table` columns can't grow" and "`Table` cells are plain text": status fixed, with
the two commits above.

