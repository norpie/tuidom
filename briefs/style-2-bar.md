# Brief: the accent bar on focused fields and selected rows

Role: worker. Branch: `worktree-<name>` from `main`. Files it may touch: `tuidom-components/src/**` (theme,
field.rs, button, and the components below, with their tests), `tuidom/src/style/` only if the bar's glyph
needs a charset or border change in the engine (say so in Findings first, and keep it small),
`docs/components.md`, `docs/GLOSSARY.md`, `docs/FEATURES.md`, this brief. Not the examples (stage 5).

## The symptom

Stage 2 of `plans/style.md`; read it first, decision 2 above all, then the end of
`briefs/done/style-1-palette.md` ("What stage 2's accent bar will need from `Shape`"), which lists where focus
and row fills are chosen today.

What opencode does (from the user's screenshots, described in words):
- The prompt box is a flat fill one step lighter than the background with a thin purple vertical bar on its
  left edge, the full height of the box, about a quarter-cell wide (like `▎` or `┃`), with a cell of gap before
  the text.
- In the command palette (a flat popover with padding), the selected row has the same thin purple bar in the
  palette's left padding column and a slightly lighter fill across the whole row; text stays bright and doesn't
  move. Unselected rows have no bar and no fill.
- The user's message in the transcript has the same bar and fill as the prompt.

At the end:
- `Shape` can mark focus with the bar (a `FocusMark` variant, e.g. `Bar`) and mark selected collection rows
  with bar plus `--accent` fill (a separate shape setting, since selection is not focus). The native default
  uses both.
- Fields (text input, text area, select and combobox triggers, number input) and buttons draw the bar when
  focused under that mark; list, table, tree, menu, popup list (select/combobox/suggestions), filtered list and
  command palette rows draw it on the selected row.
- The bar's column is reserved when unmarked, so nothing shifts as the mark moves.
- Left over from stage 1, do these too: one row of vertical padding in flat panels and modals at comfortable
  density (dataverse pads pages and panels 1 row, 2 columns); the modal card on `--popover` rather than
  `--card` (it's 1.09:1 over the dimmed screen now); dark text (`--primary-foreground`'s kind) on the
  destructive button (2.5:1 now); `docs/FEATURES.md:662` still says the palettes are shadcn's.
- Docs (`components.md` theme section, glossary for any new term such as the bar or the new shape setting,
  FEATURES) match.

## The evidence

- `tuidom-components/src/theme/shape.rs`, `field.rs`, `button/mod.rs`, `list/mod.rs`, `popup_list/mod.rs`.
- `tuidom/src/style/` for `Border`, `BorderCharset`, `Sides`, and the half-block edge (`▌▐`), which might
  already draw a partial-cell bar without taking layout.

## What a good answer looks like

Lint and workspace tests pass (`CLAUDE.md`). Tests read the bar's glyph and color from rendered cells for a
focused field and a selected row, and check that text doesn't move when selection changes. Never run the TUI
or the examples; the user looks by eye.

## Steps

Design (decided here, from the brief and stage 1's notes; no engine change):
- **The bar is a left-only border.** `BorderCharset`'s fields are public, so `theme/shape.rs` gets a
  `pub(crate) const BAR: BorderCharset` whose `left` is `▎` (U+258E, a quarter block flush with the cell's left
  edge, so the rest of the cell is the gap before the text); the other seven chars can be `▎` too, only `left`
  is drawn with `Sides::new(false, false, false, true)`. A left-only border runs its `left` char the full height
  (`tuidom/src/render/grid.rs` `write_border_cell`), over the node's fill.
- **The column is always reserved.** Marked: that border plus the usual left padding. Unmarked: no border and
  one more cell of left padding. Same content box either way, so nothing moves. One helper in `theme/shape.rs`,
  `pub(crate) fn bar_edge(style: &mut Style, left_padding: u16, color: Option<Color>)`: `Some(color)` sets the
  border, its color and `padding_left = left_padding`; `None` sets `padding_left = left_padding + 1`. Callers
  set the other three paddings themselves (after or before, so the helper must only touch the left one; if
  `Style` has no per-side padding setter, the helper takes the full `EdgeInsets` and adds to `.left`).
- **`FocusMark::Bar`** (new variant): a focused field or button draws the bar in `--ring`. Only flat fields and
  flat buttons have it; on a `Bordered` or `HalfBlock` surface, and in every other component with a focus mark
  (checkbox/radio/switch via `choice.rs`, breadcrumbs, calendar, slider, menu_bar, markdown_view, tabs,
  pagination, scrollable `bar_colors`, accordion, segmented_control), `Bar` acts as `Ring`.
- **`Shape.row: RowHighlight`** (new field, new enum `RowHighlight { Fill, Bar }`, exported from `theme` and
  `lib.rs`): how a collection's selected row is drawn. `Fill` is today's look. `Bar`: the bar in `--primary` plus
  the fill, text staying `--foreground` (bright). For list/table/tree, focused: `--accent` fill, `--primary` bar;
  unfocused: `--muted` fill, bar in `--muted-foreground`, text still `--foreground`. Popup rows (always the
  focused surface): `--accent` fill, `--primary` bar, label `--accent-foreground` as today.
- **`Shape::default()`**: `focus: FocusMark::Bar`, `row: RowHighlight::Bar`. The enums' own `#[default]`s are the
  plain looks: `FocusMark::Ring` (unchanged) and `RowHighlight::Fill`.
- **Fields under `Bar`**, focused: fill stays plain `--input` (no ring tint), tinted toward `--destructive` when
  invalid as today, bar `--ring`. Layout: bar column + the field's usual padding (opencode's bar, gap, text).
- **Buttons under `Bar`** (flat): bar column + the usual padding on the left (button is one cell wider than
  under `Ring`). Focused colors as today without the reverse: ghost/outline take `--accent` fill as now; a filled
  button keeps its fill. The bar is `--ring`, except on a filled variant (primary, secondary, destructive) where
  it takes the label's color, since `--ring` is `--primary`'s purple and would vanish on a primary button; the
  label color is chosen for contrast on that fill.

1. **Shape, fields, buttons.** Files: `tuidom-components/src/theme/{shape.rs,mod.rs,tests.rs}`, `lib.rs`,
   `field.rs`, `button/{mod.rs,tests.rs}`, the field components' `tests.rs` (text_input, text_area,
   number_input, select, combobox, date_picker), and the other components named under `FocusMark::Bar` above
   (only to add `Bar` to their `Ring` arms, plus their tests if any fail on the new default). Add `BAR`,
   `bar_edge`, `FocusMark::Bar`, `RowHighlight` and `Shape.row` (row not yet used by components), new defaults.
   Tests that are about the ring/reverse look set `focus: FocusMark::Ring` themselves (as stage 1 did with
   `Surface::HalfBlock`). New tests, reading rendered cells: a focused flat text input shows `▎` in `--ring`'s
   color down its left column then one padding cell, then the text (comfortable); unfocused, the bar cell is blank in the fill color and the text is at the same x; a text area
   gets the bar the full height of its rows; a focused primary button's bar is in `--primary-foreground`, a
   focused ghost button's in `--ring` on `--accent`. Check: lint and `nix develop -c cargo test -p
   tuidom-components` pass.
2. **Collection rows.** Files: `list/{mod.rs,tests.rs}`, `table/{mod.rs,tests.rs}`, `tree/{mod.rs,tests.rs}`,
   `popup_list/{mod.rs,tests.rs}`, `filtered_list/`, `command_palette/`, `suggestions/`, `menu/`,
   `context_menu/`, `menu_bar/`, `select/`, `combobox/` tests as needed. `list::row_style` and
   `popup_list::row_style` take the shape (or its `row`) and, under `RowHighlight::Bar`, reserve the bar column
   with `bar_edge`. Popup rows: left padding `row_padding` stays the bar's column when it is at least 1 (the
   bar sits in the left padding column; text does not move from where `Fill` draws it); at compact density
   (padding 0) the column is added, and `frame_width`/`list_width` count it so a select's trigger still matches.
   The `empty` row and filtered_list's row use the same unhighlighted style so they line up. Table: the header
   row gets the same one-cell lead under `Bar` so headings stay over their columns. Tree: the bar goes before
   the indent. New tests: in a list, the selected row's first cell is `▎` in `--primary` on `--accent`, the row's
   other cells on `--accent`; moving the selection moves the bar and leaves every row's text at the same x;
   unfocused list shows the bar in `--muted-foreground` on `--muted`; the command palette's selected row has
   the bar in its left padding column and text at the same x as unselected rows; a table's heading x equals its
   cell's x. Check: lint and the components' tests pass.
3. **Stage 1 leftovers.** Files: `panel/{mod.rs,tests.rs}`, `modal/{mod.rs,tests.rs}`, `drawer/` and
   `confirm_dialog/` tests if they change, `button/{mod.rs,tests.rs}`. Flat containers at comfortable density
   get one row of vertical padding (`EdgeInsets::symmetric(2, 1)`; compact stays `(1, 0)`). The modal's card
   is `--popover` with `--popover-foreground` for plain text (merged in `modal/mod.rs` over the panel; the drawer
   too if it shares `overlay`, say which in Findings). The destructive button's label is `--primary-foreground`
   (5.6:1 on `--destructive` in dark; #fafafa on #d4212d in light). Tests: panel content starts a row below
   the fill's top at comfortable; modal card cell bg equals `--popover`; destructive label fg is
   `--primary-foreground`. Check: lint and the whole workspace's tests pass.
4. **Docs** (mine, not the coder's). `docs/components.md` theme section (the bar, `FocusMark::Bar`,
   `RowHighlight`, the new defaults, padded flat containers, modal on `--popover`), list/table/popup prose that
   names the selected-row fill, `docs/GLOSSARY.md` (FocusMark gets `Bar`; new **RowHighlight**; Shape),
   `docs/FEATURES.md:662` (native palettes) and the shape line. Doc comments in code changed in steps 1 to 3
   are the coder's. Check: read through; no code, so no lint.

Who builds: steps 1 to 3 write code, so a `coder` builds them one at a time; I review each diff and run step 4.

## Findings

### Step 1 (61f140b, coder; reviewed)

- `BAR` charset (`▎` U+258E), `bar_edge(style, padding: EdgeInsets, color)` (whole inset: `Style` has no
  per-side padding setter), `FocusMark::Bar`, `RowHighlight { Fill, Bar }`, `Shape.row`; default shape is
  `Bar`/`Bar`. Flat fields and flat buttons draw the bar; on other surfaces, and in tabs, menu_bar,
  segmented_control, checkbox, switch, radio_group (via `FocusMark::without_bar()`), breadcrumbs, calendar,
  accordion, slider, pagination, markdown_view and scrollable's `bar_colors`, `Bar` rings.
- A flat button under `Bar` is one cell wider than under `Ring` (bar column + full padding).
- 18 tests failed on the new default, all about the ring/reverse look or button width; their modules (button,
  combobox, confirm_dialog, modal, select, text_input) build themes with `focus: FocusMark::Ring`, assertions
  unchanged. New: `test_support::shown(theme, var)` (palette color as rendered), and tests for the field's bar
  (glyph, `--ring` fg on the fill, text at x=2 focused or not), the text area's bar over all its rows, and
  primary/ghost button bars. Components tests: 441 passed, 0 failed.

### Step 2 (9b22759, coder; reviewed)

- `list::row_style` takes the `RowHighlight`; under `Bar` every row reserves the column, the selected one gets
  the bar (`--primary` focused, `--muted-foreground` unfocused) on `--accent`/`--muted`, text `--foreground`.
  List, table, tree read `shape.row`; in the tree the bar comes before the gutter and indent.
- `popup_list::row_style`: the bar takes the left padding column (`row_padding - 1` padding after it), so text
  is where `Fill` draws it at comfortable density; at compact a column is added and `row_lead` feeds
  `frame_width`/`widest`/`list_width`.
- Table: header row gets a one-cell lead and +1 width under `Bar`.
- 49 tests failed on the default (all about the fill/ring look); list, table, tree, file_picker, menu, select
  test modules use a `filled()` theme (`row: Fill`, `focus: Ring`), assertions unchanged. menu_bar,
  context_menu, command_palette, filtered_list, suggestions passed as is. New: list selected/moved/unfocused
  bar, command palette bar in the padding column with text fixed, table headings over cells. 445 passed.
- Open after review: the table's body rows carry the bar border, but `virtual_grid` sets its content width to
  the columns' total (`tuidom-ui/src/view/virtual_grid.rs` ~239), so the horizontal scroll range may be a cell
  short under `Bar`. Sent back with step 3 for a test (scroll a wide table to its end, read its last cell).
- Settled (cd35f2b, test only): a 10-wide table under `Bar` scrolled fully right shows its last column whole,
  identical to `Fill`; the bar column costs no scroll range. No fix.

### Step 3 (72573b3, coder; reviewed)

- Flat panels pad `(2, 1)` at comfortable, `(1, 0)` at compact. Modal, drawer and confirm dialog content
  moves down a row with it.
- `overlay()` (shared by `Modal` and `Drawer`) fills the panel with `--popover` and points `--foreground` at
  `--popover-foreground`, before the caller's `style`, so a style background still wins. The drawer gets it too.
- Destructive button label `--primary-foreground`; its focus bar follows the label color.
- Six tests changed for the new rows and colors (button variant colors, panel title row, key_help, three
  modal tests incl. the scoped-theme one now setting `popover`); new: modal card is `--popover`, flat panel
  padding by density. 448 + 9 passed.

### Step 4 (aa25768 and the next commit; mine)

- `docs/components.md`: `FocusMark::Bar`, `RowHighlight`, the accent bar (glyph, column, colors, where it
  rings instead), the default shape, padded flat containers, `--popover` for modals, the destructive label;
  `docs/GLOSSARY.md`: Shape, FocusMark, new RowHighlight and Accent Bar; `docs/FEATURES.md`: native palettes,
  row highlight, the bar.

Branch check (after all steps): lint clean; workspace 1769 passed, 0 failed, 14 ignored.

### Open

- Not covered by a test: compact-density popup rows (the added column) and a select trigger matching
  `list_width` under `Bar`.
- The user's look by eye: the bar's glyph (`▎` chosen over `┃`), the unfocused list's `--muted-foreground` bar,
  and the dark bar on a focused primary button.
