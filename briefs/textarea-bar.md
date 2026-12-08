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

Step 1 done (68169a9). `TextArea` takes `bar: BarShown` (`Focused` by default, or `Always`). It is built
inside `text_area/mod.rs` alone: an effect merges `accent_bar()` in `--ring` under the caller's `style` when
the prop is `Always`, the theme's fields draw the bar (`Surface::Flat` with `FocusMark::Bar`), and the area
is not disabled. That is enough because `bar_edge` already keeps the bar's column, as blanks, on an unfocused
flat field, with `PaddingBox` clipping; the comfortable area's `╹` follows from the border on its own. Under
other shapes the prop does nothing, since those fields have no bar to keep on. The caller's `style` still wins
over it. Tests: `an_area_that_always_shows_the_bar_draws_it_unfocused` (`┃` in `--ring` on rows 0 to 3
unfocused, `╹` on row 4, still there after focus and blur) and
`an_unfocused_area_draws_no_bar_by_default_or_while_disabled`.

Step 2 done (bf78975). In `docs/look-and-feel.md`, "The prompt box" says a prompt may keep its bar on with
`bar: BarShown::Always`, focus then shown by the cursor, and "A transcript" has a paragraph for a transcript
with a selection: the bar marks the selection (muted while the transcript is unfocused), and user messages
drop it and keep only the `--card` fill.

Lint is clean. Workspace tests: 1902 passed, 0 failed, 14 ignored.

### Docs to add

- `docs/components.md`: in the `TextArea` paragraph on `max_rows` and `footer` (around line 407), after
  "...shares the field's surface and its focus bar.", add: "That bar is the area's focus mark, shown while it
  has focus; `bar: BarShown::Always` keeps it on whether focused or not (not while disabled), as a prompt that
  is always where input goes may want, and focus then shows by the cursor. Under a theme whose fields draw no
  bar, it changes nothing."
- `docs/FEATURES.md`: under Inputs, after the `TextArea` `footer` line, add
  "- [x] `TextArea` `bar: BarShown::Always` keeps the accent bar on unfocused".
- `docs/GLOSSARY.md`: none. `BarShown` is one prop's type. If the lead wants an entry, it could follow
  Accent Bar: "**BarShown** — When a `TextArea` draws its accent bar: `Focused`, as its focus mark, or `Always`.
  See [the prompt box](look-and-feel.md#the-prompt-box)."
- `docs/code.md`: none. No file was added, and `BarShown` sits in `text_area/mod.rs`.
- `.plans/ISSUES.md`: both entries ("`TextArea`'s bar is only a focus mark" and "Guide: a transcript whose
  items are selectable") can be closed. claude-tui can drop its `accent_bar()` merge for `bar: BarShown::Always`.
