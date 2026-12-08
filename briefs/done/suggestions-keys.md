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

Decisions, taken before the steps (the brief left them open):

- Keys: a `SuggestionKeys` type in `keys.rs` with `up`, `down`, `choose`, `dismiss`, each a
  `Vec<KeyBinding>`, default Up, Down, Enter, Escape. Matched with `keys::matches` (exact modifiers, a
  `Char` binding ignores Shift). Resolved like `ListKeys`: the `keys` prop, else a provided
  `SuggestionKeys` context, else the default; read when it mounts. A key bound to `choose` with no
  highlight is left to the input (so Tab with no match still moves focus).
- Highlight: `#[prop(default)] highlight: Option<Signal<Option<usize>>>`, holding an index into `items`
  (as `on_choose` does), `None` for no highlight. The component writes it when the highlight moves (keys,
  pointer, the reset on a query change) and follows it when the app writes it; an index not among the
  enabled matches shows no highlight. On mount a bound value naming an enabled match is kept rather than
  reset to the first match. Internally the list keeps its shown-row index; three effects sync the two
  (reset on `shown` change; local -> bound; bound -> local, reading `order` untracked), each writing only
  when the value differs.
- Hints: one switch, a `Hints` enum on `Suggestions` (in `suggestions/mod.rs`, exported):
  `Shortcuts` (default; right-aligned as now, not searched) and `Descriptions` (a left-aligned column, and
  searched as a weaker tier after every label match). One flag rather than a rule, since nothing in a
  hint's text reliably says which it is, and a description is what one searches.
- Hint ranking: `fuzzy::rank_with_hints(query, items: (&str, &str))`: label matches by tier first, then
  items whose label does not match but whose hint matches at `Tier::Prefix` or `Tier::WordStart`, by tier,
  each tier in item order. Weaker hint tiers are dropped: on a 300-character description a scattered or
  initials match fits almost any short query.
- Width: `Suggestions` gets `#[prop(default)] max_width: Option<u16>`; the list is never wider than the
  screen, nor than `max_width` when given. The screen width comes from `doc.screen_rect(doc.root())`, read
  in a derived that also reads `anchor.screen_rect()` (so it fills in after the first layout), and kept by
  a `doc.on_resize` listener removed on cleanup. Popover's `Below` already shifts the list into the screen
  along x when it fits.
- `ListBody` gets `#[prop(default)] max_width: Option<u16>` (total columns, frame included) and
  `#[prop(default)] detail_align: DetailAlign` (`Right` default, `Left`). Past `max_width`, the label column
  is cut to what is left after the frame and scrollbar column, and the detail column to what the label
  column leaves; a cut string ends in `…`. Combobox, CommandPalette, Select, Menu and MenuBar pass neither,
  so they look the same.
- One row: every row's detail is drawn on one line: its line breaks, with the whitespace around them,
  become one space, in `ListBody` and `list_width` (plainly better for every list; nothing passes a
  multi-line detail on purpose).
- Suggestions also put two spaces between a label and its hint, as `menu::rows` does; today they touch.

1. `SuggestionKeys` and the `keys` prop. Files: `tuidom-components/src/keys.rs` (the type, its Default and a
   `pub(crate) fn resolve_suggestion_keys`), `tuidom-components/src/suggestions/mod.rs`,
   `tuidom-components/src/suggestions/tests.rs`, `tuidom-components/src/lib.rs` (export). Check: tests
   that Tab bound to choose picks and keeps focus in the input, Ctrl-n/Ctrl-p bound to down/up move the
   highlight, the default keys still work (existing tests), and Tab with nothing matched moves focus on;
   lint and `cargo test -p tuidom-components` pass.
2. The bindable highlight. Files: `suggestions/mod.rs`, `suggestions/tests.rs`. Check: tests that the bound
   signal follows Down and the query reset (as an `items` index), that the app writing it moves the drawn
   highlight and Enter chooses that item, that an initial bound value naming a match is kept, and that
   writing an index that is not a match leaves Enter to the input; lint and crate tests pass.
3. `fuzzy::rank_with_hints`. Files: `tuidom-components/src/fuzzy.rs`, `tuidom-components/src/fuzzy/tests.rs`.
   Check: unit tests that a label match of any tier ranks above every hint match, a hint word-start match
   is found, a hint scattered match is not, and an empty query keeps item order; lint and crate tests pass.
4. `ListBody`: `max_width`, `detail_align`, cutting with `…`, one-row details. Files:
   `tuidom-components/src/popup_list/mod.rs`, `tuidom-components/src/popup_list/tests.rs`. Check: tests
   for a left-aligned detail column starting at one column across rows, a `max_width` list whose rows end
   inside it with the cut detail ending in `…`, a detail with a newline drawn on one row; the existing
   popup_list, combobox, command_palette, select, menu, menu_bar and filtered_list tests pass unchanged.
