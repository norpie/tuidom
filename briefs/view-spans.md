# Brief: span frames and span text in `view!`, with frames following the template's reactivity rule

Role: worker. Branch: `worktree-view-spans` from `main`. Files it may touch: `tuidom-ui-macros/src/` (and its
trybuild cases), `tuidom-ui/src/view/`, `tuidom-ui/src/lib.rs`, `tuidom-components/src/snake_spinner/`,
`tuidom-components/src/spinner/` if its use of `frames` needs adjusting, `docs/reactive-ui.md`,
`docs/animation.md`, `docs/GLOSSARY.md` if a definition changes, `docs/FEATURES.md`.

## The symptom

After `briefs/done/frames-spans.md`, frames and text nodes can be drawn in spans, but `view!` can't say so:

- `frames(list, interval)` takes string frames only, and evaluates both arguments once
  (`tuidom-ui-macros/src/lib.rs:923`, lowering at `:1260`). That breaks the template's own rule, where a
  literal is static and any other expression binds reactively (`text_node` at `:1476`, `value` at `:1494`).
- `text(expr)` lowers to `dyn_text(.. ToString::to_string(&expr))`; spans only go through `dyn_spans` in a
  hole (`docs/reactive-ui.md` around line 240).
- `SnakeSpinner` (`tuidom-components/src/snake_spinner/mod.rs`) is built with the builder API because a hole
  adds a marker node beside the frames node.

## What a good answer looks like

The user decided (12-06):

1. **One keyword.** `frames(list, interval)` takes either string frames or span frames, picked by the list's
   element type (a trait in `tuidom-ui`, or whatever dispatch works); no `span_frames` keyword.
2. **Frames follow the rule.** A non-literal list binds reactively (`dyn_frames`/`dyn_span_frames`), a
   non-literal interval binds through `dyn_interval`. A constant like `FRAMES` running its effect once is the
   accepted cost, as for `style`.
3. **Text the same.** `text(expr)` also accepts spans by the same kind of dispatch, patching in place as
   `dyn_spans` does.

Constraint: `text(..)` today takes anything `ToString` (`text(count.get())` with a number must keep
working). A blanket impl over `Display` plus an impl for span lists will likely be rejected by coherence; find
a dispatch that keeps both (autoref specialization in the expansion, a wrapper trait, etc.). If no clean one
exists, stop and report the options rather than narrowing what `text(..)` accepts.

Then rewrite `SnakeSpinner` with `view!` and drop its builder-API comment.

Checks: `tuidom-ui` Harness tests for `frames(..)` with strings and spans, a reactive list and interval
changing on the same node, `text(..)` with a number, a string and spans; trybuild cases for any new error
message. The existing snake spinner and spinner tests pass unchanged. Lint and workspace tests from
`CLAUDE.md` pass. Docs: the `view!` doc comment in `tuidom-ui-macros/src/lib.rs` and the templates section of
`docs/reactive-ui.md`.

## Steps

## Findings
