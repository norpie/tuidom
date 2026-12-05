# Brief: the native palette and shape become the default theme

Role: worker. Branch: `worktree-<name>` from `main`. Files it may touch: `tuidom-components/src/theme/`,
tests across `tuidom-components/src/**` that assert theme colors or shapes, `tuidom-components/src/modal/` (the
backdrop's alpha only), `docs/components.md` (the theme section), `docs/GLOSSARY.md` (Palette, Shape,
Surface entries), this brief. Not the examples: they are remade in stage 5.

## The symptom

Stage 1 of `plans/style.md`; read that plan first, with decisions 1, 2, 3 and 5. At the end:

- `Palette::dark()` is the native style: a near-black base, a surface and an elevated level a step lighter each,
  bright primary text, a gray secondary level, a dimmer faint level (for separators like `·`), one purple accent
  for `--primary`/`--ring`, and status colors that sit with it. Starting values from dataverse, in OKLCH
  (converted hex beside them): background #0f0f0f, surface #15141b, elevated #22202b, text #dedede, muted
  #61626f, accent #a277ff. opencode's screenshots (described in the plan) have the same feel: base ~#0f0f0f,
  panels ~#1e1e24 to #26262e, secondary text ~#8a8a8a. Tune for contrast; muted text must stay readable.
- If the palette needs roles it lacks (a faint text level, an elevated surface apart from `--popover`), add
  variables, document them, and keep every one explicitly defined in both palettes. Dataverse's `surface2` was
  used but never defined and rendered as black; don't repeat that.
- `Palette::light()` is a native light counterpart with the same roles (decision 5), not shadcn's.
- `Shape::default()` uses flat fills for buttons, fields and containers. Focus marking stays as it is for now:
  the accent bar is stage 2, so don't build it here, but note what the bar will need from `Shape`.
- The modal backdrop (`modal/mod.rs`, `backdrop`, `--background` at alpha 0.6) is checked against the new
  background; change the alpha only if the tests or the numbers show the screen behind isn't dimmed enough.
- Whether the shadcn palettes stay available under another name: your call from how much they are used;
  record the reason.

## The evidence

- `tuidom-components/src/theme/palette.rs`, `shape.rs`, `mod.rs`: the current theme.
- `briefs/style-dataverse.md`: dataverse's palette, surfaces and states, with file paths into
  `/home/norpie/repos/dataverse/main` (read-only; don't build or run it).

## What a good answer looks like

The workspace lint and tests pass (commands in `CLAUDE.md`). Tests that asserted the old colors assert the new
ones, through palette fields rather than literals where they can. Docs and glossary match. Never run the TUI or
the examples to look at it; the user looks by eye. Record the chosen values and the contrast reasoning in
Findings.

## Steps

## Findings
