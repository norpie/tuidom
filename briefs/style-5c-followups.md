# Brief: follow-ups from the remade examples

Role: worker. Branch: `worktree-<name>` from `main`. Files it may touch: `tuidom-components/src/**` (text
input, text area, modal, fact line, segmented control, with tests), `tuidom-components/examples/showcase.rs`
and `tracker.rs` (only to use the new submit and fact parts where they hand-built them), `docs/look-and-feel.md`,
`docs/components.md`, `docs/GLOSSARY.md`, `docs/FEATURES.md`, this brief. The engine (`tuidom/`) only if a
submit needs it; message the lead (`main`) first.

## The symptom

Stage 5c of `plans/style.md`. Read the Findings of `briefs/done/style-5b-tracker.md` and
`briefs/done/style-5b-showcase.md`: both remakes hit the same gaps and each recorded where the guide
(`docs/look-and-feel.md`) didn't say what to do and what it chose.

At the end:
1. **Submit.** A `TextInput` submits on Enter and a `TextArea` can be told to submit on plain Enter while a
   modified Enter breaks a line (opencode's prompt). Note: the engine inserts `\n` for Enter whatever the
   modifiers, and the showcase prompt now does this through a wrapping box's `on_key_press` with
   `prevent_default`. A form in a `Modal` can submit from Enter in any of its fields, so the guide's `enter
   save` hint is true. Shape the API like the other components' callbacks. The showcase prompt and the
   tracker's new-task modal use it, and the tracker's hint becomes `enter create` (or what fits).
2. **Facts in parts.** A `Fact` can hold parts with their own tones, so a path `Engineering › Engine` draws its
   `›` faint. The tracker's summary uses it.
3. **The segmented control** clips its labels when shrunk (showcase findings); it should keep its width
   (`flex_shrink(0.0)` or what fits), with a test.
4. **The guide corrected** wherever the remakes found it silent: footer's left side, modal button order,
   empty-state hint wording, sidebar heading alignment, sidebar side, how a prompt sends, rows of groups on
   narrow screens, and any other item the two briefs list. Use what the examples chose unless it conflicts
   with the rest of the guide; record any change of mind.

## What a good answer looks like

Lint and workspace tests pass (`CLAUDE.md`), the examples' tests included. Tests read rendered cells or
callback calls: Enter submits a text input, plain Enter submits a submitting text area and alt+Enter breaks a
line, Enter in a modal's field submits the form, a faint part in a fact, a shrunk segmented control keeping
its labels. Never run the TUI or the examples.

## Steps

Design, settled before the steps (no engine change: the engine inserts `\n` only for a multiline input's
Enter, `tuidom/src/document/input.rs:724`, and a listener's `prevent_default` skips it):

- **Callbacks** are `on_submit: Callback<()>`, `#[prop(default)]`, as `Button`'s `on_press`.
- **The form** is a crate-private context, `FormSubmit(Callback<()>)`, that `Modal` provides around its
  children with its own `on_submit` prop (default no-op). A text field that submits calls its own
  `on_submit`, then the enclosing form's if there is one. The context is explicit on purpose: a key handler
  on the modal would see Enter from buttons, selects and lists, several of which don't stop it.
- **Which Enter submits**: plain Enter (no modifiers). The field's listener on its `input` node calls
  `prevent_default` and `stop_propagation`, then submits. A `TextInput` always does; a `TextArea` only with
  `submit_on_enter: true`, and then any modified Enter (alt+enter, shift+enter where the terminal reports it)
  still breaks a line through the engine's default. A `TextArea` without it never submits the form.
- `NumberInput` builds on the same `text_field` and handles Enter on its wrapper; it keeps that (it passes
  "no submit"), so its Enter commits and does not submit a form. Noted as open, not built.

1. **Submit.** `text_input/mod.rs` (`TextField` gets a `submit: Option<Callback<()>>`-like field: `None` for
   `NumberInput`; the `input` gets the `on_key_press` above; `TextInput` gets `on_submit`), `text_area/mod.rs`
   (`submit_on_enter: bool`, `on_submit`), `modal/mod.rs` (`on_submit` on `Modal`, through `Overlay`, the
   `FormSubmit` context provided where the children are built), `drawer/mod.rs` and `number_input/mod.rs`
   only for the new struct fields, doc comments on each prop. Tests (`text_input/tests.rs`,
   `text_area/tests.rs`, `modal/tests.rs`): Enter in a `TextInput` calls `on_submit`; plain Enter in a
   submitting `TextArea` calls it and leaves the value unchanged, alt+Enter breaks a line and doesn't; a
   plain `TextArea` still breaks a line and doesn't submit; Enter in a `TextInput` in a `Modal` calls the
   modal's `on_submit`; Enter on a `Button` in that modal presses only the button. Check: lint, and
   `cargo test -p tuidom-components`.
2. **Facts in parts.** `fact_line/mod.rs` and `tests.rs`: `Fact` keeps `text` and `tone` and gets
   `pub parts: Vec<(String, LabelTone)>` drawn after `text`, each in its own tone, added with
   `Fact::part(text, tone)`; a fact whose text and parts are all empty is left out. Test: a fact
   `Engineering` + faint ` › ` + `Engine` draws `›` in `--faint-foreground` and the names in the fact's tone.
   Check: lint, the fact line tests.
3. **Segmented control keeps its width.** `segmented_control/mod.rs` and `tests.rs`: the bar gets
   `flex_shrink(0.0)` before `style` is merged (so a caller can override). Test first, failing before the
   change: the control in a row narrower than its content beside a sibling that wants more room (the showcase
   case: a wrapped row of groups), every label read whole from the screen. If `flex_shrink` alone doesn't
   keep it (a column parent stretches it instead), say so in Findings before choosing another fix. Check:
   lint, the segmented control tests.
4. **Examples use them.** `examples/showcase.rs`: the prompt's wrapping `on_key_press` box goes, the
   `TextArea` takes `submit_on_enter: true, on_submit: send`; its three tests still pass.
   `examples/tracker.rs`: the new-task `Modal` takes `on_submit` creating the task (only when the title is
   valid, as the Create button), hints `enter create  tab next  esc cancel`; `name_of` or `summary` builds
   the path as a `Fact` in parts with a faint `›`. New tracker test: typing a title and pressing Enter in the
   modal creates the task and closes it. Check: lint, `cargo test --workspace`.
5. **Guide.** `docs/look-and-feel.md`, `docs/components.md`, `docs/FEATURES.md` (and `docs/GLOSSARY.md` if a
   term is added): submit in the prompt and modal sketches; facts in parts; and every place the two 5b briefs
   found silent: footer's left side, modal button order, empty-state hint wording, sidebar heading alignment,
   sidebar side, how a prompt sends, rows of groups on narrow screens, title at the sidebar's top, fact lines
   for joined strings. Check: every item in both briefs' Findings is answered or recorded as a change of mind.

Steps 1 to 4 write code, so they go to one `coder`, resumed per step; step 5 is prose and stays with me.

## Findings
