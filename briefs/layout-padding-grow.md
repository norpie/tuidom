# Brief: a growing child of a column padded top and bottom gets the padding added to its height

Role: investigator. Branch: `worktree-<name>` from `main` (after `style` 5c lands). Files it may touch:
`tuidom/src/document/layout.rs` and the layout code it calls, their tests; anything else asked of the lead
first.

## The symptom

A column box with vertical padding on both sides, holding a child with `flex_grow(1.0)`, comes out taller
than its content: the child gets `pt + pb` extra rows, and the box and its ancestors grow with it. Found in
stage 5c of `style` (`briefs/style-5c-followups.md`, log 23:45 and 23:58) when a flat `TextArea`'s frame was
given a top padding row as well as its bottom one (opencode's prompt: a blank row on top, a half row at the
bottom). With `rows: 1` the text strip came out 2 rows and the frame 4.

Smallest case, plain boxes, `compute_layout(12, 10)`:

- the root, a column;
- `frame`: a column box with only `padding(EdgeInsets::new(pt, 2, pb, 2))`;
- `area`, inside it: `min_height(Length::Cells(1))` (a fixed `height(1)` does the same) and `flex_grow(1.0)`.

| padding (top, bottom) | frame height | area height |
| --- | --- | --- |
| (0, 0) | 1 | 1 |
| (0, 1) | 2 | 1 |
| (1, 0) | 2 | 1 |
| (1, 1) | 4 | 2 (should be 1) |
| (2, 2) | 8 | 4 (should be 1) |

## The evidence

- The probe was a throwaway test in `tuidom/src/document/tests.rs`, measured with `screen_rect`, not
  committed; rebuild it from the case above.
- In the component: `tuidom-components/src/field.rs` (`FieldLook::frame_of`, the `half_row` padding) and
  `tuidom-components/src/text_input/mod.rs` (`area()`: `flex_grow(1.0)` plus `min_height(rows)`). On the
  branch that landed 5c the frame has bottom padding only, which lays out right.
- taffy is 0.11.0 (`tuidom/Cargo.toml`). tuidom's own layout pass is `tuidom/src/document/layout.rs`.

## What was ruled out, and how

Each removed one at a time from the full text-area-like setup at padding (1, 1), frame height read each time:

- the left border, `background_clip: PaddingBox`, the bottom half-block edge, the frame's own `flex_grow`, the
  frame's `gap: 1 0`: still 4 each;
- the `field_column`-like parent: the frame directly under the root gives the same 4 and 2;
- the child's `min_height`: a fixed `height(1)` gives the same;
- the child's `flex_grow`: removing it gives 3, the right height. It is the only property that matters.
- One-sided padding is fine; both sides non-zero is what triggers it.

Not yet looked at: taffy's source or `layout.rs`, so whether the fault is taffy's or tuidom's is open.

## What a good answer looks like

The cause, placed: in taffy 0.11 (with the taffy code path and, if taffy's, whether a newer release fixes it
or how tuidom avoids it) or in `layout.rs`. A fix, with an engine test built on the smallest case above
asserting frame 3 and area 1 at padding (1, 1), and the workspace tests passing. Then the prompt's top row
(`padding.top = 1` under `half_row` in `field.rs`) can go in, which is the open item of `style` 5c.

## Findings

**22:21, the cause is taffy's, fixed upstream in 0.13.0.**

