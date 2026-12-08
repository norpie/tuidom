# Plan

The milestones, each with what it needs first and the check that ends it. `README.md` describes the design they
build; a milestone with stages has its own file here (`<id>.md`), and `../STATUS.md` shows where each stands.

## `style`: the native style

- **For**: a default look for `tuidom-components` taken from opencode and the user's dataverse TUI (near-black
  base, flat fills, one purple accent, a thin accent bar on the left of inputs and selected rows), and a guide
  on making things look good with it.
- **Exit**: `Theme::dark()` is the native style, the components draw with it, `docs/` has the guide, and the
  showcase and tracker examples are remade in it, layout and patterns included.
- **State**: active.
- **Needs**: none.
- **Optional**: none.

## `vim`: vim mode for the text area, and copy-on-select

- **For**: an opt-in vim mode for `TextArea`, a document option to copy the text selection when a drag ends,
  and an OSC 52 clipboard in the engine for both.
- **Exit**: the decisions in `plans/vim.md` hold in tests, with docs and a showcase entry.
- **State**: closed.
- **Done**: OSC 52 clipboard and document copy-on-select in the engine, and `TextArea`'s opt-in vim mode
  (modes, counts, operators, undo, yanks to the clipboard) with a showcase entry; the user tried it 2026-12-08.
- **Needs**: none.
- **Optional**: none.

## `scroll`: keeping place in growing scroll views

- **For**: scroll anchoring for content changing above the view, a measured virtual list that takes items
  inserted before its window, and `Table`/`List` reporting the end of their view, as `claude-tui`'s transcript
  and paged git log need.
- **Exit**: the three tests in `plans/scroll.md`'s decisions hold, with docs.
- **State**: closed.
- **Done**: `scroll_anchor` in the engine, `VirtualList::key` keeping items, measurements and the row
  through insertions before the window, and `on_reach_end` on `List` and `Table`; offset zero holds nothing.
- **Needs**: none.
- **Optional**: none.
