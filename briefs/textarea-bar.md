# Brief: `TextArea`: a bar that stays on, and the transcript rule in the guide

Role: worker. Branch: `worktree-textarea-bar` from `main`. Files it may touch: `tuidom-components/src/text_area/`, `docs/look-and-feel.md`.

Shared files: `docs/components.md`, `docs/GLOSSARY.md`, `docs/FEATURES.md` and `docs/code.md` are the lead's
while several workers run. Don't edit them; write the text you'd add or change into Findings under
"Docs to add", and the lead puts it in on landing. A `pub use` line in `tuidom-components/src/lib.rs` is
fine; the lead resolves those at rebase.

## The symptom

From `.plans/ISSUES.md`, "`TextArea`'s bar is only a focus mark", and the entry "Guide: a transcript whose items are selectable" (found in `claude-tui`, `~/repos/claude`). Read that entry in full.

The user decided (2026-12-08): `TextArea` gets a prop to keep its accent bar on whether focused or not (named like `bar: Always`; pick the type and its default), with focus then shown by the cursor; and `docs/look-and-feel.md` gains a line on transcripts with a selection: the accent bar marks the selection, and user messages are set apart by the `--card` fill alone. Also say in the guide that a prompt may keep its bar on, pointing at the prop.

## The evidence

See the issue entry, and the component's sources and tests under the paths above.

## What was ruled out, and how

Nothing yet.

## What a good answer looks like

A test that the bar is drawn on an unfocused area with the prop set and not without it; vim mode and the existing text area tests pass. The workspace lint and tests from `CLAUDE.md` pass.

## Steps

1. `TextArea` gets `bar: BarShown` (`Focused`, the default, or `Always`), in `tuidom-components/src/text_area/mod.rs`,
   exported from `lib.rs`. With `Always`, on a theme whose fields draw the bar (flat surface, `FocusMark::Bar`), the
   area's frame keeps `accent_bar()` in `--ring` whether focused or not; the bar's column already exists unfocused
   (`bar_edge` draws blanks there), so only the border and its color are merged over the frame, inside
   `text_area/`, leaving `field.rs` and `text_input/` alone. A disabled area draws no bar. Under other shapes the prop
   changes nothing, since those fields have no bar. Tests in `text_area/tests.rs`: unfocused with `Always` shows `┃`
   in `--ring` down the area and `╹` at the half row; unfocused without it shows blanks; with `Always` disabled,
   blanks. Check: the workspace lint and tests.
2. `docs/look-and-feel.md`: under "The prompt box", that a prompt may keep its bar on with `bar: BarShown::Always`,
   focus then shown by the cursor; under "A transcript", a line for a transcript with a selection: the bar marks
   the selection, and user messages are set apart by the `--card` fill alone. Check: read through; no code.
3. Findings: "Docs to add" for `components.md`, `GLOSSARY.md` (none expected), `FEATURES.md`, `code.md`.

Builder: me. One step writes code, so it stays with the worker.

## Findings
