# Brief: vim mode and copy-on-select for `TextArea`

Role: worker. Branch: `worktree-vim-2-textarea` from `main`. Files it may touch: `tuidom-components/`
(sources, tests, examples), `docs/components.md`, `docs/FEATURES.md`, and, only after rebasing onto `main`
with stage 1 landed, `docs/GLOSSARY.md` and `docs/code.md`. This brief.

Plan: `plans/vim.md`, stage 2; read its Decisions, which are the spec. Stage 1 (`briefs/done/vim-1-engine.md`)
adds `doc.copy_to_clipboard` and an end-of-drag event for Inputs in the engine, at the same time. Build vim
mode first with yanks going to an internal register; the lead tells you when stage 1 lands, and then you
rebase onto `main` and wire yanks/deletes to the clipboard and add `copy_on_select`. Don't touch `tuidom/`;
if you need something from the engine, message the lead.

## The symptom

What has to exist:

- `TextArea` props `vim: bool` (default off) and `vim_mode: Signal<VimMode>`, a two-way signal of a public
  `VimMode` (normal, insert, visual, visual-line). With vim on, the area mounts in normal mode.
- The keys in decision 2, with counts, taken from the Input with `prevent_default` where vim handles them.
  Printable keys in normal and visual mode never type. Tab and Shift-Tab still move focus.
- Undo and redo on a history the component keeps: one step per normal-mode command and per insert session.
- Block cursor in normal and visual (vim's on-a-character cursor: it never rests past a line's last
  character in normal mode), bar in insert, through the `cursor_shape` style.
- Visual modes show their range with `set_input_selection`.
- Yank, delete, change and `x` write the clipboard and an internal register; `p`/`P` paste from the
  register, linewise when it was yanked linewise.
- Esc, Enter and `submit_on_enter` as in decision 5.
- `copy_on_select: bool` on `TextArea`: copies the selection when a mouse drag inside it ends.

## The evidence

- `tuidom-components/src/text_area/mod.rs`, `text_input/mod.rs` (`text_field`, which holds the Input's
  `node_ref`), `text_area/tests.rs` for the Harness test style.
- `tuidom/src/event/mod.rs` `edits_input` and `prevent_default`; `tuidom/src/document/input.rs` for the
  Input's own motions (private; reimplement what vim needs over the value and cursor rather than reaching in).
- `docs/reactive-ui.md` "testing with Harness".

## What a good answer looks like

Harness tests for each mode change, each motion and operator with and without a count, undo/redo across
inserts and operators, paste charwise and linewise, Esc inside a `Modal` not closing it in insert mode, the
cursor shape per mode, and wrapping on and off. With stage 1 in: yanks and `copy_on_select` show the OSC 52
sequence in the flush. `docs/components.md` documents both props; the showcase gets a vim text area with its
mode in the footer. Lint and the full tests pass.

## Steps

## Findings