- Reproduced in tuidom (throwaway probe in `tuidom/src/document/tests.rs`, the brief's case): the table
  above, exactly.
- Reproduced in plain taffy 0.11.0 (throwaway probe in `tuidom/src/layout/mod.rs` tests: a `TaffyTree` with
  taffy's default styles, root column, frame column with the padding, leaf with `min_size.height = 1` and
  `flex_grow = 1`, available 12x10). Same heights with taffy's defaults and with tuidom's
  (`to_taffy_style(&ResolvedStyle::default())`), with rounding on and off. So `layout.rs` and the style
  translation play no part.
- The pattern is `area = max(min_height, pt + pb)`, `frame = pt + pb + area`. One-sided padding breaks too
  once it is wider than the child: (0, 2) and (2, 0) give area 2, frame 4; (0, 3) gives area 3, frame 6;
  (1, 2) gives area 3, frame 6. The brief's "either alone is fine" held only because one cell of padding
  never exceeded the child's one row.
- The code: taffy 0.11.0 `src/compute/flexbox.rs`, `determine_container_main_size`, the
  `MinContent | MaxContent` branch (the frame is measured that way when the root works out its flex base
  size). An item's content contribution is computed, then floored with `.max(main_content_box_inset)`
  (lines 1088 and 1093 of the 0.11.0 source), which is the *container's* padding and border on the main axis,
  not the item's. So the growing child's contribution becomes `pt + pb`, the frame's max-content height adds
  the padding again, and the child then grows into the whole of it. Without `flex_grow` the child takes the
  `max <= min` shortcut above that branch (its flex base size caps its max), which never reaches the floor:
  that is why removing `flex_grow` cured it. Rows have the same floor with left and right padding.
- Upstream: DioxusLabs/taffy commit `cef75b6f7`, "Flexbox: don't floor item intrinsic contributions by
  container padding/border (#1018)", 2026-08-04, removes exactly those two `.max(main_content_box_inset)`
  calls and adds fixtures `flex_grow_padding_auto_size_{column,row}`. First released in 0.13.0
  (2026-08-08); 0.12.2 still has the floor (checked the source at each tag). Latest is 0.16.1
  (2026-11-30), which has the fix.
- A fix inside tuidom's own layout code would be a workaround for taffy's arithmetic: there is no style
  translation that avoids the floor without changing what the styles mean (for instance moving a column's
  vertical padding onto an extra wrapper or into margins changes painting and hit-testing). Not worth doing
  with the upstream fix available.

**22:23, what upgrading taffy costs (probes, not committed).** Both touch `tuidom/Cargo.toml` and
`Cargo.lock`, outside this brief's files, so they wait on the lead.

- **0.16.1** (latest). The API changed: the measure closure now takes a `LayoutInput` and returns a
  `LayoutOutput` (wrap the existing `measure_fn` in `taffy::compute_leaf_layout`), `min_size` and
  `max_size` are `LengthPercentageAuto`, and `align_items`, `align_content` and `justify_content` are no longer
  `Option`. About 20 lines in `tuidom/src/layout/mod.rs`; the probe's diff was saved to
  `/tmp/tuidom-a542-taffy16-port.diff`. With it the smallest case comes out right: (1, 1) frame 3, area 1;
  (2, 2) frame 5, area 1. The workspace tests (`/tmp/tuidom-a542-taffy16-tests.log`): 2 failures.
  - `tuidom` `document::tests::absolute_node_paints_and_hit_tests_outside_its_parent`: a text node absolute
    at (3, 2) in a 2x1 parent is no longer painted. 0.16 lays absolute children out in a new
    `compute/oof.rs`, which hands the measure a definite available width of the containing block minus the
    inset (2 - 3, floored at 0), and tuidom's `measure_natural` clips the text to a definite available
    width, so it measures 0 wide.
  - `tuidom-components` `text_input::tests::a_stretched_field_keeps_its_text_on_the_middle_row`: a text
    input in a plain box on a 12x5 screen loses its text (row 2 empty). Same cause as under 0.13.0, below.
- **0.13.0** (the first release with the fix). Same API as 0.11, so a version bump only. The workspace tests
  (`/tmp/tuidom-a542-taffy13-tests.log`): every `tuidom` test passes, 2 `tuidom-components` failures. Both
  pass again on 0.12.2 (`=0.12.2`, run 22:24), so both come from 0.12.2..0.13.0.
  - `text_input::tests::a_stretched_field_keeps_its_text_on_the_middle_row` passed on 0.11 by the bug
    itself. The single-line input is out of flow (`overlay()`, absolute), so nothing in flow gives the
    field a width in that test's auto-width row host; under 0.11 the strip's contribution was floored at
    the frame's left and right padding, 1 + 1 = 2, which happened to fit "hi". Checked on 0.12.2 with
    "hello": the field is 4 wide and shows " he". With the fix the field is 2 wide, its padding only,
    which is what `overlay()`'s doc comment asks for. The test, not the layout, needs changing: give the
    host a width, as the file's `harness` does.
  - `table::tests::scrolled_fully_right_under_the_bar_the_last_column_shows_whole`: scrolled fully right,
    the header row reads `"     │ Siz"`, one cell short of the body. Not diagnosed. It passes on 0.16.1, so
    upstream changed it again after 0.13.0. The header has only a bottom border, so #1007 (scroll range
    symmetric in border) is not an obvious fit.
- Under 0.16.1 the absolute-text failure is a decision for tuidom: `resolve_measured_axis` in
  `tuidom/src/layout/mod.rs` returns `natural.min(limit)` for a definite available width (pinned by the test
  `text_measurement_clips_to_definite_available_space`). 0.11 gave an absolute child the whole containing
  block as its available width; 0.16 gives it the containing block less its inset, as CSS does, so a text
  node placed past its parent's right edge measures 0 wide. A browser would still give it its min-content
  width.

**22:26, where this stops.** All probes are reverted; the branch is at 0.11.0 with only this brief changed.
The engine test the brief asks for fails on 0.11.0, so it goes in with the upgrade rather than before it.
Built on the smallest case: root column, `frame` column with `padding(EdgeInsets::new(1, 2, 1, 2))`, `area`
with `min_height(Length::Cells(1))` and `flex_grow(1.0)`, `compute_layout(12, 10)`; assert frame height 3
and area height 1 (and, from the probes, padding (0, 2) gives frame 3, area 1; (2, 2) gives frame 5,
area 1).

What I would do next, once the lead picks a version and allows `tuidom/Cargo.toml` and `Cargo.lock`
(and, for the text input test, `tuidom-components/src/text_input/tests.rs`):

1. 0.16.1, preferred: it is current and the table test passes on it. Port `tuidom/src/layout/mod.rs` (the
   saved diff), decide how text measures under a definite available width smaller than its content (the
   absolute-text test), fix the text input test's host width, add the engine test above.
2. 0.13.0: bump only, fix the text input test, add the engine test, and diagnose the table header first,
   since it is a regression on that version that a later one undoes.

**22:33, done on taffy 0.16.1.** The user's decisions (through the lead): take 0.16.1; text that does not
wrap keeps its natural width when offered less room and overflows, as CSS `nowrap` does, while wrapping text
still wraps to the room offered. With only the width rule, the absolute-text test still failed on 0.16.1:
the badge measured 1 wide but 0 tall, since 0.16 offers it the parent's height less its top inset (1 - 2,
floored at 0) and the measure cut height to that too. The lead agreed (decision 13) that text never cuts its
height to the room offered either: unwrapped text is as tall as its lines, wrapped text as tall as its rows.
Canvas and Image keep their rule.

