# Brief: an OSC 52 clipboard write and copy-on-select for the document selection

Role: worker. Branch: `worktree-vim-1-engine` from `main`. Files it may touch: `tuidom/` (sources, tests,
`Cargo.toml` if a dependency is needed), `Cargo.lock`, `docs/focus-and-selection.md`, `docs/events.md`,
`docs/rendering.md`, `docs/GLOSSARY.md`, `docs/FEATURES.md`, `docs/code.md`, this brief; since the
scope change (lead, 12-06 19:40) also `tuidom-ui/src/app/` and `docs/reactive-ui.md`.

Plan: `plans/vim.md`, stage 1. Stage 2 (`briefs/done/vim-2-textarea.md`) builds on both items; it runs at the
same time in `tuidom-components/`, so leave that crate alone.

## The symptom

Two things have to exist:

1. **`doc.copy_to_clipboard(text)`**: puts `text` on the system clipboard by OSC 52
   (`ESC ] 52 ; c ; <base64> BEL`), emitted with the next flush, the way `doc.bell()` is
   (`document/mod.rs` `bell`, `take_pending_bell`, and its uses in `render/mod.rs` and `headless.rs`). It
   schedules a frame. Several calls before a flush: the last one wins. tmux passes OSC 52 on with
   `set-clipboard on` and needs no DCS wrapping; say so in the docs rather than wrapping.
2. **Copy-on-select for the document selection** (scope change from the user via the lead, 12-06; was an
   Input drag-end event, now dropped, `plans/vim.md` decision 6): a document setting, off by default, that
   copies the document text selection with `copy_to_clipboard` when a selection drag ends, at the moment
   `on_selection_end` fires. Drags inside an Input are not covered. `tuidom-ui`'s `App` exposes it as a
   builder option.

The docs currently say the engine has no clipboard on purpose. Rewrite that section: the engine now writes
the clipboard (it does not read it), and keybinds stay the app's.

## The evidence

- `docs/focus-and-selection.md` lines ~273-290 and ~425-450.
- `tuidom/src/document/selection.rs`, `document/events.rs` (`on_selection_end`), `document/input.rs`.
- `headless.rs` flushes into `flush_output`, so a test can look for the OSC 52 bytes there.
- No `base64` crate is in `Cargo.lock`; a small encoder in-crate or a dependency is your call.

## What a good answer looks like

Tests in-crate: the OSC 52 sequence with the right base64 appears in one headless flush and not the next;
the last of several calls wins; the call wakes the render task. With copy-on-select on, a document drag
release puts the selection's OSC 52 sequence in the flush; off, nothing; a click without a drag, nothing. Lint and the full tests pass. Glossary entries for both, linking the guides.

## Steps

1. **Clipboard write.** `Document::copy_to_clipboard(text: impl Into<String>)` stores the text in a
   `pending_clipboard: Mutex<Option<String>>` on `DocumentInner` (last call wins) and calls `request_frame`.
   The flushes take an `Outbound { bell, clipboard }` in place of `bell: bool`, claimed by one
   `take_outbound()`, and write the bell then `ESC ] 52 ; c ; <base64> BEL` ahead of the synchronized update.
   Base64 is the encoder `image.rs` already has. Files: `tuidom/src/document/mod.rs`, `inner.rs`,
   `render/mod.rs`, `render/terminal.rs`, `headless.rs`, `document/tests.rs`. Check: headless tests (the
   sequence with the right base64 in one flush and not the next; last call wins; encoder against RFC 4648
   vectors) and an async test that the call wakes the render task.
2. **Copy-on-select.** `Document::set_copy_on_select(bool)` and `copy_on_select() -> bool`, an `AtomicBool`
   on `DocumentInner`. In `runtime_event.rs`, on the release of a document drag, after the
   `on_selection_end` listeners run (defaults run after listeners), copy `get_selection()` when the setting
   is on, so a listener that clears the selection copies nothing. `App::copy_on_select(bool)` builder in
   `tuidom-ui/src/app/mod.rs`, applied in `mount_on` only when on, so it doesn't undo a setting made on the
   document directly. Files: `tuidom/src/document/mod.rs` or `selection.rs`, `inner.rs`,
   `runtime_event.rs`, `headless.rs` tests, `tuidom-ui/src/app/mod.rs` and `tests.rs`. Check: headless tests
   (on: the drag's text in the flush; off: none; click without drag: none) and an `App` test that the option
   reaches the document.
3. **Docs.** Rewrite the clipboard section of `docs/focus-and-selection.md` (the engine writes, never reads;
   keybinds stay the app's; tmux needs `set-clipboard on`) with copy-on-select in it, OSC 52 in
   `docs/events.md` next to the bell, the `App` option in `docs/reactive-ui.md`, glossary entries for both,
   `FEATURES.md`, `code.md`.
   Check: lint and the full tests.

Who builds: I do. Two steps write code, each small and tied to code I have already read; a coder would cost
more handoff than it saves.

## Findings

- 19:30 Step 1 done (`feat(tuidom): write the system clipboard with osc 52 on the next flush`). The crate
  already had a base64 encoder for images (`tuidom/src/image.rs` `base64`), so OSC 52 uses that one; no
  dependency, no second encoder. The bell lives in `docs/events.md`, not `rendering.md`.
- 19:40 Scope change: the Input drag-end event was built and tested, then dropped from the branch unpushed
  (reset, not reverted) on the lead's message. Copy-on-select replaces it.
- 20:05 Steps 2 and 3 done. Copy-on-select runs after the `on_selection_end` listeners and reads
  `get_selection()` then, so a listener that clears the selection copies nothing (tested).
  `App::copy_on_select(true)` only ever turns the document setting on, so leaving it off keeps a setting
  made on the document directly. `docs/code.md` needed no change: no new files. Lint clean; full workspace
  tests 1841 passed, 0 failed, 14 ignored.
- Public names for stage 2: `Document::copy_to_clipboard(text: impl Into<String>)`,
  `Document::set_copy_on_select(bool)`, `Document::copy_on_select() -> bool`,
  `tuidom_ui::App::copy_on_select(self, bool) -> Self`.
