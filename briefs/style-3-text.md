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

## Findings
