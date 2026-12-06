# Brief: vim mode for `TextArea`

Role: worker. Branch: `worktree-vim-2-textarea` from `main`. Files it may touch: `tuidom-components/`
(sources, tests, examples), `docs/components.md`, `docs/FEATURES.md`, and, only after rebasing onto `main`
with stage 1 landed, `docs/GLOSSARY.md` and `docs/code.md`. This brief.

Plan: `plans/vim.md`, stage 2; read its Decisions, which are the spec. Stage 1 (`briefs/done/vim-1-engine.md`)
adds `doc.copy_to_clipboard` and a document copy-on-select setting in the engine, at the same time. Build vim
mode first with yanks going to an internal register; the lead tells you when stage 1 lands, and then you
rebase onto `main` and wire yanks/deletes to the clipboard. Copy-on-select is the engine's (decision 6), not this stage's. Don't touch `tuidom/`;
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

## The evidence

- `tuidom-components/src/text_area/mod.rs`, `text_input/mod.rs` (`text_field`, which holds the Input's
  `node_ref`), `text_area/tests.rs` for the Harness test style.
- `tuidom/src/event/mod.rs` `edits_input` and `prevent_default`; `tuidom/src/document/input.rs` for the
  Input's own motions (private; reimplement what vim needs over the value and cursor rather than reaching in).
- `docs/reactive-ui.md` "testing with Harness".

## What a good answer looks like

Harness tests for each mode change, each motion and operator with and without a count, undo/redo across
inserts and operators, paste charwise and linewise, Esc inside a `Modal` not closing it in insert mode, the
cursor shape per mode, and wrapping on and off. With stage 1 in: yanks, deletes, changes and `x` show the OSC 52
sequence in the flush. `docs/components.md` documents `vim` and `vim_mode`; the showcase gets a vim text area with its
mode in the footer. Lint and the full tests pass.

## Steps

Shared design for steps 1 and 2. All offsets are byte offsets into the value, on grapheme boundaries
(`unicode-segmentation`, added to `tuidom-components/Cargo.toml` at the version `tuidom` uses). Lines are
split on `\n`; "line end" is the offset of a line's `\n` or the value's end. The display column for `j`/`k`
is measured with `unicode-width`.

