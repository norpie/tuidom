# Brief: `FilePicker`: an outside selection, entry detail, refresh, and a root Backspace stays in

Role: worker. Branch: `worktree-picker-api` from `main`. Files it may touch:
`tuidom-components/src/file_picker/`, `tuidom-components/src/lib.rs` (exports), and `tuidom-components/src/tree/`
only if skipping non-entry rows needs a hook there (say so in Findings).

Shared files: `docs/components.md`, `docs/GLOSSARY.md`, `docs/FEATURES.md` and `docs/code.md` are the lead's
while several workers run. Don't edit them; write the text you'd add or change into Findings under
"Docs to add", and the lead puts it in on landing.

## The symptom

From `.plans/ISSUES.md`, "`FilePicker`'s selection is private, its entries have no detail, and it can't
refresh" (found in `claude-tui`, `~/repos/claude`). Read that entry in full. The user chose (2026-12-08) to do
all of it:

- the selection as a signal the app may read and write (a `selected` prop), or `on_select` with the path;
  prefer the signal, as `List`, `Table` and `Tree` take one;
- a muted detail per entry (a field on `FileEntry`, such as a git branch), drawn after the name;
- a way to re-read a folder that keeps the tree's expansion and selection (a `refresh(path)` handle or a
  revision prop; pick one and say why), which also retries a listing that failed;
- an option to keep Backspace from moving above `root`.

Also, left open by `briefs/done/picker-loading.md`: Down can still move onto a nested `loading…` or
`(reason)` row inside an opened folder. Make those rows unselectable by the keys too, if it can be done
without a change to `Tree` that other components would notice; otherwise record what it would take.

## The evidence

- `tuidom-components/src/file_picker/mod.rs` and `tests.rs`; `briefs/done/picker-loading.md` for how the
  selecting effect works now, and its trap: `Derived::with` holds the runtime lock for its closure, so never
  read a signal or derived inside another's `with`.
- `FileSource`/`FileEntry` are public API; adding a field to `FileEntry` breaks callers that build it with a
  struct literal. Prefer a constructor or `#[non_exhaustive]`-safe shape and say what you chose.

## What was ruled out, and how

Nothing yet.

## What a good answer looks like

Tests: an app writes `selected` and the picker shows that row (and its path line); a key move is seen in the
signal; an entry's detail is drawn muted after its name; a refresh of an opened folder shows a newly listed
child with the expansion and selection kept, and a failed listing retried shows its entries; with the option
on, Backspace at `root` does nothing. The workspace lint and tests from `CLAUDE.md` pass.

## Steps

## Findings
