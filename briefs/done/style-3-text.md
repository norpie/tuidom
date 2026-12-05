# Brief: text levels and key hints in the native style

Role: worker. Branch: `worktree-<name>` from `main`. Files it may touch: `tuidom-components/src/**` (key_help,
status_bar, command_palette, and any component that draws hints, separators, headings or shortcuts, with their
tests), `docs/components.md`, `docs/GLOSSARY.md`, `docs/FEATURES.md`, this brief. Not the examples (stage 5).

## The symptom

Stage 3 of `plans/style.md`; read it first, and the findings of `briefs/done/style-1-palette.md` and
`briefs/done/style-2-bar.md` for the palette and shape as they now are. The palette has three text levels:
`--foreground`, `--muted-foreground`, `--faint-foreground`.

What opencode does (from the user's screenshots, described in words):
- Footer hints read `shift+tab agents   ctrl+p commands`: the key in bright foreground (slightly bold), the
  action in muted gray, two spaces between pairs, right-aligned in the footer; a muted `~` (the path) at the
  far left.
- A status line under the prompt: `Build · Big Pickle OpenCode` — the agent name in the purple accent, `·`
  separators in a faint gray, the model in foreground, the provider in muted.
- The command palette: a flat popover with padding about 2 columns and 1 row; a search input as the first row
  with a placeholder in muted and `esc` right-aligned in muted on the same row; a blank row; then groups, each
  a heading in bold foreground (`Suggested`, `Prompt`, `Session`) followed by its items, a blank row between
  groups. Each item has its label on the left in foreground and its shortcut right-aligned in muted
  (`ctrl+x l`). The selected row uses stage 2's bar and fill.
- Sidebar headings (`Context`) in bold foreground with values under them in muted.

At the end:
- `KeyHelp` and `StatusBar` (and any component drawing key hints) draw keys in foreground and actions in muted,
  as the native default; separators, where drawn, in faint.
- `CommandPalette` supports grouped commands with headings and a right-aligned shortcut per command, and an
  `esc` hint at the right of its search row, if it doesn't already; check what it has before building. Keep
  the API change small and in the style of the other components.
- Docs and glossary match.

## The evidence

- `tuidom-components/src/key_help/`, `status_bar/`, `command_palette/`, `theme/palette.rs`.
- `briefs/style-dataverse.md`: dataverse's key hints and palette (section 4 and 6).

## What a good answer looks like

Lint and workspace tests pass (`CLAUDE.md`). Tests read colors and positions from rendered cells: key vs
action colors in a hint, a group heading and its items, a shortcut ending at the palette's right padding.
Never run the TUI or the examples; the user looks by eye.

## Steps

What exists (checked 12-05): `KeyHint` and `KeyHelp` draw keys in bold `--primary`; `StatusBar` points
`--foreground` at `--muted-foreground` for its subtree; the command palette already draws `MenuItem::hint`
right-aligned in `--muted-foreground` (bright `--accent-foreground` on the highlighted row), a `--border` line
under its input, and has no groups or `esc` hint. Breadcrumbs draw ` › ` in `--muted-foreground`.

1. **Key hints.** `status_bar/mod.rs`, `key_help/mod.rs`, `breadcrumbs/mod.rs`, their `tests.rs`.
   `KeyHint`: key bold `--foreground`, label `--muted-foreground`. `StatusBar` drops its `--foreground` remap
   (lead asked; default taken meanwhile), fill unchanged. `KeyHelp`: keys bold `--foreground`, descriptions
   muted as now. Breadcrumb separators `--faint-foreground`. Doc comments updated. Check: tests reading the
   rendered fg of a hint's key and label cells against `shown(theme, ..)`, in the bar and in key help; plain
   text in the bar bright; a breadcrumb separator faint. Components tests pass.
2. **Headings in popup lists.** `menu/mod.rs` (`MenuItem.heading`, builder `.heading(..)`, `rows`),
   `popup_list/mod.rs` (`PopupRow.heading`; `ListBody` draws a blank line then the heading in bold
   `--popover-foreground` above the row, the blank line left out for the first line; `line_count`/`line_of`
   count them), `filtered_list/mod.rs` (headings shown only while the query is empty, as separators),
   `suggestions/tests.rs` literal if it breaks, tests in `popup_list/tests.rs` or `menu/tests.rs`. A heading
   is not an entry and shifts no index. Check: a menu with two headed groups renders heading rows at the
   rows' text column, bold, with a blank row between groups; scrolling with `max_rows` keeps the highlighted
   row in view when headings take lines; filtering hides headings.
3. **Palette search row and groups.** `filtered_list/mod.rs` (a `hint: String` prop drawn right-aligned in
   `--muted-foreground` on the input row; unframed lists put a blank row under the input in place of the
   line), `popup_list/mod.rs` (`detail_text`: a muted detail stays muted on the highlighted row under
   `RowHighlight::Bar`), `command_palette/mod.rs` (passes `hint: "esc"`; doc: groups via `MenuItem::heading`),
   `command_palette/tests.rs`. Check: from rendered cells, in a palette with grouped commands: `esc` muted and
   ending in the same column as the shortcuts; that column is the panel's right edge minus its padding and the
   row padding; heading bold foreground above its items; blank rows between groups and under the input; the
   highlighted row's shortcut muted. Existing palette tests updated for the blank row.
4. **Docs.** `docs/components.md` (key hints, status bar text level, headings, palette), `docs/GLOSSARY.md`
   (only if a new term appears), `docs/FEATURES.md`. Check: lint and the workspace tests.

Built by a `coder` (steps 1 to 3 write code; three steps go to a coder). Step 4 is mine.

## Findings

- 12-05: lead agreed to drop `StatusBar`'s `--foreground` remap: plain text in the bar is bright, apps mute
  secondary items themselves; the `--muted` fill stays. opencode's footer has no fill: it sits on the base
  background. A fill-less bar is already one line for an app: `style` is merged over the bar's own, so
  `background: Color::var("--background")` (or a transparent color) in it replaces the fill; a `Shape` or prop
  switch would be a small addition if the guide (stage 4) wants it as the default.

### Step 1 (7bea176, coder; reviewed)

- `KeyHint` key bold `--foreground`, label `--muted-foreground` (it had no style before); `StatusBar` remap gone;
  `KeyHelp` keys bold `--foreground`; breadcrumb separators `--faint-foreground`. Status bar tests that read
  resolved styles replaced by rendered-cell ones; new key help and breadcrumb separator tests. Components:
  450 + 9 passed. Two doc lines in `status_bar/mod.rs` run past 100 columns; rewrapped in step 2.

### Step 2 (721a8a0, coder; reviewed)

- `MenuItem.heading` and `.heading(..)`, `PopupRow.heading`; `ListBody` draws a blank line (left out on the
  first row and after a separator line) and the heading in bold `--popover-foreground` on a `row_style` row.
  Menus, the menu bar, context menus, select and suggestions get headings too, since they all draw through
  `ListBody`. `line_count`/`line_of` go through `lines_above`. `FilteredList` and `Suggestions` drop headings
  while filtering. The blank line needed `flex_shrink(0.0)`, or a capped list squeezed it to nothing.
  4 new tests; components 454 + 9 passed.

### Step 3 (816c957, coder; reviewed)

- `FilteredList.hint` drawn muted after the input strip on the row-styled input row; `framed: false` puts a
  blank row under the input in place of the line. `detail_text` keeps a muted detail muted on the
  highlighted row under `RowHighlight::Bar` (menus and popups too), recolored under `Fill` as before.
  `CommandPalette` passes `hint: "esc"`; its fixed height `VISIBLE_ROWS + 2` already held input, blank row and
  ten rows. Measured: panel x 8, width 64 on an 80-column screen; panel padding 2, row padding 1; `esc` and
  `Ctrl+O` both end at column 68 = 71 - 2 - 1. 4 new tests; components 458 + 9 passed.
- Found: when the list overflows its cap, the scroll box's scrollbar column moves the shortcuts one column
  left of `esc`. A palette with headings passes ten lines quickly, so this is the usual case. Fixed in step 3b.

3b. **Hint column under a scrolling list.** `popup_list/mod.rs` (`ListBody` pads the header's right side one
   column while the rows overflow, matching the scroll box), `command_palette/tests.rs`. Check: a palette with
   more than ten lines has `esc` and the shortcuts ending in the same column. Coder.

### Step 3b (76fbb06, coder; reviewed)

- `ListBody` wraps its header in a column box padded one column right while the rows overflow. New test: a
  14-command palette has `esc` and `Ctrl+0` ending together; I checked it fails with `popup_list/mod.rs` from
  before the fix and passes after.

### Step 4 (f2a6001, mine)

- `docs/components.md`: StatusBar no longer remaps `--foreground`; KeyHint levels, faint `·` and the fill
  being a `style` away from opencode's fill-less footer; KeyHelp key colors; breadcrumbs' faint `›`; headings
  on `MenuItem` for every list drawn from them; the palette's `esc`, blank row, muted shortcuts and groups,
  with the example grouped. `docs/FEATURES.md`: headings, KeyHint levels, the palette's groups. No new
  glossary term (a heading is a `MenuItem` field, not a concept).

Branch check: lint clean; workspace 1780 passed, 0 failed, 14 ignored.

### Open

- For the user's eye: the bold heading level, `esc` at the search row's end, and the shortcut staying muted on
  the highlighted row.
- Not covered by a test: headings in a compact-density popup, and in menus/context menus (they share
  `ListBody`, tested through popup_list and the palette).
- The status bar keeps its `--muted` fill; whether the native default should be fill-less is stage 4's call.
