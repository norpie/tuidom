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

Worker branch: `worktree-agent-aa85e6a62fed630bc` (the brief names `worktree-scroll-keyed-list`; same role).

Decisions, before any code:

- **A `key` on the list, not `insert_front`/`remove_front` on the ref.** `VirtualList::key(|i| ..)` makes
  the list find what moved itself, each time its count or the keys change, so the app only changes its
  data. With `insert_front(k)` the app would have to call it in the same step as the data change and the
  count effect, and a removal or insertion anywhere but the front would still rebind items. It works for
  both `virtual_list` and `virtual_list_measured` (a uniform list needs identity and the anchor too, just
  no cache). Cost: when the count or a key changes, the list reads every key once (O(n), typed `K`, no
  boxing); when the old keys are a prefix of the new ones (an append) nothing else is done. Lists without
  `key` keep index keys and do none of this.
- **The list anchors itself; the engine's `scroll_anchor` is forced off on its container.** The scroll
  container's only direct child is the content box, which is never displaced, and an insert before the
  window only grows the lead spacer, so layout cannot see what moved: only the list knows which item was
  at the top. The list forces `scroll_anchor(false)` as it forces `overflow_y`.
- **Same rules as the engine's anchor**: offset zero holds nothing (a view at the top shows what is
  inserted above it); a `scroll_follow_end` container at its end follows the end, not the anchor.
- **The offset past the old range.** A prepend moves the offset beyond the range the last layout
  measured, so `scroll_to` clamps it and leaves a scroll request for the next layout. Until that layout,
  the list windows at the offset it asked for (a `target` in the driver state), so the frame that applies
  the request already holds the right items. The target is dropped when the offset reaches it, when the
  container's `max_scroll_y` changes (a layout ran), or when the offset is neither the target nor what
  `scroll_to` clamped it to (someone else scrolled).

1. **Remap the cache by old index → new index** (`tuidom/src/virtualize/measure.rs`, `virtualizer.rs`).
   `MeasurementCache::remap(count, |old| Option<new>)` moves each measurement to its item's new index
   (dropping removed ones) and rebuilds the Fenwick tree; `Virtualizer::remap` passes it through (a uniform
   one only sets the count) and forgets the materialized range. Check: unit tests (prepend keeps a
   measurement at its new index and the offsets follow; a removal drops it), `cargo test -p tuidom virtualize`.
2. **The keyed list** (`tuidom-ui/src/view/mod.rs` virtual list parts, new `tuidom-ui/src/view/virtual_keys.rs`
   for the key tracking, `virtual_ref.rs` if it needs the target, new `virtual_list_tests.rs`).
   `VirtualList::key<K>(f)`, stored as a boxed key tracker holding the typed keys. The window signal
   carries `(index, ErasedKey)`; the measure pass maps DOM slots to indices through it. The count effect
   refreshes the keys: on a move it picks the anchor (first item on screen whose key survives, and the
   cells into it), remaps the virtualizer, computes the new offset, and scrolls (or, following the end,
   only windows at the predicted end). Check: tests — scrolled to item 50 of 100 with 20 put in front, item
   50 keeps its row and node, and its measured height; removal before the window; at the end with follow
   end, a prepend stays at the end and an append follows; offset zero holds nothing; an unkeyed list as
   before. Workspace lint and tests.
3. **Docs** (`docs/virtualization.md`, the virtual list section of `docs/reactive-ui.md`, the doc comments),
   and "Docs to add" in Findings for the shared files. Check: lint.

Built by me: two steps write code, and step 2 is most of it, with the design above to hold together.

## Findings

- **Step 1 done** (b271414): `MeasurementCache::remap(count, |old| Option<new>)` and `Virtualizer::remap`,
  which also forgets the materialized range. Unit tests in `measure.rs` and `virtualizer.rs`.
- **Step 2 done**: `VirtualList::key(|i| k)` (`tuidom-ui/src/view/mod.rs`, key tracking in
  `virtual_keys.rs`, tests in `virtual_list_tests.rs`). The window signal now carries `(index, ErasedKey)`
  and the driver keeps each DOM slot's index (`slots`), remapped with the cache, so the measure pass follows
  items. The count effect reads every key; `starts_with(old)` is the fast path for appends.
- **The scroll request needed a window target.** A prepend near the end asks for an offset past the old
  range; `scroll_to` clamps it, `on_scroll` fires with the clamped value, and windowing there mounts the
  wrong items for exactly the frame whose layout applies the request: blank in
  `items_put_in_front_near_the_end_hold_the_view_from_the_first_frame` with the target disabled (checked
  by turning the guard off: the frame drew nothing). `DriverState::target` holds the asked offset until it
  is reached, the container's `max_scroll_y` changes (a layout ran) or the offset is neither (someone else
  scrolled). Known gap: a layout that applies the request without changing `max_scroll_y` leaves the
  target until the next scroll; it needs the content's extent to come out exactly unchanged while the
  anchor moves past the old range, which a prepend can't do, only a prepend plus an equal removal after.
- **Checks that the tests test something**: with `key` turned into a no-op, 5 of the 9 fail; with
  `remap` dropping every measurement, the prepend test fails on its offset (206 against 202). In a
  `Harness`, a write from the test is queued until `pump`, so a one-frame check needs
  `h.runtime().pump()` before `render()`; without it the frame is the old one and the check is vacuous.
- **Offset zero holds nothing**, as in the engine. For a transcript paging in at the top this means the app
  must load the next page before the view reaches the top, or the view lands on the new page's first item.
  The other choice (hold at zero too) is one condition in `DriverState::renumber`; the lead or user may
  prefer it for this list, since a keyed list knows exactly which item was at the top.
- Not done: a key-addressed `scroll_into_view` on `VirtualListRef` (it still takes an index); the grid has
  no key.

### Docs to add

- `docs/GLOSSARY.md`, under Reactive UI after **Virtual List**: "**Item Key** — `VirtualList::key`, the
  identity a virtual list follows its items by instead of their index, so an insertion before the window
  keeps mounted items, their measured heights and the first item's row. See [large
  collections](reactive-ui.md#large-collections)."
- `docs/FEATURES.md`, by the virtual list entries: "- [x] Keyed virtual lists: items keep their node,
  measurement and row through insertions and removals before them (`VirtualList::key`)" and, under the
  engine's virtualization, "- [x] `MeasurementCache::remap` / `Virtualizer::remap`".
- `docs/code.md`: `tuidom-ui/src/view/virtual_keys.rs` — a virtual list's keys (`Indices`, or `Keys` from
  `VirtualList::key`) and how they moved; `virtual_list_tests.rs` — the keyed list's tests.
