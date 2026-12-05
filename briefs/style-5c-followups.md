# Brief: follow-ups from the remade examples

Role: worker. Branch: `worktree-<name>` from `main`. Files it may touch: `tuidom-components/src/**` (text
input, text area, modal, fact line, segmented control, with tests), `tuidom-components/examples/showcase.rs`
and `tracker.rs` (only to use the new submit and fact parts where they hand-built them), `docs/look-and-feel.md`,
`docs/components.md`, `docs/GLOSSARY.md`, `docs/FEATURES.md`, this brief. The engine (`tuidom/`) only if a
submit needs it; message the lead (`main`) first.

## The symptom

Stage 5c of `plans/style.md`. Read the Findings of `briefs/done/style-5b-tracker.md` and
`briefs/done/style-5b-showcase.md`: both remakes hit the same gaps and each recorded where the guide
(`docs/look-and-feel.md`) didn't say what to do and what it chose.

At the end:
1. **Submit.** A `TextInput` submits on Enter and a `TextArea` can be told to submit on plain Enter while a
   modified Enter breaks a line (opencode's prompt). Note: the engine inserts `\n` for Enter whatever the
   modifiers, and the showcase prompt now does this through a wrapping box's `on_key_press` with
   `prevent_default`. A form in a `Modal` can submit from Enter in any of its fields, so the guide's `enter
   save` hint is true. Shape the API like the other components' callbacks. The showcase prompt and the
   tracker's new-task modal use it, and the tracker's hint becomes `enter create` (or what fits).
2. **Facts in parts.** A `Fact` can hold parts with their own tones, so a path `Engineering › Engine` draws its
   `›` faint. The tracker's summary uses it.
3. **The segmented control** clips its labels when shrunk (showcase findings); it should keep its width
   (`flex_shrink(0.0)` or what fits), with a test.
4. **The guide corrected** wherever the remakes found it silent: footer's left side, modal button order,
   empty-state hint wording, sidebar heading alignment, sidebar side, how a prompt sends, rows of groups on
   narrow screens, and any other item the two briefs list. Use what the examples chose unless it conflicts
   with the rest of the guide; record any change of mind.
5. **The prompt's edge, from opencode (user, 21:59, through the lead).** Measured from the screenshots
   (21 px rows): the prompt's fill has a full blank row on top, then the text row, a blank row, the status
   row, then a bottom row that is fill on its top half and base below (`▀` in the fill color over the base).
   The bar runs the full height including that half row, so its last cell is a top-half line (`╹` under
   `┃`). opencode's bar is a centered `┃` (2 px of a 9 px cell) in its own column on the base, the fill
   starting in the next column and the text two columns into the fill; ours is `▎` drawn on the fill. The
   user's message in the transcript has the same bar and full rows top and bottom (no half row). Make the
   prompt (a `TextArea` under `FocusMark::Bar`, as the prompt uses it) match: a half-block bottom edge
   through the engine's half-block edge if it composes with the left border, the bar ending in `╹`. **User
   decision (22:10, plan decision 11): the bar moves to `┃` everywhere** (focused fields and buttons, selected
   rows, tabs, `accent_bar()` boxes), in its own column on what is behind the box rather than on its fill,
   ending in `╹` where a half-block bottom edge sits. For a selected row in a popup the bar column's background
   is whatever the row sits on. If half-block edges and the left-border bar don't compose in the engine,
   message the lead before changing the engine.

## What a good answer looks like

Lint and workspace tests pass (`CLAUDE.md`), the examples' tests included. Tests read rendered cells or
callback calls: Enter submits a text input, plain Enter submits a submitting text area and alt+Enter breaks a
line, Enter in a modal's field submits the form, a faint part in a fact, a shrunk segmented control keeping
its labels. Never run the TUI or the examples.

## Steps

Design, settled before the steps (no engine change: the engine inserts `\n` only for a multiline input's
Enter, `tuidom/src/document/input.rs:724`, and a listener's `prevent_default` skips it):

- **Callbacks** are `on_submit: Callback<()>`, `#[prop(default)]`, as `Button`'s `on_press`.
- **The form** is a crate-private context, `FormSubmit(Callback<()>)`, that `Modal` provides around its
  children with its own `on_submit` prop (default no-op). A text field that submits calls its own
  `on_submit`, then the enclosing form's if there is one. The context is explicit on purpose: a key handler
  on the modal would see Enter from buttons, selects and lists, several of which don't stop it.
- **Which Enter submits**: plain Enter (no modifiers). The field's listener on its `input` node calls
  `prevent_default` and `stop_propagation`, then submits. A `TextInput` always does; a `TextArea` only with
  `submit_on_enter: true`, and then any modified Enter (alt+enter, shift+enter where the terminal reports it)
  still breaks a line through the engine's default. A `TextArea` without it never submits the form.
- `NumberInput` builds on the same `text_field` and handles Enter on its wrapper; it keeps that (it passes
  "no submit"), so its Enter commits and does not submit a form. Noted as open, not built.

1. **Submit.** `text_input/mod.rs` (`TextField` gets a `submit: Option<Callback<()>>`-like field: `None` for
   `NumberInput`; the `input` gets the `on_key_press` above; `TextInput` gets `on_submit`), `text_area/mod.rs`
   (`submit_on_enter: bool`, `on_submit`), `modal/mod.rs` (`on_submit` on `Modal`, through `Overlay`, the
   `FormSubmit` context provided where the children are built), `drawer/mod.rs` and `number_input/mod.rs`
   only for the new struct fields, doc comments on each prop. Tests (`text_input/tests.rs`,
   `text_area/tests.rs`, `modal/tests.rs`): Enter in a `TextInput` calls `on_submit`; plain Enter in a
   submitting `TextArea` calls it and leaves the value unchanged, alt+Enter breaks a line and doesn't; a
   plain `TextArea` still breaks a line and doesn't submit; Enter in a `TextInput` in a `Modal` calls the
   modal's `on_submit`; Enter on a `Button` in that modal presses only the button. Check: lint, and
   `cargo test -p tuidom-components`.
2. **Facts in parts.** `fact_line/mod.rs` and `tests.rs`: `Fact` keeps `text` and `tone` and gets
   `pub parts: Vec<(String, LabelTone)>` drawn after `text`, each in its own tone, added with
   `Fact::part(text, tone)`; a fact whose text and parts are all empty is left out. Test: a fact
   `Engineering` + faint ` › ` + `Engine` draws `›` in `--faint-foreground` and the names in the fact's tone.
   Check: lint, the fact line tests.
3. **Segmented control keeps its width.** `segmented_control/mod.rs` and `tests.rs`: the bar gets
   `flex_shrink(0.0)` before `style` is merged (so a caller can override). Test first, failing before the
   change: the control in a row narrower than its content beside a sibling that wants more room (the showcase
   case: a wrapped row of groups), every label read whole from the screen. If `flex_shrink` alone doesn't
   keep it (a column parent stretches it instead), say so in Findings before choosing another fix. Check:
   lint, the segmented control tests.
4. **Examples use them.** `examples/showcase.rs`: the prompt's wrapping `on_key_press` box goes, the
   `TextArea` takes `submit_on_enter: true, on_submit: send`; its three tests still pass.
   `examples/tracker.rs`: the new-task `Modal` takes `on_submit` creating the task (only when the title is
   valid, as the Create button), hints `enter create  tab next  esc cancel`; `name_of` or `summary` builds
   the path as a `Fact` in parts with a faint `›`. New tracker test: typing a title and pressing Enter in the
   modal creates the task and closes it. Check: lint, `cargo test --workspace`.
5. **Engine: `background_clip`** (lead's go, 22:14). `tuidom/src/style/` (the property on `Style` and
   `ResolvedStyle`, `BackgroundClip::{BorderBox, PaddingBox}`, default `BorderBox`; not inherited; `style!`
   sugar `background_clip: padding_box` if the macro's sugar is by type, `tuidom-macros/` only if it must),
   `tuidom/src/node.rs` (a rect without the border, next to `without_half_block_edges`),
   `tuidom/src/render/paint.rs` (under `PaddingBox` the fill and the half-block edges cover the padding box
   only, so border cells keep what is painted under them). Engine tests in `render/paint.rs`'s tests: a node
   with a fill, a left border and `PaddingBox` leaves the border cell's background as the parent's; a
   half-block bottom edge under `PaddingBox` puts no `▀` in the border column. Commit
   `feat(engine): ...`. Check: lint, `cargo test -p tuidom`.
6. **Engine: a half-block edge as a side for border corners.** `tuidom/src/render/grid.rs`
   (`write_border_cell` takes the half-block sides too; a border side meeting a half-block edge draws that
   corner's glyph, as when both sides are drawn) and its caller in `paint.rs`. Engine test: a left-only
   border with a half-block bottom edge draws the charset's `bottom_left` in its last row and `left` above.
   Commit `feat(engine): ...`. Then `docs/styling.md` (background clip, and the corner rule under half-block
   edges), `docs/GLOSSARY.md` (Background Clip), `docs/FEATURES.md`. Check: lint, `cargo test --workspace`.
7. **The bar as decision 11.** `tuidom-components/src/theme/shape.rs` (`BAR`: `┃` everywhere but
   `bottom_left: '╹'`; `bar_edge` sets `background_clip: PaddingBox` when it draws the bar, so the bar sits on
   what is behind; `accent_bar()` docs say to set it too), every `bar_edge` user (`field.rs`, `button`,
   `tabs`, `list`, `table`, `popup_list`) checked so the column they reserve is unfilled whether or not the
   bar shows (the column is the same either way, no shift on focus): `bar_edge(.., None)` adds a cell of
   padding today, which `PaddingBox` would fill, so it becomes a left-only border of blank cells under the
   same clip instead. Text fields put their text two columns
   into the fill after the bar column (opencode's measure); rows and buttons keep their insets. A `TextArea`
   at comfortable density on a flat field ends in a half row: its bottom padding row becomes a half-block
   bottom edge (`▀`), so the bar ends in `╹`. Tests updated where they assert `▎`, and new ones: a focused
   text area's bar column reads `┃`…`╹` with the parent's background, its last row `▀`; a selected list row's
   bar cell has the list's background, not `--accent`. Examples: the showcase's user message adds
   `background_clip: padding_box` beside `accent_bar()`. Check: lint, `cargo test --workspace`.
8. **Guide.** `docs/look-and-feel.md`, `docs/components.md`, `docs/FEATURES.md` (and `docs/GLOSSARY.md` if a
   term is added): submit in the prompt and modal sketches; facts in parts; and every place the two 5b briefs
   found silent: footer's left side, modal button order, empty-state hint wording, sidebar heading alignment,
   sidebar side, how a prompt sends, rows of groups on narrow screens, title at the sidebar's top, fact lines
   for joined strings. Check: every item in both briefs' Findings is answered or recorded as a change of mind. Also the bar's new glyph and placement
   (`▎` mentions in the guides and glossary), `background_clip` with `accent_bar()`, and the prompt's half row.

Steps 1 to 7 write code, so they go to one `coder`, resumed per step; step 8 is prose and stays with me
(drafted early in my worktree).

## Findings

- 21:58 Steps written (b637a41). Step 1 to a coder. Step 5's docs drafted in my worktree ahead of the code,
  against the API in the Steps; committed once steps 1 to 4 land and the names are checked against them.
- 22:05 Step 1 landed on my branch (c34623e): `TextInput` `on_submit`, `TextArea` `submit_on_enter` and
  `on_submit`, `Modal` `on_submit` through a private `Form` component providing `FormSubmit`. Callback props
  arrive as plain `Callback` (Clone, not Copy), so `Submit` and `FormSubmit` hold `Signal<Callback<()>>`.
  `cargo test -p tuidom-components`: 478 lib, showcase 3, tracker 10, 0 failed. Reviewed the diff.
- 22:12 Step 2 landed (63f5430): `Fact::part(text, tone)`, `pub parts`. 479 lib tests pass.
- 22:14 Lead's go for engine option (B): `background_clip` and the half-block corner rule (steps 5, 6).
  Option (A), every bar user split into a border node and a fill node, was the alternative: seven components
  restructured and `accent_bar()` no longer usable as a plain `Border`.
- 22:20 Step 3 as specified didn't hold (coder): `flex_shrink(0.0)` on the bar changes nothing in a column
  parent, which stretches it across its cross axis. Reproduced only with a column group that has
  `min_width(0)` in a 20-wide wrapping row (bar 20 against content 24); with the group's automatic minimum
  width the control already kept its width, which is why the showcase's `flex_shrink: 0` on `Group` fixed it.
  Changed to `align_self(FlexStart)` plus `flex_shrink(0.0)`: the bar takes its content width in a column and
  doesn't shrink in a row. Side effect: in a column it no longer stretches its `--muted` fill to the column's
  width.
- 22:35 Step 3 landed (0ea370b): `align_self(FlexStart)` and `flex_shrink(0.0)` on the bar; the column test
  failed before (20 against 24). No row case fails without it (the engine's automatic minimum width already
  holds a row item), so `flex_shrink` has no test of its own. No test moved.
- 22:45 Step 4 landed (779f3ca): showcase prompt submits through `TextArea`; tracker modal `on_submit` (only
  with a title), hints `enter create  tab next  esc cancel`, `path_fact` with a faint `›`. New tracker test
  reads the summary's count: the "Created" toast doesn't show in it because toasts animate in and the harness
  clock isn't advanced, and the new row is below the visible rows. Workspace: tuidom 929, charts 70,
  components 480, showcase 3, tracker 11, 0 failed. Step 5 (engine) to the coder.
- 22:58 Step 5 landed (918518c): `BackgroundClip::{BorderBox, PaddingBox}`, `LayoutRect::background_box`, fill
  and half-block edges inside it; the frame-clear hoist is refused for a `PaddingBox` node with a border (its
  fill no longer covers the grid). `cargo test -p tuidom`: 931, 0 failed. Guide corrections committed
  (0d6969f) ahead of the bar steps.
- 23:20 Step 6 landed (b9f60c3, docs 18fe937): a border side meeting a half-block edge draws the corner glyph.
  Workspace 0 failed (tuidom 932).
- 23:40 Step 7 landed (34041bb): `BAR` `┃` with `bottom_left: '╹'`; `bar_edge` always a left-only border under
  `PaddingBox`, blank charset when unmarked (no padding cell any more); flat comfortable fields padded two
  columns each side; a flat comfortable `TextArea` gets a bottom padding row drawn as a half-block edge, so its
  bar ends in `╹`. Popup rows show `--popover` in the bar column; unmarked bar cells show the parent's
  background. Moved tests: `▎`→`┃` in nine files, six bar-cell background asserts, one text input inset, nine
  text area tests (half row, two-column inset). Workspace 0 failed.
- 23:45 Open in step 7: opencode's full blank row on top. Fields had no vertical padding
  (`EdgeInsets::symmetric` is horizontal, vertical), so the coder added `padding.top = 1` too, and the area
  strip grew to top+bottom padding: rows 1, padding (1,1) gives a strip of 2 and a frame of 4; (3,1) and (1,3)
  give 4 and 8; either alone gives 1 and 2. Being probed in a plain-box `tuidom` layout test, no engine change.
- 23:58 Probe (coder, plain boxes in `tuidom`, not committed): the extra height is a layout fault, not the
  component's styles. Smallest case: root column, `compute_layout(12, 10)`; a column box with only
  `padding(EdgeInsets::new(pt, 2, pb, 2))`; inside it a box with `min_height(1)` (or `height(1)`) and
  `flex_grow(1.0)`. Heights (frame, child) by (pt, pb): (0,0) 1,1; (0,1) 2,1; (1,0) 2,1; (1,1) 4,2; (2,2)
  8,4. The child gets `pt + pb` extra whenever both are non-zero, and the frame and ancestors inherit it.
  Removing the child's `flex_grow` fixes it (frame 3); border, `PaddingBox`, half-block edge, gap, the
  frame's own `flex_grow` and the field column parent make no difference. Not yet known whether it is taffy
  0.11's or tuidom's layout code (`tuidom/src/document/layout.rs`). Sent to the lead: engine fix, a component
  workaround (no `flex_grow` on the strip of a padded area, losing "stretched shows more rows" there), or the
  top row left out for now.
- 00:10 User's call (through the lead): the top row is left out and the rest lands. The fault is written up
  as an investigator's brief, `briefs/layout-padding-grow.md`; the prompt's top row (`padding.top = 1` under
  `half_row` in `field.rs`) waits on it. The coder's uncommitted attempt is discarded with its worktree.
- 00:20 Final check on my branch: lint clean; workspace 1810 passed, 0 failed, 14 ignored. Coder's worktree
  and branch removed.
