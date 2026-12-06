# Brief: an OSC 52 clipboard write and an end-of-drag event for Inputs

Role: worker. Branch: `worktree-vim-1-engine` from `main`. Files it may touch: `tuidom/` (sources, tests,
`Cargo.toml` if a dependency is needed), `Cargo.lock`, `docs/focus-and-selection.md`, `docs/events.md`,
`docs/rendering.md`, `docs/GLOSSARY.md`, `docs/FEATURES.md`, `docs/code.md`, this brief.

Plan: `plans/vim.md`, stage 1. Stage 2 (`briefs/vim-2-textarea.md`) builds on both items; it runs at the
same time in `tuidom-components/`, so leave that crate alone.

## The symptom

Two things have to exist:

1. **`doc.copy_to_clipboard(text)`**: puts `text` on the system clipboard by OSC 52
   (`ESC ] 52 ; c ; <base64> BEL`), emitted with the next flush, the way `doc.bell()` is
   (`document/mod.rs` `bell`, `take_pending_bell`, and its uses in `render/mod.rs` and `headless.rs`). It
   schedules a frame. Several calls before a flush: the last one wins. tmux passes OSC 52 on with
   `set-clipboard on` and needs no DCS wrapping; say so in the docs rather than wrapping.
2. **An event at the end of a drag inside an Input**: today `on_selection_end` fires only for document text
   (`docs/focus-and-selection.md`, "Acting on a finished selection"), and a drag in an Input, which selects
   in the input's own value, ends in nothing. Add one that fires once when such a drag is released with a
   non-empty selection, targeting the Input, with the selected byte range. Name it and decide whether it
   bubbles by the conventions of the existing events (`document/events.rs`, `event/mod.rs`). The component
   layer will use it for copy-on-select.

The docs currently say the engine has no clipboard on purpose. Rewrite that section: the engine now writes
the clipboard (it does not read it), and keybinds stay the app's.

## The evidence

- `docs/focus-and-selection.md` lines ~273-290 and ~425-450.
- `tuidom/src/document/selection.rs`, `document/events.rs` (`on_selection_end`), `document/input.rs`.
- `headless.rs` flushes into `flush_output`, so a test can look for the OSC 52 bytes there.
- No `base64` crate is in `Cargo.lock`; a small encoder in-crate or a dependency is your call.

## What a good answer looks like

Tests in-crate: the OSC 52 sequence with the right base64 appears in one headless flush and not the next;
the last of several calls wins; the call wakes the render task. A simulated drag inside an Input fires the
new event once on release with the range; a click without a drag, an empty selection, keyboard extension and
a document-text drag fire none. Lint and the full tests pass. Glossary entries for both, linking the guides.

## Steps

1. **Clipboard write.** `Document::copy_to_clipboard(text: impl Into<String>)` stores the text in a
   `pending_clipboard: Mutex<Option<String>>` on `DocumentInner` (last call wins) and calls `request_frame`.
   The flushes take an `Outbound { bell, clipboard }` in place of `bell: bool`, claimed by one
   `take_outbound()`, and write the bell then `ESC ] 52 ; c ; <base64> BEL` ahead of the synchronized update.
   Base64 is a small in-crate encoder (no dependency). Files: `tuidom/src/document/mod.rs`, `inner.rs`,
   `render/mod.rs`, `render/terminal.rs`, `headless.rs`, `document/tests.rs`. Check: headless tests (the
   sequence with the right base64 in one flush and not the next; last call wins; encoder against RFC 4648
   vectors) and an async test that the call wakes the render task.
2. **Input selection end.** `InputSelectionEndEvent { selection: Range<usize>, text: String, x, y, modifiers }`,
   targeted at the Input and bubbling like `on_input`, registered with `Document::on_input_selection_end(node,
   handler)`. Dispatched in `runtime_event.rs` on the release of a `PendingSelection::Input` drag, after the
   mouse up, when `input_selection(node)` is non-empty. Files: `tuidom/src/event/mod.rs`,
   `document/events.rs`, `runtime_event.rs`, `lib.rs` if re-exports are listed, `headless.rs` tests. Check:
   a drag fires once on release with the range and text; a click, a drag back to an empty selection,
   shift-arrow extension and a document-text drag fire none; bubbles to an ancestor.
3. **Docs.** Rewrite the clipboard section of `docs/focus-and-selection.md` (the engine writes, never reads;
   keybinds stay the app's; tmux needs `set-clipboard on`), add the event there and in `docs/events.md`,
   OSC 52 in `docs/rendering.md` next to the bell, glossary entries for both, `FEATURES.md`, `code.md`.
   Check: lint and the full tests.

Who builds: I do. Two steps write code, each small and tied to code I have already read; a coder would cost
more handoff than it saves.

## Findings
