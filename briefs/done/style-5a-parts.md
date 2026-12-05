# Brief: the components the remade examples need

Role: worker. Branch: `worktree-<name>` from `main`. Files it may touch: `tuidom-components/src/**` (theme,
label, text_area, text_input if shared, tabs, a new status line component, lib.rs exports, with tests),
`docs/look-and-feel.md`, `docs/components.md`, `docs/GLOSSARY.md`, `docs/FEATURES.md`, this brief. Not the
examples: stage 5b remakes them on top of this.

## The symptom

Stage 5a of `plans/style.md`; read it (decisions 7 to 10), `docs/look-and-feel.md`, and the end of
`briefs/done/style-4-guide.md` ("For stage 5: per example"), which lists these gaps with the code behind them.
opencode's screenshots: `/home/norpie/repos/tuidom/.plans/style-refs/{1,2,3}.png` (open with Read).

At the end:
1. **A public accent bar.** Apps mark a box by hand (a user message in a transcript) with the theme's glyph
   and color, without copying `BorderCharset`. Shape it like the other public theme helpers.
2. **A prompt-capable `TextArea`.** opencode's prompt (screenshot 2, bottom): the bar on the left, the text,
   and a status line inside the same fill below the text; the box grows with the text up to a limit. Add what
   that needs, e.g. a footer slot drawn inside the fill under the text and rows that grow to a `max_rows`,
   so the guide's prompt sketch no longer strips the field's frame with a `style` override. Keep the API in
   the style of the other components.
