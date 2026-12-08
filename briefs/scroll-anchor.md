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

The rules, decided before code:

- **The anchor** is picked at the start of each layout pass, against the previous snapshot and the
  offset as it stands now (so a `scroll_to` since the last layout is honoured): the first visible
  in-flow direct child of the container that had a rect last layout and whose bottom was below the
  offset. Its row relative to the viewport is kept: after the pass, the offset becomes
  `old offset + (new top - old top)`, both tops relative to the container, clamped to the new range.
  The move goes out as an `on_scroll`, like a re-clamp.
- **Offset zero anchors nothing**, as in browsers: content inserted at the top of a view at the top
  shows.
- **Follow end wins**: a follower at the end goes to the new end and is not anchored.
- **A pending scroll request wins**: a container with one is not anchored; the request applies.
- **A hidden container** (absent from the previous snapshot) is not anchored on the pass that shows it.
- **A removed anchor** cannot be picked: removed nodes leave the snapshot, so the pick falls to the
  next surviving child that was on screen. A child new in this pass has no old rect and is passed over.
- Vertical only, like follow end; direct children only.

1. Style flag `scroll_anchor` on `Style` (setter, inherit, unset, merge) and `ResolvedStyle`. Files:
   `tuidom/src/style/mod.rs`, `tuidom/src/style/resolution.rs`. Check: build and lint.
2. Anchoring in the layout pass, with tests (30 rows at row 10 with 5 inserted at the top; a row above
   growing by 3; follow end at the end wins; offset zero; removed anchor; pending request; on_scroll fires).
   Files: `tuidom/src/layout/mod.rs`, `tuidom/src/document/tests.rs`. Check: workspace lint and tests.
3. `docs/scrolling.md` section "Keeping place when content changes above"; "Docs to add" in Findings.
   Check: none (docs only).

`style!` needs one line in `tuidom-macros/src/style/props.rs` (outside the brief's files); asked the lead.

Built by me: two steps write code, the second mostly decided above.

## Findings
