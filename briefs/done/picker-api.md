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

Branch `worktree-agent-aa93cd8c81bf3fe3e` (the brief's `worktree-picker-api` name is this worktree's). The lead
gave this brief `tuidom-components/src/tree/` too (16:45), for `TreeNode.detail` and its drawing only.
Every step ends with the workspace lint and tests from `CLAUDE.md` passing, and is one commit.
Trap from `briefs/done/picker-loading.md`: never read a signal or derived inside another's `with`.

1. **Tree detail** (`tree/mod.rs`, `tree/tests.rs`). `TreeNode` gets `pub detail: String` (empty means
   none, documented), set by a `.detail(impl Into<String>)` builder; `TreeNode::new` leaves it empty. `Row`
   carries it; a row with a detail draws `text(format!("  {}", detail))` in `marker()` (muted) right after
   the label, before the `loading…` text. Tree doc gains one sentence. Test: a tree with a node with a
   detail shows `name  detail` on its row, and the detail's cells have `--muted-foreground`'s fg, unlike
   the label's (compare the fg of a label cell with a detail cell on an unselected row).
2. **Entry detail and failed folders** (`file_picker/mod.rs`, `file_picker/tests.rs`). `FileEntry` becomes
   `#[non_exhaustive]` with a new `pub detail: String` (empty means none), built by
   `FileEntry::new(name, path, dir)` and a `.detail(..)` builder; `read` and the tests use them. In
   `nodes()`, each entry's node takes `.detail(entry.detail)`. A folder whose listing is `Read(Err(reason))`
   becomes a leaf (no children, not expandable) whose detail is its own detail and `(reason)` joined by two
   spaces (just `(reason)` when it has none), so no nested non-entry row exists for the keys to land on.
   The root-level `loading…` and `(reason)` rows stay. In the selecting effect, a `current` whose id
   contains `\0` (a placeholder; paths hold no NUL) is not kept, and is set to `None` when there is no real
   first row. Update `FilePicker`'s doc (a folder that cannot be read shows why beside its name). Tests: an
   entry's detail is drawn after its name, muted; the existing async test now expects row `▸ app/` to read
   `  app/  (permission denied)` after Right and Down not to move past the last row onto anything else;
   `a_folder_that_cannot_be_read_says_why` still shows `  (not found)`, and after Home the row is not
   filled (`filled_at` can't compare with a second row: compare its bg with an empty cell's bg on the row
   below instead).
3. **`selected` prop** (`file_picker/mod.rs`, `file_picker/tests.rs`). `#[prop(default)] selected:
   Option<Signal<Option<PathBuf>>>`. The internal id signal stays and is what the Tree gets. Created in this
   order, before the selecting effect: (a) inward effect: reads the app signal; when it is `Some(p)` and
   `id(p)` differs from the internal id (read untracked), expand every ancestor of `p` strictly below `at`
   (insert its id into `expanded`, `load` it) and set the internal id to `Some(id(p))`; on `None`, set the
   internal one to `None`. Then the selecting effect, which also keeps `current` while some ancestor of it
   strictly below `at` has a listing `Loading` (read `listings` in its own `with`, not nested). Then (b)
   outward effect: reads the internal id and `entries` (one after the other), and sets the app signal to
   the entry's path, or `PathBuf::from(id)` for an id not in `entries` that has no `\0`, or `None`.
   (`Signal::set` skips equal values, so the two effects settle.) Doc: the app may read and write it; a
   written path under the root opens the folders above it; one that is not shown (outside the root,
   hidden by `.`, or not listed) moves the selection to the first row. Tests: an app writes
   `Some(project/src/main.rs)` and the tree shows `▾ src/`, the `main.rs` row filled and the path line
   showing that path; a Down from the first row is seen in the signal as `project/src`; a fixture
   variant passing `selected` (add a parameter or a second fixture fn).
4. **Refresh handle** (`file_picker/mod.rs`, `file_picker/tests.rs`, `lib.rs` exports).
   `pub struct FilePickerRef { slot: Signal<Option<Reload>> }`, `Clone + Copy + PartialEq`, `Default`
   = `file_picker_ref()`; `Reload(Arc<dyn Fn(&Path) + Send + Sync>)` compares by `Arc::ptr_eq`.
   `pub fn file_picker_ref() -> FilePickerRef`; `FilePickerRef::refresh(&self, folder: &Path)` reads the
   slot untracked and calls it; nothing while no picker holds the ref. Prop `#[prop(default)] handle:
   Option<FilePickerRef>`; an effect fills the given ref's slot, and `on_cleanup` empties it (only if it
   still holds this picker's reload; ignore a disposed slot). Split `load`: a `fetch(path)` that asks the
   source and stores the result, with a per-path generation (a `state(HashMap<PathBuf, u64>)`) so only the
   newest request's answer is stored; `load` inserts `Loading` and fetches only for an unread folder;
   `refresh` fetches a folder that has a listing (any state) and does nothing for one never asked for.
   While a refresh is out the old listing stays shown. `expanded` and `selected` are not touched; a
   selection whose row left falls to the selecting effect. Doc: why a handle (re-reads one folder, so a
   remote source isn't asked for every folder read, and a failed one is retried by name). Tests (with
   `LocalFiles` and `Scratch`): open `src`, select `main.rs`, write `src/lib.rs`, refresh `src`: rows show
   `lib.rs` and `main.rs` under `▾ src/`, `main.rs` still filled; a root `missing` shows `(not found)`,
   create it with a file, refresh it: the file is listed and selected.