1. **The vim core, as pure logic** (`tuidom-components/src/text_area/vim.rs`, `vim/tests.rs` if split,
   `text_area/mod.rs` only for `mod vim;` and the `VimMode` re-export, `lib.rs` for `pub use VimMode`,
   `Cargo.toml`). No engine or signal calls in it.
   - `pub enum VimMode { #[default] Normal, Insert, Visual, VisualLine }` (`Debug, Clone, Copy, PartialEq,
     Eq, Default`), documented.
   - `pub(crate) struct Vim`: pending count, pending operator (`d c y`) with its count, pending `g`, pending
     `r`, the visual anchor, the goal column (kept across `j`/`k`, dropped by any other motion or edit), the
     register (`text`, `linewise`), undo and redo stacks of `(text, cursor)` snapshots, and the snapshot taken
     when the current change began (an insert session's).
   - `fn key(&mut self, mode: VimMode, text: &str, cursor: usize, key: Key) -> Outcome`, `Key` holding the
     code and modifiers. `Outcome::Pass` leaves the key to the Input and the rest of the handler;
     `Outcome::Swallow` only blocks the Input's default (a key in normal or visual mode that vim doesn't bind
     and that `edits_input`: the caller passes that flag in `Key`); `Outcome::Act(Action)` is handled:
     `Action { text: Option<String>, cursor, selection: Option<Range<usize>>, mode, copied: Option<String> }`,
     `copied` set by every yank, delete, change and `x` (for the clipboard in step 4).
   - `fn enter(&mut self, from: VimMode, to: VimMode, text, cursor) -> Option<Action>` for the app writing
     the mode signal: into insert starts an insert session (snapshot), out of insert commits it and moves the
     cursor left one as Esc does, into a visual mode sets the anchor at the cursor.
   - Normal mode: counts (`1-9` start one, `0` continues one, else is the motion); `h l` within the line
     (`l` stops on the last character; as an operator's motion it reaches the line end); `j k` by logical
     line keeping the goal column, clamped to the first/last line; `w b e` with vim's word classes (keyword
     = alphanumeric or `_`, other non-blank, blank; an empty line is a word for `w`/`b`); `0 ^ $` (`$` with a
     count goes count-1 lines down); `gg` / `G` to line count (default first / last) at its first
     non-blank; Enter and `+` to the next line's first non-blank (but see step 2 for submit). Arrows map to
     `h j k l`, Home/End to `0 $`, Backspace to `h`, Delete to `x`.
   - Operators `d c y` take a motion with counts multiplied (`2d3w` = 6 words); `h l w b 0 ^` exclusive,
     `e $` inclusive, `j k gg G Enter` linewise; `dd cc yy` linewise over count lines; `D C` = `d$ c$`;
     `x` = `dl` with count. `cw` acts as `ce` when on a non-blank. `dw`/`yw` whose last word moved over ends
     its line stop at that word's end instead of taking the line break. Linewise delete takes whole lines
     with their `\n` (the preceding `\n` when the range ends at the last line) and leaves the cursor on the
     first non-blank of the line now there; `cc` empties the lines to one blank line and inserts; a charwise
     `c` deletes and inserts at the start. `y` leaves the cursor at the range's start (`yy` doesn't move it).
     An operator with a motion that fails or goes nowhere does nothing. An unknown key clears what is pending.
   - `i a I A o O` enter insert (`a` after the character under the cursor; `I` at the first non-blank; `A` at
     the line end; `o`/`O` open a line below / above). Counts on them are ignored.
   - `r<char>` replaces count characters under the cursor, nothing if fewer remain on the line; Esc cancels.
   - `p P`: charwise pastes count copies after / before the cursor's character, cursor on the last pasted
     character; linewise pastes count copies of the lines below / above the current line, cursor on the
     first pasted line's first non-blank.
   - `u` and Ctrl-r undo and redo count steps. Each normal-mode change pushes its before-snapshot (only when
     the text changed) and clears redo; an insert session (from `i`..., or `c`, `o`, `O`) is one step with
     the command that began it, committed on leaving insert. Undo puts the current state on redo and
     restores the snapshot, cursor clamped as below.
   - Normal-mode cursor rule after every action: never on a `\n` or the value's end unless the line is
     empty. Esc in insert moves the cursor left one grapheme unless at the line start.
   - Visual (`v`) and visual-line (`V`): motions and counts move the cursor; the selection is anchor..cursor
     inclusive of the character under the later end, or whole lines (with the last line's `\n` when there is
     one) for visual-line. `d x` delete, `y` yanks (cursor to the start), `c` changes (visual-line `c` as
     `cc`), `v`/`V` switch or leave, Esc leaves; leaving sets the cursor back to the normal rule.
   - Insert mode: Esc → normal (`Act`), everything else `Pass`. Normal mode Esc with nothing pending:
     `Pass`; with something pending: clear it (`Act`, no change).
   - Ctrl- and Alt-chords other than Ctrl-r: `Pass` unless they `edits_input`, then `Swallow`. Tab and
     Shift-Tab always `Pass`. Printable characters in normal and visual never `Pass`.
   - Check: unit tests in the module over `Vim::key` for every motion, operator, count case, paste, `r`,
     undo/redo and the visual modes named above, on multi-line text including empty lines; lint.

