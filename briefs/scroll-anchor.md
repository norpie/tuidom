# Brief: scroll anchoring, so content changing above the view doesn't move it

Role: worker. Branch: `worktree-scroll-anchor` from `main`. Files it may touch: `tuidom/src/**`,
`docs/scrolling.md`. Milestone `scroll`, stage 1 (`plans/scroll.md`).

Shared files: `docs/GLOSSARY.md`, `docs/FEATURES.md` and `docs/code.md` are the lead's while several
workers run. Don't edit them; write the text you'd add into Findings under "Docs to add".

## The symptom

From `.plans/ISSUES.md`, "A scroll container doesn't keep its place when content above the view changes".
Content inserted above the offset, or an item above it growing, moves what's on screen, since the offset is
cells from the top. Browsers keep the place (CSS `overflow-anchor`); tuidom keeps it only at the end
(`scroll_follow_end`).

## The evidence

- `scroll_follow_end` is the model to follow: `tuidom/src/document/layout.rs`, `tuidom/src/layout/mod.rs`,
  `tuidom/src/style/`, and `docs/scrolling.md` ("Following the end").
- `claude-tui` does this by hand now: notes the item at the top and how far into it, and after the change
  calls `scroll_to` with that item's new start plus the distance.

## What was ruled out, and how

Nothing yet.

## What a good answer looks like

A style flag, say `scroll_anchor: true`, that has the layout pass keep the first child on screen at the same
row across a relayout, with an `on_scroll` for the move. Decide and write down how it combines with follow
end (at the end, follow end should win), with a scroll request pending, and with a hidden container. The
anchor is a node identity, so a removed anchor needs a rule too. Tests: 30 rows scrolled to row 10, 5 rows
inserted at the top, the row that was at the top still is; a row above the view growing by 3 keeps the view;
at the end with follow end on, follow end still wins. `docs/scrolling.md` gets a section. The workspace lint
and tests from `CLAUDE.md` pass.

## Steps

## Findings
