# Plan: `style`, the native style (2026-12-05)

PLAN.md's `style`: a default look for `tuidom-components` after opencode and dataverse, and a guide to it.

## Where it starts

- `Theme::dark()`/`light()` are shadcn's neutral palettes (`tuidom-components/src/theme/palette.rs`); the
  dark one's `--primary` is near-white, so there is no colored accent.
- `Shape` (`theme/shape.rs`) frames each of buttons, fields and containers as `Bordered`, `HalfBlock` or
  `Flat`, and marks focus with `Ring`, `Underline` or `Reverse`. None of these draws an accent on one side.
- Text has two levels, `--foreground` and `--muted-foreground`.
- Modals and drawers already dim the screen behind them with a `--background` fill at alpha 0.6
  (`modal/mod.rs`, `backdrop`); on a near-black background that reads as a dim. No engine work is needed.
- References: opencode's screenshots (in the session of 12-05; not saved) and `briefs/style-dataverse.md`.

## Decisions

1. **Replace the default (user, 12-05).** `Theme::dark()` becomes the native style; the shadcn palettes do
   not stay the default.
2. **Selected rows (user, 12-05).** opencode's: a thin accent bar on the left plus a slightly lighter row fill,
   text staying bright. Not dataverse's solid accent fill.
3. **Backdrop (12-05).** The existing translucent `--background` layer stays; whether 0.6 is dim enough on the
   new palette is checked in stage 1.
4. **The guide (default until the user says otherwise).** A new guide in `docs/`, linked from `docs/README.md`
   and `components.md`.
5. **Light theme (default until the user says otherwise).** A native light counterpart with the same roles, so
   `Theme::light()` doesn't stay shadcn's while dark changes.
6. **Examples (user, 12-05).** At the end, the showcase and tracker examples are remade in the new style:
   layout and patterns, not only colors.

## Stages

1. **Palette and shape** (in progress). Native dark palette: background levels (base, surface, elevated), text levels
   (primary, secondary, faint), one accent, status colors; a light counterpart; `Shape` defaults to flat fills.
   Checked by the components' tests, updated where they assert the old colors.
   - [ ] palette values and any new variables (a third text level, an elevated surface)
   - [ ] light counterpart
   - [ ] flat default shape; backdrop strength checked on the new background
2. **Accent bar.** A left-edge bar as a shape option, used for focused inputs and for the selected row in
   lists, menus, tables, trees, the command palette and select/combobox popups (decision 2).
   - [ ] how the bar is drawn (a left-only border with a thin charset, or other) and the shape option
   - [ ] inputs and text areas
   - [ ] collection rows
3. **Text and hints.** Key hints as a bright key and a dim action (`key_help`, `status_bar`, palette
   shortcuts); section headings in the command palette; separators in the faint level.
   - [ ] key hints
   - [ ] command palette sections and right-aligned shortcuts
4. **Guide.** The guide in `docs/`: the colors and text levels, and the layout patterns taken from opencode and
   dataverse (spacing and padding, a footer of key hints, a sidebar on its own fill, the prompt box, the welcome
   screen, the command palette, overlays). Glossary entries for new terms.
   - [ ] guide
   - [ ] glossary, FEATURES, code map
5. **Examples remade.** `tuidom-components/examples/showcase.rs` and `tracker.rs` rebuilt in the style: their
   layout and patterns as well as their colors, following the guide. The engine demo gets the palette where it
   shows components.
   - [ ] showcase
   - [ ] tracker

## Left open

## Log

- 2026-12-05 20:49 Dataverse read by a chore: `briefs/style-dataverse.md` (6093717). Milestone drafted.
- 2026-12-05 20:51 Stage 5 added: showcase and tracker remade in the style, layout and patterns included (user).
- 2026-12-05 20:54 Stage 1 to a worker: `briefs/style-1-palette.md`.
