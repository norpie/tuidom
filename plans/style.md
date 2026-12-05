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
7. **Components before examples (user, 12-05).** Stage 4's component gaps are filled first (stage 5a), and
   the examples use them rather than hand-building.
8. **Tabs (user, 12-05).** The active tab on a lighter fill, the others muted on the base, as opencode's
   session tabs.
9. **Tracker's menu bar (user, 12-05).** Dropped; the grouped command palette replaces it.
10. **Showcase prompt section (user, 12-05).** A new section with a short transcript, a user message with the
    bar, and the prompt box with a status line.
11. **The bar is `┃` everywhere (user, 12-05).** Focused fields and buttons, selected rows, tabs and
    `accent_bar()` boxes, placed as opencode's: a centered `┃` in its own column on whatever is behind the box,
    not on its fill, ending in `╹` where a half-block bottom edge sits. The prompt's fill is opencode's: a
    full blank row on top, text, blank row, status row, and a bottom half row (`▀`).
    Built with two engine changes (user chose them over restructuring every bar user into two nodes, 12-05):
    a `background_clip` style property whose `PaddingBox` keeps the fill and half-block edges off the
    border, and a half-block edge counting as a drawn side when a border picks its corner glyph.
12. **Taffy 0.16.1 (user, 12-05).** The padding fault is taffy 0.11's (fixed upstream in 0.13.0); tuidom moves
    to 0.16.1 rather than 0.13.0, whose table header regression nobody explained.
13. **Non-wrapping text keeps its natural width (user, 12-05)** when offered less room, and overflows as CSS
    nowrap text does; wrapping text still wraps to the room offered. Its height is never cut to the room
    offered either: as tall as its lines, or its rows at the wrapped width (lead, from this decision, 12-05).

## Stages

1. **Palette and shape** (done). Native dark palette: background levels (base, surface, elevated), text levels
   (primary, secondary, faint), one accent, status colors; a light counterpart; `Shape` defaults to flat fills.
   Checked by the components' tests, updated where they assert the old colors.
   - [x] palette values and any new variables (a third text level, an elevated surface)
   - [x] light counterpart
   - [x] flat default shape; backdrop strength checked on the new background
2. **Accent bar** (done). A left-edge bar as a shape option, used for focused inputs and for the selected row in
   lists, menus, tables, trees, the command palette and select/combobox popups (decision 2).
   - [x] how the bar is drawn (a left-only border with a thin charset, or other) and the shape option
   - [x] inputs and text areas
   - [x] collection rows
   - [x] left over from stage 1: one row of vertical padding in flat panels and modals at comfortable
     density; the modal card on `--popover` (1.09:1 over the dimmed screen now); `--primary-foreground`-style
     dark text on the destructive button (2.5:1 now); `docs/FEATURES.md:662` still says shadcn
3. **Text and hints** (done). Key hints as a bright key and a dim action (`key_help`, `status_bar`, palette
   shortcuts); section headings in the command palette; separators in the faint level.
   - [x] key hints
   - [x] command palette sections and right-aligned shortcuts
4. **Guide** (done). The guide in `docs/`: the colors and text levels, and the layout patterns taken from opencode and
   dataverse (spacing and padding, a footer of key hints, a sidebar on its own fill, the prompt box, the welcome
   screen, the command palette, overlays). Glossary entries for new terms.
   - [x] guide
   - [x] glossary, FEATURES, code map
5a. **Components for the examples** (done). Stage 4's gaps: a public accent bar, a `TextArea` that
   holds a footer inside its fill and grows to a maximum number of rows, `LabelTone::Faint`, a status line
   component, `Tabs` per decision 8, and an empty-state pattern in the guide. `briefs/done/style-5a-parts.md`.
   - [x] public accent bar
   - [x] prompt-capable `TextArea`
   - [x] `LabelTone::Faint` and the status line
   - [x] tabs
   - [x] guide updated to use them, empty state included