5. `Hints` and the width limit on `Suggestions`. Files: `suggestions/mod.rs`, `suggestions/tests.rs`,
   `lib.rs` (export). Check: the issue's test (three items with hints of 5, 40 and 300 characters on an
   80-column screen with `Hints::Descriptions`: the hints start at one column and every row ends inside the
   screen, the long one ending in `…`); `max_width` caps it narrower; a description word finds an item in
   `Descriptions` and not in `Shortcuts`; a resize narrows the list. Then the full workspace lint and tests
   from `CLAUDE.md`.

Built by a `coder`: five steps write code, and the rule sends three or more to one.

## Findings

- Step 1 (1a7ced9): `SuggestionKeys` and the `keys` prop. Matching now goes through `keys::matches`, so a
  `Char` binding ignores Shift as in `ListKeys`; the old code ignored every press with a modifier, and
  the defaults (no `Char` keys) behave as before. The fixture gained a focusable box after the input so
  Tab with nothing matched has somewhere to go. Crate tests pass (549 unit), lint clean.
- Step 2 (9249d74): the bindable `highlight`. The list keeps a shown-row index (`row`) for `ListBody`
  and syncs it with the bound item index through three effects. A `foreign` state remembers an app
  write naming no enabled match, so the row-to-bound effect does not overwrite it with `None`: the
  app's value stays as written and only the drawn highlight goes blank. 553 unit tests pass, lint clean.
- Found on the way (for the lead, `tuidom-ui`): `order.with(|o| shown.with(..))` inside an effect, where
  `shown` is a derived reading `order`, hangs (no error, no panic): every suggestions test hung. Reading
  `order.get()` first avoids it. A derived recomputing inside another derived's `with` deadlocks on its
  lock; worth a line in `docs/reactive-ui.md` or a fix in the runtime.
- Step 3 (a242a52): `fuzzy::rank_with_hints`, with five ranking tests, plus a test that the pointer
  writes the bound highlight (it did already). 558 unit tests pass, lint clean.
- Step 4 (162541f): `ListBody` takes `max_width` and `detail_align`; labels and details are drawn on one
  line and cut with `…` past their column. Other lists pass neither and their tests pass unchanged.
  561 unit tests pass, lint clean. `DetailAlign::Left` carries an `allow(dead_code)` until step 5.
- Step 5 (1d1f1a9): `Hints` (`Shortcuts` default, `Descriptions`) and `max_width` on `Suggestions`; the
  list is never wider than the screen (from a resize listener, falling back to the root's rect). A hint
  is now drawn two spaces after its label; before, the two touched. The issue's test (hints of 5, 40 and
  300 characters on 80 columns) is `suggestions/tests.rs`. The coder rebased onto main (56eee0c's
  `derived: PartialEq`) with no change needed.
- Look of the other popup lists: unchanged. Only the one-row rule (line breaks in a label or detail
  drawn as a space) reaches Combobox, CommandPalette, Select, Menu and MenuBar, and none passes a
  multi-line text today.

### Docs to add

`docs/components.md`, in the `Suggestions` paragraph (after "Opening and closing are the app's,
through `open`:" and its example), add:

> The keys are `SuggestionKeys`, bound like `ListKeys`: `keys` on one list, or one provided as
> context for a subtree. Each of `up`, `down`, `choose` and `dismiss` takes any number of keys, so
> Tab can choose and Ctrl-n and Ctrl-p move; a `choose` key with nothing highlighted is left to the
> input, so Tab still moves focus on when nothing matches. `highlight` binds the highlighted item, as
> its index in `items`, for an app that acts on it itself: the list writes it as the highlight moves
> and follows the app's writes. A hint is a shortcut unless `hints: Hints::Descriptions` says it
> describes the item: a description starts at one column after the labels, and a word from it finds
> the item, ranked after every label match by `fuzzy::rank_with_hints`. The list is never wider than
> the screen, or `max_width`; a hint that does not fit is cut and ends in `…`, and every row is one
> line.

And change "For a list of its own, an app can rank with `fuzzy::rank`, the ranking all three share."
to "For a list of its own, an app can rank with `fuzzy::rank`, the ranking all three share, or
`fuzzy::rank_with_hints` to search a second, weaker field."

`docs/GLOSSARY.md`, replace the **Suggestions** entry's second sentence with: "The input keeps focus;
while the list is open, the keys `SuggestionKeys` binds (Up, Down, Enter and Escape unless rebound) are
the list's." And add after it:

> **SuggestionKeys** — The keys a `Suggestions` list takes from its input while open: up, down, choose
> and dismiss, each bound to any number of keys, provided as context or passed as `keys`. See
> [containers](components.md#containers).

`docs/FEATURES.md`, under the `Suggestions` item, add:

```
  - [x] `Suggestions` keys rebindable with `SuggestionKeys`, and its highlight bindable as a signal
  - [x] `Suggestions` hints as descriptions: a left-aligned column, searched after the labels
        (`fuzzy::rank_with_hints`)
  - [x] Popup list rows kept to one line, and `Suggestions` cut to the screen or `max_width` with `…`
```

`docs/code.md`: `keys.rs` now also holds `SuggestionKeys`; `fuzzy.rs` has `rank_with_hints`;
`popup_list` has `DetailAlign` and the width cut (`cut`, `one_line`).
