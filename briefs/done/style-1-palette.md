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

Baseline before any change: 1755 passed, 0 failed, 14 ignored.

### Step 1: palettes

Values (OKLCH, hex from my own conversion; contrast is WCAG 2, against `--background` unless named). The
tests measure the same ratios from rendered cells (`theme/tests.rs`, `shown_contrast`).

| Role | Dark | Light |
| --- | --- | --- |
| `--background` (base) | 0.168 0 0, #0f0f0f | 0.985 0 0, #fafafa |
| `--card` (surface) | 0.215 0.014 290, #191820 | 0.955 0.008 290, #f0eff5 |
| `--popover` (elevated) | 0.26 0.018 290, #24232c | 0.925 0.01 290, #e6e5ed |
| `--muted` (tracks, bars) | 0.25 0.014 290, #212128 | 0.93 0.008 290, #e7e7ed |
| `--accent` (highlighted row) | 0.29 0.02 290, #2b2a35 | 0.905 0.014 290, #dfdee9 |
| `--secondary` | 0.30 0.018 290, #2d2c36 | 0.90 0.012 290, #dedde6 |
| `--input` (field fill) | 0.26 0.018 290, #24232c | 0.925 0.01 290, #e6e5ed |
| `--border` | 0.34 0.018 290, #383641 | 0.86 0.012 290, #d0d0d9 |
| `--foreground` | 0.9 0 0, #dedede (14.2) | 0.2 0 0, #161616 (17.3) |
| `--muted-foreground` | 0.68 0.012 290, #98979f (6.6) | 0.48 0.012 290, #5d5d64 (6.3) |
| `--faint-foreground` (new) | 0.5 0.015 290, #63626b (3.2) | 0.68 0.012 290, #98979f (2.8) |
| `--primary` = `--ring` = `--chart-1` | 0.674 0.1945 295.27, #a277ff (6.1) | 0.54 0.22 295.27, #7d43dd (5.4) |
| `--primary-foreground` | the base, #0f0f0f (6.1 on primary) | #fafafa (5.4 on primary) |
| `--destructive` | 0.66 0.19 23, #f05658 | 0.56 0.21 25, #d4212d |
| `--success` | 0.72 0.15 150, #53be70 | 0.55 0.15 150, #05893e |
| `--warning` | 0.8 0.14 80, #edb345 | 0.6 0.14 65, #b86b00 |
| charts 2-5 | blue 230, green 165, amber 80, pink 324 | darker versions of the same |

- Base and accent are dataverse's. Its surface (#15141b) is only 1.07:1 off the base, which barely reads,
  so the surfaces are lifted toward opencode's (#1e1e24 to #26262e): card 1.09:1 over the base, popover
  1.13:1 over the card, the highlighted row 1.2:1 over the card. The violet tint (hue 290) is dataverse's.
