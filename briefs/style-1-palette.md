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

1. **Palettes.** Replace `Palette::dark()` and `Palette::light()` with the native values; add a
   `faint_foreground` field and `--faint-foreground` variable (third text level), declared in both and
   listed in `vars()`; drop the shadcn palettes. Touches `tuidom-components/src/theme/palette.rs`,
   `theme/tests.rs` (a contrast test over both palettes: muted text, primary text on the accent, faint
   text above a floor) and any component test that asserted an old color by literal. Check: workspace
   tests pass.
2. **Flat default shape; backdrop.** `Shape::default()` gets `Surface::Flat` for button, field and
   container (density and focus as they are). Fix the component tests that relied on half-block buttons or
   containers by default (assert the flat result, or set the shape explicitly where the test is about
   half-blocks). Measure the modal backdrop's dim on the new background from a test; change the alpha in
   `modal/mod.rs` only if the numbers say so. Touches `theme/shape.rs`, `tuidom-components/src/**/tests.rs`,
   `modal/mod.rs`. Check: workspace lint and tests pass.
3. **Docs.** `docs/components.md` theme section (palette roles, values' intent, flat default, the new
   variable, why the shadcn palettes are gone) and `docs/GLOSSARY.md` Palette, Shape, Surface. Check: the
   docs name 26 variables and the flat default, matching the code.

Builder: me. Two steps write code and they are small and mostly value tuning and test runs, so a coder
would add handoff cost for nothing.

## Findings