5. **Backspace option** (`file_picker/mod.rs`, `file_picker/tests.rs`). `#[prop(default)] keep_root:
   bool`: with it on, Backspace leaves the root as it is and is not consumed (no `prevent_default` or
   `stop_propagation`), so the app's own handler sees it. Doc line. Test: with it on, Backspace leaves the
   rows and the path line as they were.

Five steps that write code: a `coder` builds them, one at a time, on this branch.

## Findings

- Step 1 (537251b): `TreeNode.detail`, drawn muted after the label. Step 2 (0266b28): `FileEntry` is
  `#[non_exhaustive]` with `new` and `.detail()`; a folder that fails to list is a leaf with `(reason)` as
  its detail, so no nested non-entry row exists and no Tree hook for unselectable rows was needed. The
  selecting effect reads `selected` untracked (tracking it broke Backspace's left-open selection), so Home
  landing on a root placeholder needed a second effect that sets a `\0` id to `None`.
- Step 3 (1facf38, fix 9606c2c): `selected: Option<Signal<Option<PathBuf>>>`, passed as `Some(signal)` like
  `marked`; the internal id signal is `chosen`. The coder kept the selecting effect reading `chosen`
  untracked, which left an app write of a path not shown unmoved after mount. Cause: with `chosen`
  tracked, `up` set `chosen` before `at`, so the effect saw the left folder under the old root (where it
  is no row) and moved to the first row. Fixed by tracking `chosen` and making `up`'s three writes one
  `batch`; test `a_path_outside_the_root_written_later_moves_the_selection_to_the_first_row` fails
  without it.
- Step 4 (`feat(components): let the app refresh one folder of a file picker`): a handle, not a revision
  prop, because it re-reads one named folder: a remote source isn't asked again for every folder read, and
  a failed folder is retried by name. `FilePickerRef`/`file_picker_ref()`, prop `handle`, `refresh(&Path)`.
  The old listing stays shown while a refresh is out; a per-path generation keeps only the newest answer
  (refreshing a folder still loading supersedes the first request). That guard has no test.
- Step 5 (`feat(components): let a file picker keep backspace from leaving its root`): `keep_root: bool`;
  with it, Backspace is not consumed, so an app's own handler sees it. Done by the worker, not the coder.
- Not tested: the pending-ancestor rule (a written path kept while a folder above it is loading).
- Breaking for callers: `FileEntry` is `#[non_exhaustive]`; `claude-tui`'s `start_ui.rs` builds it with a
  struct literal and must use `FileEntry::new(name, path, dir).detail(branch)`.

### Docs to add

- `docs/components.md`, FilePicker (data section): "An entry may carry a `detail`, drawn muted after its
  name (a folder's git branch, a file's size); build entries with `FileEntry::new(name, path, dir)` and
  `.detail(..)`, since `FileEntry` is `#[non_exhaustive]`. A folder that cannot be read shows why beside its
  name, as a leaf. Given `selected: Some(signal)`, the app reads and writes the selected path; a path
  written under the root opens the folders above it, one not shown moves the selection to the first row.
  Given `handle: Some(file_picker_ref())`, `handle.refresh(folder)` re-reads one folder the picker has read,
  keeping what is open and selected, which also retries a folder that failed. `keep_root: true` leaves the
  root fixed and passes Backspace on."
- `docs/components.md`, Tree: "A node's `detail` (`TreeNode::detail`) is drawn muted after its label."
- `docs/GLOSSARY.md`, under Components, after FileSource: "**FilePickerRef** — A handle to a mounted
  `FilePicker`, made with `file_picker_ref()` and passed as `handle`, whose `refresh(folder)` reads one
  folder again. See [data](components.md#data)."
- `docs/FEATURES.md`: FilePicker: selection signal, entry detail, refresh handle, keep_root; Tree: node
  detail.
- `docs/code.md`: `file_picker/mod.rs` also holds `FilePickerRef`.
- `.plans/ISSUES.md`: the "`FilePicker`'s selection is private..." entry can be marked fixed.