- Secondary text is at opencode's level (~#8a8a8a), not dataverse's muted (#61626f, 3.2:1), which becomes
  the faint level: fine for separators, never body text. Muted text stays at or above 4.5:1 on every
  surface (worst: 4.7 on `--secondary` in dark, 4.9 in light).
- Popups have no border on the flat shape, so `--popover` alone sets them apart: a step lighter than the
  card in dark, a step darker in light. The light palette mirrors the dark one's steps rather than putting
  white cards on off-white as before.
- Text on the purple is the near-black base in dark (6.1:1); near-white there would be 2.4.
- One new variable, `--faint-foreground`. The elevated level is `--popover`, which already means floating
  surfaces (menus, toasts, dropdowns), so there is no separate `--elevated`.
- The shadcn palettes are dropped, not kept under another name: nothing in the workspace (components,
  charts, examples) names them, only `Theme::dark()`/`light()`, and each new variable would need a value
  in them that no test checks. They are in git history (`palette.rs` before this branch).
- No component test asserted an old color by literal: all go through palette fields, so they passed as is.
- Open, outside this brief's files: a destructive button draws `--foreground` on `--destructive`
  (`button/mod.rs`), 2.5:1 in dark (about the same under shadcn). The base color there would give 5.6.

### Step 2: flat default shape, backdrop

- `Shape::default()`: buttons, fields and containers all `Surface::Flat`; rounded charset (dividers),
  comfortable density and the ring mark unchanged.
- 12 tests failed on the switch, all from geometry, none from colors. Tests about half-block behavior now
  set `Surface::HalfBlock` themselves (five button tests, the menu's list over the button's bottom edge);
  tests about the component in general assert the flat result (compact button, button style props,
  confirm dialog rows and its 50-cell width read from the card fill, modal centering read from the card
  fill against the backdrop, modal and key help taller than the screen). New test: a flat button's menu
  list opens directly below it. Workspace: 1758 passed, 0 failed, 14 ignored.
- Backdrop, measured in `the_backdrop_dims_the_text_behind_it` (print removed afterwards): body text
  #dedede on #0f0f0f becomes #626262 on #0f0f0f under the modal, 14.2:1 down to 3.2:1, the faint level.
  Dataverse's 0.5 lightness scale gives about #555555 for the same text. 0.6 stays.
- Seen in the flat layouts (outside this brief's files, for stages 2 to 5):
  - A flat container has horizontal padding only (`panel/mod.rs`, `Surface::Flat`), so a panel's or
    modal's title sits on the fill's top row and its last line on the bottom row; the half-block edges used
    to give a half cell above and below. Dataverse pads panels `(1, 2)`. Comfortable density likely wants a
    row of vertical padding on flat containers.
  - A modal's card (#191820) over the dimmed screen (#0f0f0f) is a 1.09:1 step, so its edge reads mostly
    from the dimmed content around it. `--popover` (1.23:1 over the base) would stand out more.
  - A focused flat button reverses (`button/mod.rs`, `mark`): a ghost or outline button becomes a
    `--accent-foreground` (#dedede) block, and a primary one turns to purple text on the near-black base.
    A focused flat field tints `--input` 30% toward `--ring`. Both are what stage 2's bar replaces.

### Step 3: docs

- `docs/components.md`, "What a theme holds": twenty-six variables, the three surface and three text
  levels, the one purple `--primary`, why the shadcn palettes are gone, the flat default; the focus mark's
  "mid-gray ring" reason rewritten, since the ring is purple now.
- `docs/GLOSSARY.md`: Palette (twenty-six, the levels), Shape (flat by default), Surface (`Flat` is the
  default).
- Not touched, outside this brief's files: `docs/FEATURES.md:662` still says "shadcn's dark and light
  neutral palettes" (stage 4's FEATURES item).

### What stage 2's accent bar will need from `Shape`

- A focus mark that draws the bar: a `FocusMark` variant (say `Bar`) for fields and buttons, read where
  `Ring` is now (`field.rs` `fill_and_text`/`frame`, `button/mod.rs` `mark`).
- A separate setting for selected collection rows, since decision 2 is about selection, not focus: rows in
  lists, tables, trees, menus, the command palette and select popups get the bar plus `--accent` fill,
  whether or not the collection has focus. Today rows pick their fill in each component (`list/mod.rs`
  `--accent`/`--muted`, `popup_list/mod.rs` `--accent`); a shape field (fill only, or bar and fill) keeps
  that switchable per theme.
- The bar's glyph. `BorderCharset` has the box-drawing set only, and a left-only `Border` (`Sides::new(false,
  false, false, true)`) takes a whole column; a thin glyph such as `▎` or `┃` there needs either a charset
  with that vertical or a field on `Shape` for it. The column has to be reserved when the row or field is
  not marked too (blank, same fill), or text shifts by one cell as the mark moves.
- Its color: `--ring` for focus and `--primary` for selection are the same purple in both palettes, so one
  variable would do; keeping the two lets a theme split them.
