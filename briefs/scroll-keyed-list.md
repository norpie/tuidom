# Brief: a measured virtual list that takes items inserted before its window

Role: worker. Branch: `worktree-scroll-keyed-list` from `main`. Files it may touch:
`tuidom-ui/src/view/mod.rs` (the virtual list parts only), `tuidom-ui/src/view/virtual_ref.rs`, new files
under `tuidom-ui/src/view/` for the list and its tests, `tuidom/src/virtualize/`, `tuidom-ui/src/lib.rs`
(exports), `docs/virtualization.md`, and the virtual list section of `docs/reactive-ui.md`. Milestone
`scroll`, stage 2 (`plans/scroll.md`).

Shared files: `docs/GLOSSARY.md`, `docs/FEATURES.md`, `docs/code.md` and `docs/components.md` are the
lead's while several workers run. Don't edit them; write the text you'd add into Findings under
"Docs to add". Other workers are in `tuidom-components/`; stay out of it.

## The symptom

From `.plans/ISSUES.md`, "`virtual_list_measured` can't take items added before its window" (found in
`claude-tui`, `~/repos/claude`). Read that entry in full. A transcript pages older history in at the top
and grows at the bottom. `virtual_list`/`virtual_list_measured` (`tuidom-ui/src/view/mod.rs`, around line
775) key items and the measurement cache (`tuidom/src/virtualize/measure.rs`) by index, so a page put in
front rebinds mounted items to other data, gives every recorded height to another item, and leaves the
offset where it was, so the view jumps by the page's height. A plain keyed `each` keeps identity but costs
about 3 ms a wheel tick at 1 000 rows and 90 ms at 21 000.

## The evidence

- Stage 1 landed `scroll_anchor` (`briefs/done/scroll-anchor.md`, `docs/scrolling.md` "Keeping place when
  content changes above"): it keeps the first in-flow direct child on screen at its row. Its worker noted
  that a virtual list's top spacer is a direct child of the scroll node and would be picked as the anchor
  when it is the first child on screen, which holds nothing useful. So anchoring a virtual list is this
  list's own job (or the spacer must be skipped); decide which and say why.
- `derived` now needs `T: PartialEq`, and an equal recompute reruns nothing (`docs/reactive-ui.md`).

## What was ruled out, and how

Nothing yet.

## What a good answer looks like

A measured virtual list keyed by an item key (for example `key: Fn(usize) -> K`), whose mounted items and
cached measurements follow their keys, and which keeps the first item on screen at the same row when items
are inserted or removed before it (and keeps following the end when it was at the end). Or a smaller API
such as `insert_front(k)`/`remove_front(k)` on `VirtualListRef` that shifts cache and offset; pick one, and
write the reason in Steps. Tests: a list scrolled to item 50 of 100, 20 items put in front, item 50 (now
70) stays on the same row and keeps its node; its measured height is kept; at the end with follow end, a
prepend leaves it at the end and an append follows. The existing virtual list and grid tests pass. The
workspace lint and tests from `CLAUDE.md` pass.

## Steps

## Findings
