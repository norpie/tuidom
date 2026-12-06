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

Written 19:02. Branch `worktree-agent-a45417ef2197286f1`. Each step is one commit and ends with the lint from
`CLAUDE.md` and the named tests passing.

Dispatch: autoref/autoderef method probing. A borrowed value `&(expr)` calls a method two hidden traits both
provide: one implemented for `T: ToString + ?Sized`, one for `T: SpanFrame + ?Sized`, where `SpanFrame` is a
hidden trait with explicit impls for `[Span]`, `[Span; N]`, `Vec<Span>` and `&F: SpanFrame`. No type is both,
so at most one candidate survives each probe step, and autoderef reaches `&Vec<Span>` and the like. Borrowing
keeps today's `ToString::to_string(&(expr))` semantics (a captured `String` is not moved out of the `Fn`
closure); the cost is that spans are cloned out of the borrowed list. Frames use the same probe over the list:
items `ToString` give plain frames, items `SpanFrame` give span frames.

1. **Template dispatch for `text(..)` and `frames(..)`.** Files: `tuidom-ui/src/view/template.rs` (new: the
   traits), `tuidom-ui/src/view/mod.rs` (hidden builders `__dyn_text_content`/`__dyn_frames_content` taking
   closures returning `TextContent`/`FramesContent`, made `pub` and `#[doc(hidden)]`), `tuidom-ui/src/lib.rs`
   (`__private` re-exports), `tuidom-ui-macros/src/lib.rs` (lowering and the `view!` doc comment),
   `tuidom-ui/src/view/tests.rs`, `tuidom-ui/tests/ui/` (a case for a value that is neither).
   - `text("lit")` stays `text(..)`; any other `text(expr)` lowers to
     `__dyn_text_content(move || { use traits as _; (&(expr)).__tuidom_text_content() })`.
   - `frames(list, interval)`: a list that is an array (or `&` array) of string literals lowers to static
     `frames(list, ..)`; any other list to `__dyn_frames_content(move || ..)`. The interval is a `Duration`,
     never a literal, so it always binds through `.dyn_interval(move || interval)`.
   - Tests (Harness): `text(..)` with a number signal, a `String`, a `&str`, a `Vec<Span>` signal (patched in
     place: same node id) and a captured `Vec<Span>` (not moved); `frames(..)` with literal strings, a const
     `&[&str]`, span frames, and a signal list and signal interval changing on the same node.
   - Check: lint, `nix develop -c cargo test -p tuidom-ui -p tuidom-ui-macros`.
2. **`SnakeSpinner` through `view!`.** Files: `tuidom-components/src/snake_spinner/mod.rs`. `box { style:
   style.get(), frames(cycle(..), step.get()) }`, the builder-API comment dropped. Check: lint, the unchanged
   snake spinner and spinner tests, `nix develop -c cargo test --workspace`.
3. **Docs.** Files: `docs/reactive-ui.md` (templates), `docs/animation.md` (frames in `view!`),
   `docs/FEATURES.md`. Check: none.

Who builds: two code steps and a docs step, so I build them myself.

## Findings
- 19:30: step 1 landed as a172c95. The dispatch works as specced: `(&(expr)).__tuidom_text_content()` with
  `TextFromString` (`T: ToString`) and `TextFromSpans` (`T: SpanFrame`) in scope, in
  `tuidom-ui/src/view/template.rs`; frames the same with `FramesFromStrings`/`FramesFromSpans` over
  `for<'a> &'a T: IntoIterator<Item: ToString | SpanFrame>`. Autoderef reaches a `const FRAMES: &[&str]`
  (the spinner's) and `&Vec<Span>`. A value that is neither gets rustc's E0599 naming `ToString` and
  `SpanFrame`, pinned in `tuidom-ui/tests/ui/text_neither_string_nor_spans.stderr`; it points at the
  value's first token. Limits: iterator expressions are not accepted (they can't be iterated by
  reference), and span lists are cloned out of the borrowed value each run. Test note: after an interval
  change the phase still counts from the node's start (200ms in at a 1s interval is frame 0), as the engine
  documents. `cargo test -p tuidom-ui -p tuidom-ui-macros` passed (292 lib tests).
- 19:35: step 2 landed as 6df888e: `SnakeSpinner` is `view! { box { style: style.get(), frames(cycle(..),
  step.get()) } }`; its tests (including "the box holds one frames node") pass unchanged. Step 3 landed as
  cf1eaa6. Lint clean; `cargo test --workspace` 1832 passed, 0 failed, 14 ignored.
