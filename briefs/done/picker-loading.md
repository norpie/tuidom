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

- Fixed in `file_picker/mod.rs`: the selecting effect now picks the first top-level row whose id is a
  listed entry, whenever `selected` is `None` or names no row in `nodes` (searched at any depth by
  `shows`). The `loading…` and `(reason)` rows are in no listing, so neither is selected; the root error
  row of `a_folder_that_cannot_be_read_says_why` is now left unselected, and Enter still picks nothing.
  With no real row, `selected` is left as it is: Backspace's selection of the folder it left survives a
  parent still loading.
- The same rule moves the selection when `.` hides the selected name, which used to leave it on a hidden
  row with no bar.
- Tests: `the_first_row_is_selected_once_a_listing_replaces_loading` (failed before the fix with the path
  line showing `/srv`) and `hiding_the_selected_name_moves_the_selection_to_the_first_row`. Selection is
  told by the row's background against an unselected row's, since `filled()` draws no bar.
- A trap met on the way: the first version read `entries.with` inside `nodes.with` and the async listing
  test hung. `Derived::with` holds the reactive runtime's read lock for its closure
  (`tuidom-ui/src/runtime/computed.rs`, "the closure must not touch any signal"); a nested read while the
  listing task waits to write deadlocks. The effect now reads the two one after the other.
- Not changed: Down can still move onto a nested `loading…` or `(reason)` row inside an opened folder; the
  tree treats them as rows. Left for the brief's owner to decide.