5c. **Follow-ups from the examples** (done). `briefs/done/style-5c-followups.md`. Submit on Enter for a form (`TextInput`/`Modal`), or the guide
   drops `enter save`; a `Fact` in parts with their own tones (a path's `›` faint); the guide corrected where
   the remakes found it silent (`briefs/done/style-5b-*.md` Findings).
   - [x] form submit
   - [x] facts in parts
   - [x] segmented control keeps its width when shrunk
   - [x] guide corrections
   - [x] the bar as decision 11, and the prompt's half-block bottom row
   - [x] the prompt's full blank row on top, after `briefs/done/layout-padding-grow.md` (user, 12-05)
5. **Examples remade** (done). `tuidom-components/examples/showcase.rs` and `tracker.rs` rebuilt in the style: their
   layout and patterns as well as their colors, following the guide. The engine demo gets the palette where it
   shows components.
   - [x] showcase
   - [x] tracker

## Left open

## Log

- 2026-12-05 20:49 Dataverse read by a chore: `briefs/style-dataverse.md` (6093717). Milestone drafted.
- 2026-12-05 20:51 Stage 5 added: showcase and tracker remade in the style, layout and patterns included (user).
- 2026-12-05 20:54 Stage 1 to a worker: `briefs/done/style-1-palette.md`.
- 2026-12-05 21:01 Stage 1 landed (432a47a..e4b5bea): native dark and light palettes, `--faint-foreground`
  added, shadcn palettes dropped, flat default shape, backdrop kept at 0.6 (body text behind a modal measures
  #626262). Values and contrast in `briefs/done/style-1-palette.md`. Lint clean, 1758 passed, 0 failed, 14
  ignored on `main`. The colors still want the user's look by eye.
- 2026-12-05 21:03 Stage 2 to a worker, with stage 1's leftovers: `briefs/done/style-2-bar.md`.
- 2026-12-05 21:15 Stage 2 landed (e7e4cf2..6cac3d5): `▎` as a left-only border, `FocusMark::Bar` and
  `Shape.row: RowHighlight::{Fill, Bar}`, both `Bar` by default; the bar's column reserved when unmarked; no
  engine change. Stage 1's four leftovers done. 67 old tests pinned to `Ring`/`Fill`. Lint clean, 1769 passed,
  0 failed, 14 ignored on `main`. Untested: compact popup rows, select trigger width vs its list under the bar.
  For the user's eye: `▎` vs `┃`, the grey bar on an unfocused list, the dark bar on a focused primary button.
- 2026-12-05 21:16 Stage 3 to a worker: `briefs/done/style-3-text.md`.
- 2026-12-05 21:27 Stage 3 landed (ad21d0d..1407141): `KeyHint`/`KeyHelp` keys bold `--foreground`, actions
  muted; `StatusBar` no longer remaps `--foreground` to muted (apps mute secondary items); faint breadcrumb
  separators; `MenuItem::heading` for groups in every `MenuItem` list; the palette's `esc` hint and shortcuts
  aligned to it, including while the list scrolls. Lint clean, 1780 passed, 0 failed, 14 ignored on `main`.
  Untested: headings in compact popups and in menus directly. Open for stage 4: a fill-less status bar default.
- 2026-12-05 21:27 Stage 4 to a worker: `briefs/done/style-4-guide.md`. opencode's screenshots saved, untracked, in
  `.plans/style-refs/`.
- 2026-12-05 21:32 Stage 4 landed (fbc01c9..cce7e84): `docs/look-and-feel.md` with seven layout sketches (not
  compiled: no doc tests); `StatusBar` fill-less by default (tracker's status test now counts `--success`
  cells, approved). Lint clean, 1781 passed, 0 failed, 14 ignored on `main`. Component gaps found for stage 5
  (public accent bar, a prompt `TextArea` with footer and growing rows, `LabelTone::Faint`, a status line
  helper, tabs' look, an empty state) and per-example patterns: end of `briefs/done/style-4-guide.md`.
- 2026-12-05 21:33 Decisions 7 to 10 (user). Stage 5a to a worker: `briefs/done/style-5a-parts.md`.
- 2026-12-05 21:45 Stage 5a landed (bb47a1d..9e4b11e): public `accent_bar()`, `LabelTone::{Faint, Accent}`,
  `FactLine`, `TextArea` `max_rows` and `footer`, `Tabs` with a filled active tab; engine fix 84cabb6 (an
  Input measures the empty line after a trailing newline; an empty Input is now one row, no test moved).
  Guide updated, empty state and tabs sections added. Lint clean, 1795 passed, 0 failed, 14 ignored on `main`.
- 2026-12-05 21:45 Stage 5b to two workers: `briefs/done/style-5b-showcase.md`, `briefs/done/style-5b-tracker.md`.
- 2026-12-05 21:52 Tracker remade and landed (3aec512..4e184d2): no `MenuBar` or `Split`, a 28-column projects
  sidebar on `--card`, fill-less footer with the progress, `KeyHelp`, grouped palette, empty Details state.
  Lint clean, 1796 passed, 0 failed, 14 ignored on `main`. Two component gaps (form submit, one tone per fact)
  and four places the guide was silent: `briefs/done/style-5b-tracker.md`. Follow-ups as stage 5c.
- 2026-12-05 21:54 Showcase remade and landed after a rebase (785ce9b..64af1ea): sections as a sidebar `List`
  (eight is past the guide's tab limit), a new first Prompt section (transcript with `accent_bar()` user
  messages, growing `TextArea` prompt with a `FactLine` footer, Enter sends through a wrapping key handler),
  grouped palette, fill-less footer; three `Harness` tests, `test = true` added for the example. Lint clean,
  1799 passed, 0 failed, 14 ignored on `main`.
- 2026-12-05 21:55 Stage 5c to a worker: `briefs/done/style-5c-followups.md`.
- 2026-12-05 22:17 Stage 5c landed after a rebase (b637a41..e3f7be0): `TextInput::on_submit`,
  `TextArea::submit_on_enter`, `Modal::on_submit`; `Fact::part`; segmented control keeps its width
  (`align_self(FlexStart)`, so it no longer fills a column); engine `background_clip` (`PaddingBox`) and corner
  glyphs where a border meets a half-block edge (user chose engine over splitting components); the bar is `┃`
  beside the fill everywhere, `╹` over the prompt's `▀` row (decision 11, user); guide gaps filled. Lint clean,
  1810 passed, 0 failed, 14 ignored on `main`. Open: the prompt's top row, blocked by a layout fault (padding
  top and bottom grow a `flex_grow` child by both), `briefs/done/layout-padding-grow.md`, to an investigator; Enter
  in a `NumberInput` doesn't submit a modal; `Drawer` has no `on_submit`.
- 2026-12-05 22:27 The padding fault is in taffy 0.11 (`determine_container_main_size` floors a growing item by the
  container's padding; upstream #1018, 0.13.0). Decisions 12 and 13; the investigator upgrades to 0.16.1.
- 2026-12-05 22:35 Taffy 0.16.1 landed after a rebase (bd67020..719f7bb): padding no longer grows a flex child,
  text keeps its natural size when offered less room (decision 13). Then the prompt's blank top row (lead,
  `field.rs`, 8 text area tests shifted a row). Lint clean, 1811 passed, 0 failed, 14 ignored on `main`. All
  stages done; the milestone waits on the user's look at the examples.