3. **`LabelTone::Faint`** for text at `--faint-foreground`.
4. **A status line component**: a row of facts with a faint `·` between them, each fact able to take a tone
   (opencode's `Build · Big Pickle · 2.3s · 80.1 tok/s`, `Build` in the accent). Name it so it doesn't collide
   with `StatusBar`.
5. **`Tabs` in the native style** (decision 8): the active tab on a lighter fill, the others muted on the
   base; how focus shows under `FocusMark::Bar` is your call, recorded with the reason. Keep the other focus
   marks as they are.
6. **The guide** uses all of these in its sketches, gets a short empty-state pattern (dataverse centers a
   muted line), and its prompt sketch drops the `style` override.

## What a good answer looks like

Lint and workspace tests pass (`CLAUDE.md`). Each new piece has tests reading rendered cells (glyph, color,
position; the text area growing and stopping at its limit; the footer under the text inside the fill; the
active tab's fill). Glossary and FEATURES match. Never run the TUI or the examples; the user looks by eye.

## Steps

Written 21:40. Paths are under `tuidom-components/src/` unless given in full. Every step ends with lint and
`nix develop -c cargo test -p tuidom-components` passing, plus the check named.

1. **Public accent bar, `LabelTone::Faint` and `Accent`.** Files: `theme/shape.rs`, `theme/mod.rs`, `lib.rs`,
   `label/mod.rs`, `theme/tests.rs`, `label/tests.rs`.
   - `pub fn accent_bar() -> Border` next to `BAR` in `theme/shape.rs`: `Border::new(BAR)` with only the left
     side, documented as the theme's bar for an app to put on any box with `border_color: --primary` (or
     `--ring`). `bar_edge` uses it. Exported from `lib.rs` beside `use_shape`. The charset needs no theme, so
     a free function, not a `Shape` method.
   - `LabelTone::Faint` (`--faint-foreground`, "separators and what only separates; nothing that has to be
     read") and `LabelTone::Accent` (`--primary`, "one or two words a screen, such as a status line's
     first fact"). Accent is added because the status line in step 2 takes its tone from `LabelTone` and its
     first fact is in the accent. Check every `match` over `LabelTone` in the crate (`list`, `table`, `tree`)
     still reads right with the two new variants.
   - Check: a test mounting a box with `border: accent_bar()`, `border_color: --primary` reads `▎` at column
     0 of each of its rows in `--primary` and the content starting at column 1; a test reads a `Faint`
     label's and an `Accent` label's cell fg as the palette's `--faint-foreground` and `--primary`.
2. **`FactLine`, the status line component.** Files: new `fact_line/mod.rs` and `fact_line/tests.rs`,
   `lib.rs`. (Named `FactLine` because `tracker.rs` has its own `StatusLine` and `StatusBar` exists.)
   - `pub struct Fact { pub text: String, pub tone: LabelTone }` with `Fact::new(text)` (tone `Muted`, since
     most facts are) and `.tone(LabelTone)`. `Clone, Debug, PartialEq`.
   - `#[component] pub fn FactLine(facts: Vec<Fact>, #[prop(default)] style: Style) -> View`: one text node of
     spans (`tuidom_ui::spans`), each fact in its tone's variable, ` · ` between them in
     `--faint-foreground`; empty facts left out. `style` merged over its own.
   - Check: a test reads `Build · Big Pickle · 2.3s` on a row, with `Build`'s cells in `--primary`, a `·`
     cell in `--faint-foreground`, `Big Pickle` in `--foreground` when given `Default`, `2.3s` in
     `--muted-foreground`; one fact draws no separator.
3. **Prompt-capable `TextArea`.** Files: `text_area/mod.rs`, `text_area/tests.rs`, `text_input/mod.rs`,
   `number_input/mod.rs` (it builds a `TextField` too; added 22:05),
   `field.rs` (only if the frame needs it).
   - `#[prop(default)] max_rows: u16`: above `rows`, the area starts `rows` tall and grows with its lines
     (wrapped lines counted, as the engine measures a multiline input) up to `max_rows`, then scrolls as now.
     Not above `rows`: fixed as now. How: when growing, the input goes in flow with `min_height: rows`,
     `max_height: max_rows` and the placeholder becomes the out-of-flow overlay under it; when fixed, the
     current overlay layout is kept unchanged so the stretched-area behavior stays.
   - `#[prop(default)] footer: Children`: placed inside the frame's fill under the text area. The TextArea's
     frame becomes a column (area, then `{ footer }` as direct children) with `gap: 1 0` at comfortable
     density and none at compact. The footer goes in as direct children, not in a wrapper box, so that with
     no footer there is no in-flow node and so no gap row (a dynamic block's marker is out of flow; verify
     this in the test below rather than assume it). The accent bar on the frame then runs down the footer's
     rows too. `TextInput` is unchanged.
   - Docs on `TextArea` updated for both.
   - Check: tests read cells: (a) `rows: 1, max_rows: 3` on a flat theme starts one text row tall, grows to
     two and three as lines are typed (the node below moves down), stops at three with a fourth line (the
     node below stays, the scrollbar shows, the cursor row is visible); deleting back shrinks it; (b) a
     wrapped long line counts as its rows; (c) with a `footer`, the footer's text is on the row after a
     blank row under the text, and the text row, the blank row and the footer row all have the `--input`
     fill; focused under `FocusMark::Bar`, column 0 is `▎` in `--ring` on every row of the frame, footer
     included; (d) without a footer the existing tests' heights hold (they do already; no new blank row).
4. **`Tabs` in the native style** (decision 8). Files: `tabs/mod.rs`, `tabs/tests.rs`.
   - The strip has no fill, so it sits on whatever is behind it. The active tab is filled `--accent` with its
     label in `--foreground`, bold; the others have no fill and `--muted-foreground` labels.
   - Focus under `FocusMark::Bar`: the focused tab draws the bar in `--ring` in its left padding column
     (`bar_edge` with one less cell of left padding, so a tab is the same width marked or not and nothing
     moves). A focused tab that is not the active one also takes a `--muted` fill, so the bar always sits at
     the edge of a fill. Reason: it is the mark every other flat focusable draws under `Bar`, and a tab has
     the padding to hold it; `components.md` had tabs ring because a bar between two bare labels reads as a
     separator, which the fill under it answers, as it does for a selected row. `Ring` keeps its tint (now from `--accent` on the active tab, `--muted` on the others),
     `Underline` and `Reverse` keep theirs.
   - Doc comment updated.
   - Check: tests read the active tab's cells' bg as `--accent` and fg `--foreground` bold, an inactive
     tab's bg as the screen's `--background` and fg `--muted-foreground`; under `Bar`, focusing a tab puts
     `▎` in `--ring` at the tab's first column with its label at the same column as unfocused; the existing
     ring/underline/reverse tests still pass (updated only where they asserted the old strip fill).
5. **Docs.** Files: `docs/look-and-feel.md`, `docs/components.md`, `docs/GLOSSARY.md`, `docs/FEATURES.md`.
   - Guide: the accent bar section uses `accent_bar()`; the prompt sketch becomes one `TextArea` with
     `max_rows` and a `footer` of a `FactLine`, no `style` override and no hand-made box; the `tinted` spans
     in the transcript sketch become `FactLine`; key hints and status lines section names `FactLine`;
     separators by `LabelTone::Faint`; tabs described (the active one on `--accent`); a short empty-state
     pattern (a muted line centered in the empty pane).
   - components.md: `TextArea`'s `max_rows` and `footer`, `FactLine`, the two tones, `accent_bar`, the tabs'
     look. Glossary: `Fact Line`, the accent bar entry naming `accent_bar()`. FEATURES: the new items.
   - Check: every prop and function the sketches name exists with that signature (grep), lint and the
     workspace tests pass.

Who builds: steps 1 to 4 write code, so they go to a `coder`, one step at a time; step 5 is prose about what
steps 1 to 4 built, so I write it myself.

## Findings
- 21:55 Step 1 done (coder), taken as de9d6ec: `accent_bar()` public, `LabelTone::Faint` and `Accent`. The
  list, table and tree only call `.variable()` on a tone, so the new variants needed nothing there. Step 5's
  docs drafted in the working tree, to be committed after step 4.
- Design calls: the status line is `FactLine` (tracker.rs has a local `StatusLine`); `LabelTone::Accent` added
  for its first fact; the footer gap comes from the frame column's `gap`, so no footer means no gap row
  (`Children` cannot say whether it is empty); the prompt's bar is the focus bar, shown only while focused.
- Step 2 (coder), b442d4b: `Fact` and `FactLine`, one text node of spans; empty facts dropped.
- Step 3 (coder), 43f0da7: `TextArea` `max_rows` and `footer`. `number_input/mod.rs` added to the step's
  files, since it builds a `TextField` too. Verified by test: with no footer there is no gap row, so an unused
  slot adds no in-flow node.
- Found in step 3: a bare Enter did not grow a growing area. The engine measured an Input's height with
  `text::lines`, which drops the empty line after a trailing newline, so the area scrolled to that line
  instead (the typed text went out of view) until a character was typed. With the lead's go-ahead, fixed in
  `tuidom/src/layout/mod.rs` by counting an Input's lines as `text::input_lines` does (84cabb6, with an
  engine test), plus a component test (0fba165). This also makes an empty Input measure one row instead of
  none; no existing test moved (workspace: all pass).
- Step 4 (coder), 208f0d7: tabs. Under `Bar` the focused tab's label is `--foreground` (the brief left it
  open; muted on `--muted` reads poorly). `Ring` tints from `--accent`/`--muted`.
- Step 5 (me), docs commit: guide (accent bar via `accent_bar()`, prompt as one `TextArea`, transcript and
  status lines through `FactLine`, `LabelTone::Faint` for separators, an empty-pane and a tabs section),
  components.md, glossary (`Fact Line`, accent bar, focus mark), FEATURES.
- Checks at the end: lint clean; `cargo test --workspace` all pass (components 473, engine lib 929).
- Open: `docs/code.md` (the code map, the lead's) needs `fact_line/`; the guide's sketches are not compiled
  by anything, only checked by hand against the exports.
