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

3. **Offset zero holds nothing (the user's, 2026-12-08).** As browsers do: a list scrolled to the very top
   shows what is prepended there, and an app paging history in asks for the next page before the top.

## Stages

1. **Scroll anchoring in the engine** (done). A style flag (`scroll_anchor`) keeping the first child on
   screen at the same row across a relayout, reported by `on_scroll`. Brief `briefs/done/scroll-anchor.md`.
   - [x] anchoring with tests and docs
2. **A measured virtual list keyed by item** (done, `briefs/done/scroll-keyed-list.md`). Its top spacer is a child of the scroll node and
   must not be picked as the anchor. The cache follows items by key, and the
   first item on screen keeps its row when items are inserted or removed before it.
   - [x] keyed measured list
3. **`on_reach_end` on `Table` and `List`** (done, `briefs/done/scroll-reach-end.md`).
   - [x] reach-end callback on both

## Left open

Parked, none asked for yet: scrolling `VirtualListRef` to an item by key; keys for the virtual grid; the rare
stale-offset case after a prepend plus an equal removal below the top item (`briefs/done/scroll-keyed-list.md`).

## Log

- 2026-12-08 16:28 Planned from `.plans/ISSUES.md`; stage 1 briefed.
- 2026-12-08 17:25 Stage 1 landed (`scroll_anchor`, 478e897 rebased): the first in-flow direct child on
  screen is the anchor, picked against the old snapshot and the offset as it is now; offset zero holds
  nothing, follow end at its end and a pending `scroll_to` win, a hidden container isn't anchored on the
  pass that shows it. Vertical and direct children only. `briefs/done/scroll-anchor.md`.
- 2026-12-08 18:20 Stage 3 landed (4e11ef0, 9c6b6bb rebased): `on_reach_end` and `end_within` on `List` and
  `Table`, once per approach, re-armed when the view leaves the range or `count` changes (a shrink too).
- 2026-12-08 18:55 Stage 2 landed (`VirtualList::key`, b271414 and 3c8f5d1 rebased): keyed items keep node,
  measurement and row through insertions before the window; the list anchors itself and turns the
  engine's `scroll_anchor` off on its container (the lead spacer would be the anchor). Open: offset zero
  holds nothing, as the engine; asked as decision `anchor-at-zero`. Rare: a prepend plus an equal removal
  after the top item can leave the window on a stale offset until the next scroll. Not built: scrolling
  the ref to a key; keys for the virtual grid.
- 2026-12-08 19:00 The user kept offset zero holding nothing (decision 3). Exit met; milestone closed.
