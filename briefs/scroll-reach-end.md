# Brief: `Table` and `List` say when their view reaches the end

Role: worker. Branch: `worktree-scroll-reach-end` from `main`. Files it may touch: `tuidom-components/src/table/`, `tuidom-components/src/list/`, `tuidom-components/src/lib.rs` (exports).

Shared files: `docs/components.md`, `docs/GLOSSARY.md`, `docs/FEATURES.md` and `docs/code.md` are the lead's
while several workers run. Don't edit them; write the text you'd add or change into Findings under
"Docs to add", and the lead puts it in on landing. A `pub use` line in `tuidom-components/src/lib.rs` is
fine; the lead resolves those at rebase.

## The symptom

From `.plans/ISSUES.md`, "`Table` and `List` don't say when the view reaches the end" (found in `claude-tui`, `~/repos/claude`). Read that entry in full.

Milestone `scroll`, stage 3 (`plans/scroll.md`). A log paged from a server wants the next page when the user scrolls near the end, by the wheel or Page keys alone, without moving the selection. The scroll node and `on_scroll` are private. Add an `on_reach_end` callback (with a threshold in rows, or the visible range as a signal; pick and say why) on both. It should fire once per approach to the end, not on every scroll event while there, and again after `count` grows and the end is reached again.

## The evidence

See the issue entry, and the component's sources and tests under the paths above.

## What was ruled out, and how

Nothing yet.

## What a good answer looks like

Tests for both components: wheeling to within the threshold of the end fires once; further scrolling there does not fire again; growing `count` and scrolling to the new end fires again; moving the selection to the last row fires it too. The workspace lint and tests from `CLAUDE.md` pass.

## Steps

## Findings
