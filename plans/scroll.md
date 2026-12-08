# Plan: `scroll`, keeping place in growing scroll views (2026-12-08)

PLAN.md's `scroll`: scroll views that keep what's on screen in place when content changes above it, a
measured virtual list that takes items inserted before its window, and collections that say when their view
reaches the end. From three `.plans/ISSUES.md` entries found in `claude-tui`'s transcript and git log.

## Where it starts

- A scroll offset is cells from the top; only `scroll_follow_end` keeps a place across a relayout, and only at
  the end (`tuidom/src/document/layout.rs`, `docs/scrolling.md` "Following the end").
- `virtual_list`/`virtual_list_measured` key items and the measurement cache by index, so a page put in
  front rebinds mounted items and the view jumps by the page's height.
- `Table` and `List` keep their scroll node and `on_scroll` private, so an app can't see the end come into view.
- A plain keyed `each` in a scroll container costs about 3 ms a wheel tick at 1 000 rows, 12 ms at 7 000,
  90 ms at 21 000 (release, headless 160x45, from the issue).

## Decisions

1. **Do all three as one milestone (the user's, 2026-12-08).**
2. **The exit (default until the user says otherwise).** The three issue entries' tests hold: 30 rows
   scrolled to row 10 with 5 inserted at the top keep the top row; a measured virtual list scrolled to item 50
   of 100 with 20 put in front keeps that item on the same row; `Table` and `List` report reaching the end on
   wheel and Page keys alone. Docs and glossary entries for each.

## Stages

1. **Scroll anchoring in the engine** (in progress). A style flag (`scroll_anchor`) keeping the first child on
   screen at the same row across a relayout, reported by `on_scroll`. Brief `briefs/scroll-anchor.md`.
   - [ ] anchoring with tests and docs
2. **A measured virtual list keyed by item** (waiting on stage 1). The cache follows items by key, and the
   first item on screen keeps its row when items are inserted or removed before it.
   - [ ] keyed measured list
3. **`on_reach_end` on `Table` and `List`** (waiting on `briefs/table-cells.md`, which holds `table/`).
   - [ ] reach-end callback on both

## Left open

## Log

- 2026-12-08 16:28 Planned from `.plans/ISSUES.md`; stage 1 briefed.
