# Plan: `vim`, vim mode and copy-on-select for the text area (2026-12-06)

PLAN.md's `vim`: an opt-in vim mode for `TextArea`, a document option to copy the text selection when a drag
ends, and the clipboard both need.

## Where it starts

- `TextArea` (`tuidom-components/src/text_area/mod.rs`) is a thin wrapper over `text_field`
  (`text_input/mod.rs`); all editing is the engine Input's default actions (`tuidom/src/document/input.rs`).
- The engine has no clipboard and says so on purpose (`docs/focus-and-selection.md`, "no built-in clipboard
  keybinds"), and no undo.
- `on_selection_end` fires for document text only; a drag inside an Input fires nothing at its end.
- What vim needs that exists: `set_input_value`, `set_input_cursor`, `set_input_selection`, the
  `cursor_shape` style, and `prevent_default` on key presses to take a key from the Input.

## Decisions

1. **Clipboard (user, 12-06).** The engine writes the clipboard itself with OSC 52, sent with the next flush
   like the bell: `doc.copy_to_clipboard(text)`. The text area uses it. No `on_copy` callback for now.
2. **Vim scope (user, 12-06).** Core editing: normal, insert, visual and visual-line modes; `h j k l w b e 0
   ^ $ gg G`; counts; `i a I A o O`; `x d c y` with motions, `dd cc yy D C`; `p P`; `r`; undo and redo
   (`u`, Ctrl-r) on a history the component keeps. No text objects, `f/t`, or `.`.
3. **Registers (user, 12-06).** Yank, delete, change and `x` write the system clipboard, as with
   `clipboard=unnamedplus`. `p` pastes from an internal copy, since a terminal clipboard can't be read back
   reliably.
4. **Mode display (user, 12-06).** Block cursor in normal and visual, bar in insert; the mode is a two-way
   signal prop the app can draw (in the footer, say) and write.
5. **Defaults until the user says otherwise.** `vim` is off by default. With it on, the area mounts in normal
   mode. `j`/`k` move by logical line (vim's default; `gj`/`gk` left out). Esc in insert mode goes to normal
   and does not reach a `Modal`; Esc in normal mode passes on as today. Enter in normal mode submits when
   `submit_on_enter` is set, and otherwise moves to the next line's first non-blank.
6. **Copy-on-select is for the document selection (user, 12-06).** A document setting, off by default,
   that copies the document text selection with `copy_to_clipboard` when a selection drag ends (the moment
   `on_selection_end` fires). It lives in the engine; drags inside an Input are not covered, so no Input
   drag-end event is built. Whether `tuidom-ui`'s `App` also exposes it: yes, as a builder option
   (default until the user says otherwise).

## Stages

1. **Engine: clipboard and copy-on-select** (done) (`briefs/done/vim-1-engine.md`). Exit: both exist with tests
   through headless flush output and simulated drags, and the docs and glossary describe them.
   - [x] `doc.copy_to_clipboard`, OSC 52 on the next flush
   - [x] a document copy-on-select setting, and an `App` option for it
2. **Components: vim mode** (done) (`briefs/done/vim-2-textarea.md`). Exit: the decisions above
   hold in `Harness` tests, `docs/components.md` describes it, and the showcase has a vim text area.
   - [x] vim mode with undo
   - [x] yanks and deletes to the clipboard

## Left open

Nothing.

## Log

- 2026-12-06 19:20 Milestone opened from the user's request; decisions 1-4 from the user. Stage 1 and the
  vim part of stage 2 start in parallel: stage 1 touches only `tuidom/` and the engine guides, stage 2 only
  `tuidom-components/` until it rebases onto stage 1.
- 2026-12-06 19:30 The user corrected copy-on-select: it is for the document selection, not the text area
  (decision 6). Both workers told; the Input drag-end event and `TextArea`'s `copy_on_select` are dropped.
- 2026-12-06 19:45 Stage 1 landed (e565aab..36063cb): `Document::copy_to_clipboard`, `set_copy_on_select` /
  `copy_on_select`, `App::copy_on_select`. Reuses the base64 encoder in `image.rs`. Copy happens after the
  `on_selection_end` listeners. 1841 tests pass. `Harness` has no copy-on-select option; tests set it on the
  document.
- 2026-12-06 20:10 Stage 2 landed (329c6ab..f903150): `TextArea` `vim` and `vim_mode`, `VimMode`, the vim
  core in `text_area/vim.rs`, wired through `text_field`. 42 core and 17 Harness tests; 1900 tests pass. The
  showcase's Notes area runs in vim mode with the mode in its footer. The exit now waits on the user's look.
- 2026-12-08 16:50 The user marked the showcase check (`vim-look`) done; milestone closed.
