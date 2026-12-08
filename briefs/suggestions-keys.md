# Brief: `Suggestions`: rebindable keys, a shared highlight, hint ranking and layout

Role: worker. Branch: `worktree-suggestions-keys` from `main`. Files it may touch: `tuidom-components/src/suggestions/`, `tuidom-components/src/popup_list/`, `tuidom-components/src/fuzzy.rs`, `tuidom-components/src/fuzzy/`, `tuidom-components/src/menu/` (only `MenuItem` if it needs a field), `tuidom-components/src/keys.rs` (only to add a type), `tuidom-components/src/lib.rs` (exports).

Shared files: `docs/components.md`, `docs/GLOSSARY.md`, `docs/FEATURES.md` and `docs/code.md` are the lead's
while several workers run. Don't edit them; write the text you'd add or change into Findings under
"Docs to add", and the lead puts it in on landing. A `pub use` line in `tuidom-components/src/lib.rs` is
fine; the lead resolves those at rebase.

## The symptom

From `.plans/ISSUES.md`, "`Suggestions` keeps its highlight to itself and takes only Up, Down, Enter and Escape", and the entry "`Suggestions` right-aligns long hints and has no width limit" (found in `claude-tui`, `~/repos/claude`). Read that entry in full.

The user chose (2026-12-08) to do all of both entries: a key map for the moves and choose action (shaped like `ListKeys`, so Tab can choose and Ctrl-n/p move), the highlight as a signal the app may read and write, ranking the hint as a weaker tier after the label, a left-aligned hint column for descriptions (decide the switch: a flag or a rule), a maximum width (the screen, or a prop) with the hint cut with `…`, and hints kept to one row. `popup_list` is shared with `Combobox` and `CommandPalette`; keep their look unchanged unless the change is plainly better for them too, and say so.

## The evidence

See the issue entry, and the component's sources and tests under the paths above.

## What was ruled out, and how

Nothing yet.

## What a good answer looks like

Tests for each part, including the one in the hint-layout entry: three items with hints of 5, 40 and 300 characters on an 80-column screen; the hints start at one column and the list ends inside the screen. Existing Combobox, CommandPalette and Suggestions tests pass. The workspace lint and tests from `CLAUDE.md` pass.

## Steps

## Findings
