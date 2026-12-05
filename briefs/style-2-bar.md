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

## Findings
