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

Design (16:47): a callback, `on_reach_end: Callback<()>`, with `end_within: usize` rows (default 0: the
last row in view), on both. A visible range as a signal would change on every scroll and leave each app to
write the edge trigger itself (fire once, re-arm on leaving or on a new count); the callback holds that
rule once. Fired when the rows below the view are at most `end_within`, measured from the scroll container's
offset and scrollport height against `count * row height`. Fires once per approach: it re-arms when the view
leaves that range or `count` changes. Checked on the container's `on_scroll` (wheel, Page keys,
`scroll_into_view` alike), its `on_size_change` (first layout, resize), and an effect on `count` and the
threshold. A list shorter than its view fires once laid out; an empty one never.

1. Shared watcher in `tuidom-components/src/list/reach_end.rs` (new), wired into `List` (`list/mod.rs`) as
   the two props; tests in `list/tests.rs`: wheel into range fires once, more wheeling there doesn't, a grown
   `count` scrolled to its end fires again, selecting the last row with End fires, a short list fires once
   laid out. Check: those tests and the crate's tests pass.
2. The same two props on `Table` (`table/mod.rs`) with the same tests in `table/tests.rs`. Check: the
   workspace lint and tests from `CLAUDE.md`.
3. "Docs to add" in Findings for `docs/components.md`, `docs/FEATURES.md`, `docs/code.md`. Check: written.

Who builds: me. Two steps write code, under the three that go to a coder.

## Findings

- 16:52 Step 1 done (4e11ef0): `list/reach_end.rs` holds `watch_reach_end`, used by both. It registers
  `on_scroll` and `on_size_change` on the virtual list's (or grid's) scroll container from `on_mount`, removed
  on cleanup, and an effect over `count`, the row height and `end_within`. "Near" is measured in cells: the
  content below the view, `count * stride - (offset + scrollport height)`, at most `end_within * stride`.
  The armed state is the count it last fired at, so a changed count re-arms it, as does leaving the range.
  The callback runs `untracked`, so signals it reads don't subscribe the effect. Five list tests.
- 16:54 Step 2 done (9c6b6bb): `Table` takes the same two props, stride 1, on `grid.node()`. Four table
  tests, one scrolling the body from code with `scroll_to` (the path engine scroll keys take too).
- Lint and `cargo test --workspace`: all pass, no failures, 14 ignored.
- Not covered: a callback fired from the count effect runs inside the effect flush, not a caught listener;
  a panic there is the reactive runtime's to handle, as for any effect. A count that changes without
  growing while the view stays near the end fires again (the rule is "count changed", not "grew"), which is
  what an app topping up a short page wants; an app that shrinks the list at the end gets one more call.

### Docs to add

`docs/components.md`, "Data", after the paragraph on `cell_spans`:

> A list or table fetched a page at a time can ask for the next page when the view nears the end.
> `on_reach_end` is called when the view comes within `end_within` rows of the last, none unless
> given, however it got there: the wheel, Page keys, the selection, or a scroll from code. It is
> called once per approach, and again only after the view has moved out of that range or `count`
> has changed, so a page that arrives and still leaves the end in view asks for the next one, and a
> server with no more rows is asked once. A list shorter than its view calls it once laid out; an
> empty one never does. It is a callback rather than the visible range as a signal: a range would
> change on every scroll and leave each app to write the fire-once rule itself.

`docs/FEATURES.md`, under "Data: `List`, `Tree` and `Table`, virtualized":

> - [x] `on_reach_end` on a `List` or `Table`, called once as the view comes within `end_within` rows of the end, by wheel, keys or selection

`docs/GLOSSARY.md`: none; `on_reach_end` is a prop, not a new term. `docs/code.md` maps no component
modules, so nothing there.