Commits. The lint and the workspace tests were run at `ba9ea89` (which includes `bd67020`) and at `4c1c9b9`:

- `bd67020` test(components): give the stretched field's host a width. Passes on 0.11 and 0.16.1.
- `ba9ea89` fix(engine): stop text measurement cutting text to the room offered. On 0.11: the measure for
  Text and Frames (`measure_unwrapped`, `wrapped_text_size` in `tuidom/src/layout/mod.rs`), its unit tests
  through `measure_fn` (`text_offered_too_little_room_overflows_it`), the two column tests now expecting an
  unwrapped 19-cell line at its full width in a 10-cell column, and a paragraph in `docs/layout.md` under
  "Text that wraps".
- `4c1c9b9` fix(engine): upgrade taffy to 0.16.1 so padding no longer grows a flex child. The port (measure
  closure through `taffy::compute_leaf_layout`, `min_size`/`max_size` as `LengthPercentageAuto`, alignments
  no longer `Option`) and `a_padded_column_sized_by_a_growing_child_adds_only_its_padding` for (1, 1),
  (2, 2) and (0, 2). The lockfile drops `grid` and `arrayvec` and adds `rustc-hash` and `smallvec` under
  taffy.

Final run at `4c1c9b9`: `cargo fmt --all --check` and `cargo clippy --workspace --all-targets -D warnings`
clean; `cargo test --workspace` 1811 passed, 0 failed, 14 ignored (`/tmp/tuidom-a542-final-tests.log`).
The prompt's top padding row in `tuidom-components/src/field.rs` is left to the lead.
