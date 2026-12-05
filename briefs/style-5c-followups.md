# Brief: follow-ups from the remade examples

Role: worker. Branch: `worktree-<name>` from `main`. Files it may touch: `tuidom-components/src/**` (text
input, text area, modal, fact line, segmented control, with tests), `tuidom-components/examples/showcase.rs`
and `tracker.rs` (only to use the new submit and fact parts where they hand-built them), `docs/look-and-feel.md`,
`docs/components.md`, `docs/GLOSSARY.md`, `docs/FEATURES.md`, this brief. The engine (`tuidom/`) only if a
submit needs it; message the lead (`main`) first.

## The symptom

Stage 5c of `plans/style.md`. Read the Findings of `briefs/done/style-5b-tracker.md` and
`briefs/done/style-5b-showcase.md`: both remakes hit the same gaps and each recorded where the guide
(`docs/look-and-feel.md`) didn't say what to do and what it chose.

At the end:
1. **Submit.** A `TextInput` submits on Enter and a `TextArea` can be told to submit on plain Enter while a
   modified Enter breaks a line (opencode's prompt). Note: the engine inserts `\n` for Enter whatever the
   modifiers, and the showcase prompt now does this through a wrapping box's `on_key_press` with
   `prevent_default`. A form in a `Modal` can submit from Enter in any of its fields, so the guide's `enter
   save` hint is true. Shape the API like the other components' callbacks. The showcase prompt and the
   tracker's new-task modal use it, and the tracker's hint becomes `enter create` (or what fits).
2. **Facts in parts.** A `Fact` can hold parts with their own tones, so a path `Engineering › Engine` draws its
   `›` faint. The tracker's summary uses it.
3. **The segmented control** clips its labels when shrunk (showcase findings); it should keep its width
   (`flex_shrink(0.0)` or what fits), with a test.
4. **The guide corrected** wherever the remakes found it silent: footer's left side, modal button order,
   empty-state hint wording, sidebar heading alignment, sidebar side, how a prompt sends, rows of groups on
   narrow screens, and any other item the two briefs list. Use what the examples chose unless it conflicts
   with the rest of the guide; record any change of mind.

## What a good answer looks like

Lint and workspace tests pass (`CLAUDE.md`), the examples' tests included. Tests read rendered cells or
callback calls: Enter submits a text input, plain Enter submits a submitting text area and alt+Enter breaks a
line, Enter in a modal's field submits the form, a faint part in a fact, a shrunk segmented control keeping
its labels. Never run the TUI or the examples.

## Steps

## Findings
