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

## Findings
