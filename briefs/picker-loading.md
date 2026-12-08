# Brief: `FilePicker` with a slow source selects its `loading…` row

Role: worker. Branch: `worktree-picker-loading` from `main`. Files it may touch:
`tuidom-components/src/file_picker/mod.rs`, `tuidom-components/src/file_picker/tests.rs`.

## The symptom

From `.plans/ISSUES.md` ("`FilePicker` with a slow source selects its `loading…` row"), found in
`claude-tui` with a `FileSource` that answers over the network. The root first shows a `loading…` node,
and the effect that selects the first node when none is selected selects it. When the listing replaces it,
`selected` names a node that no longer exists: no row carries the bar, the path line shows the root, and the
first Down lands on the second folder, since the tree counts from before the first row.

## The evidence

- The selecting effect: `tuidom-components/src/file_picker/mod.rs`, around line 165 (`effect` reading
  `nodes.first()` and setting `selected` only while it is `None`).
- The placeholder node: same file, around line 323 (`format!("{}\0loading", id(path))`).
- An existing test with a source that answers later: `file_picker/tests.rs`,
  `a_folder_from_a_source_that_answers_later_shows_loading_until_it_arrives` (around line 292), and its
  `remote()` helper.

## What was ruled out, and how

Nothing yet.

## What a good answer looks like

The placeholder is never selected, and a selection whose id has left `nodes` moves to a real row (the first
one, unless a nearer choice is clearly right). A test with a source that answers after a yield shows the
first folder carrying the bar once the listing arrives, and the first Down moving to the second folder. The
existing picker tests still pass, along with the workspace lint and tests from `CLAUDE.md`.

## Steps

1. `file_picker/mod.rs`: replace the selecting effect. A row is selectable when its id names a listed
   entry (in `entries`), so the `loading…` and `(reason)` rows never are. The effect keeps `selected` while
   its id is a row anywhere in `nodes`; otherwise it sets the first selectable top-level row, and leaves
   `selected` alone when there is none (so Backspace's selection of a folder whose parent is still loading
   survives until the parent arrives). Check: the existing picker tests pass.
2. `file_picker/tests.rs`: a test with `remote()`: after release, the path line shows `/srv/app` and the
   first row's fill differs from the second's; after one Down the path line shows `/srv/Cargo.toml` and the
   second row has the fill. Check: fails before step 1, passes after; workspace lint and tests.

Two small steps, one of them a test: I build them myself rather than start a coder.

## Findings