2. **Wire it into the text area** (`tuidom-components/src/text_input/mod.rs`, `text_area/mod.rs`,
   `text_area/tests.rs`).
   - `TextArea` props `#[prop(default)] vim: bool` and `#[prop(default = state(VimMode::Normal))] vim_mode:
     Signal<VimMode>`; `TextField` gets `vim: Option<VimField { enabled: Signal<bool>, mode: Signal<VimMode>
     }>` (`None` from `TextInput` and `NumberInput`). The `Vim` lives in an `Arc<Mutex<Vim>>` in the field,
     locked with `unwrap_or_else(PoisonError::into_inner)` and never held while a signal is written.
   - At mount with vim on, write `Normal` to the mode signal. The input's key handler runs vim first while
     `enabled`: `Pass` falls through to the submit code as today; `Swallow` calls `prevent_default`, and
   `stop_propagation` too unless the key is a Ctrl or Alt chord (a pending `d` or digit is vim's); `Act`
     calls `prevent_default` and `stop_propagation` and applies the action: a new text through
     `doc.set_input_value` and then `value.set`, then `set_input_cursor`, then `set_input_selection` for a
     visual range, then the mode signal. Plain Enter in normal mode with `submit_on_enter` set is `Pass` (it
     submits as today); otherwise vim's Enter motion.
   - An effect on the mode signal calls `Vim::enter` when the mode differs from the one vim last acted in (an
     app's write) and applies its action.
   - `input_style` sets `cursor_shape`: `Bar` in insert, `Block` in normal and visual, unset with vim off.
   - Check: Harness tests in `text_area/tests.rs`: mounting in normal, each mode change and the mode
     signal written both ways, printable keys not typing in normal, a motion and an operator with and
     without counts, undo/redo across an insert session and an operator, paste charwise and linewise, the
     visual selection read back with `input_selection`, Esc in insert inside an open `Modal` not closing it
     while Esc in normal does, Tab leaving, Enter submitting in normal with `submit_on_enter`, the resolved
     `cursor_shape` per mode, and `j`/`$` on a wrapped line and with `wrap: false`; lint and the
     `tuidom-components` tests.

3. **Docs and the showcase** (`docs/components.md`, `docs/FEATURES.md`, `tuidom-components/examples/
   showcase.rs`). Document `vim` and `vim_mode` in the `TextArea` doc comment and `components.md` (keys,
   registers, undo, Esc and Enter); a FEATURES line; the showcase's Notes area gets `vim: true` and a footer
   showing the mode. Check: lint, full tests.

4. **After stage 1 lands, on a branch rebased onto `main`: the clipboard**
   (`text_input/mod.rs`, `text_area/mod.rs`, `text_area/tests.rs`, `docs/components.md`,
   `docs/FEATURES.md`, `docs/GLOSSARY.md`, `docs/code.md`). Apply `copied` with `doc.copy_to_clipboard`. Check: Harness
   tests reading the OSC 52 sequence from the flush for a yank, a delete, a change and `x`; lint, full tests.

Built by a `coder`: four steps write code, and the vim core is a large, well-specified piece that a coder
can build and test while I review each step.

## Findings
- 19:30 Branch renamed from the harness's `worktree-agent-ad7afc0fe434011b9` to `worktree-vim-2-textarea`.
  Signal writes run their effects synchronously (`tuidom-ui/src/runtime/signal.rs` `set`), so the mode
  effect in step 2 must not find the vim lock held: write the mode after releasing it. `bind_value` skips a
  write equal to the Input's value, so setting the Input first and then the signal costs no cursor jump.
  Step 1 started with a coder.
- 19:35 Scope change from the lead (plans/vim.md at 792c4a0, decision 6): `copy_on_select` dropped from
  `TextArea`; copy-on-select is a document setting built by stage 1. Step 4 is the clipboard only.
- 19:50 Stage 1 landed (main da8dbde); branch rebased onto it. For step 4's tests: `h.runtime().render_flushed()`
  then `h.runtime().flush_output()`, splitting on `\x1b]52;c;` up to BEL as `tuidom/src/headless.rs`'s
  `clipboard_writes_in` does; the payload is base64.
- 20:05 Step 1 reviewed and taken (1e503a6 dependency and `Cargo.lock`, 472826e the core, cherry-picked onto
  the rebased branch): 42 unit tests over `Vim::key`, crate tests and lint clean per the coder. Its choices
  where the spec was open, kept: `Swallow` also for pending-only keys and failed motions; `c` over an empty
  range still inserts; `dw` on a line's last word stops at the first line break; undo restores the
  before-command cursor; history capped at 1000; `$` sets the goal to the line end; `Vim::enter` into insert
  keeps the cursor. Step 2's `Swallow` now also stops propagation except for chords, since a pending `d`
  reaching an ancestor shortcut would be wrong. `mod vim;` carries `#[allow(dead_code)]` until step 2.
- 20:30 Step 2 reviewed and taken (242fe93): `vim`/`vim_mode` props, `VimField` on `TextField`, the key
  handler running vim before submit, a mode effect for app writes, `cursor_shape` per mode; 15 Harness tests
  in `text_area::tests::vim_mode`, 544 crate lib tests pass, lint clean per the coder. Kept: mounting with
  vim on writes `Normal` over whatever the app's signal held; switching `vim` off later stops handling keys
  without touching the mode. Step 4 (clipboard) goes before step 3 so the docs describe the finished thing.
- 20:50 Step 4 taken (29b52c4): `apply` calls `doc.copy_to_clipboard` for `Action.copied`; tests read the
  OSC 52 payloads from the flush for `yw yy x cw dd`, and `w p u` write nothing; 546 crate lib tests pass.
  A write rides the next flush, so a test flushes after each key sequence.
- 21:20 Step 3 taken (bd11352 docs, c3f2867 showcase): `components.md` "Vim mode" section, a FEATURES line,
  a GLOSSARY **Vim Mode** entry, the showcase's Notes area in vim mode with the mode in its footer. I
  rewrapped the doc comment and dropped an inaccurate "as if the key had been pressed" (0c21d32).
  `docs/code.md` maps the crates only, with no per-component lines, so it needs nothing. Not checked by eye:
  the showcase (never run, per the Verification rules); the user's look at it is open.
- 21:35 Lint clean; `cargo test --workspace` 1900 passed, 0 failed, 14 ignored (the doc examples). Coder
  worktree and branch removed. Stage 2's items are done; open: the user's look at the showcase's vim area.
