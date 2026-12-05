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
