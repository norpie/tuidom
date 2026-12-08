# Brief: `#[component(reactive)]` allows signal reads in closures of a read chain

Role: worker. Branch: `worktree-reactive-read-chains` from `main`. Files it may touch:
`tuidom-ui-macros/src/reactive.rs` (and its tests), `tuidom-ui-macros/tests/ui/`, the reactive bodies
section of `docs/reactive-ui.md`.

Shared files: `docs/GLOSSARY.md`, `docs/FEATURES.md`, `docs/code.md` and `docs/components.md` are the
lead's; write any text for them into Findings under "Docs to add". Another worker is in
`tuidom-components/src/tree/`; stay out of it.

## The symptom

A `#[component(reactive)]` body refuses to compile a closure in a method chain that reads another signal,
e.g. `derived!(items.iter().map(|i| i + offset).sum::<i32>())`, with "this closure runs inside the read of
`items`, where reading `offset` can deadlock" (`tuidom-ui-macros/src/reactive.rs`, around line 453; module
comment around line 9; trybuild case `tests/ui/reactive_closure_reads_signal.{rs,stderr}`).

Since `briefs/done/with-reentry.md` landed, a `with` closure runs with the runtime unlocked, so a read inside
a read chain no longer deadlocks. Inside an `update` closure it still matters: a read of the same signal
there sees it as taken (disposed), and an update of a signal inside its own `with` is refused.

## What a good answer looks like

The user decided (2026-12-08): allow it for read chains, keep it for `update` (write) chains. A read chain's
closure may read other signals, and the lowering stays correct (each read still tracks, so the derived or
effect reruns when `offset` changes). A write chain keeps the error, with its message giving the real reason
rather than "deadlock". Tests: the trybuild case above now compiles and a runtime test shows `total`
following both `items` and `offset`; a trybuild case for the write chain keeps an error with the new
message; existing trybuild and macro tests pass. Update the module comment and the guide's reactive bodies
section. The workspace lint and tests from `CLAUDE.md` pass.

## Steps

Where a closure can sit: a read chain's arguments (`items.iter().map(|i| ..)`), and in a write only an index
that is itself a closure (`items[|i| ..] = v`), since a write's value and any other index are evaluated into
locals before the `update`. The second needs a type indexed by a closure, so the write rule rarely fires.

Reading the chain's own signal inside its closure (`items.iter().map(|i| i + items.len())`) also has to
work once the error goes: today the `with` closure's parameter reuses the signal's name, so a read of
`items` inside would resolve to the borrowed value and fail with a confusing type error. The parameter
becomes a hygienic local, so the inner `items` is the signal again, read nested inside its own `with`, which
`briefs/done/with-reentry.md` made safe.

1. Macro: `hoist` refuses a signal read inside a closure only for a write, with a message giving the
   reason (inside the update the signal's value is out of its slot and reads as disposed; a read of another
   signal there can deadlock against another thread's update of it); a read chain's closure is visited and
   left in place. `read_chain` binds the chain's root to a mixed-site ident located at the signal's name.
   Module comment. Files: `tuidom-ui-macros/src/reactive.rs`, `tuidom-ui-macros/tests/ui/` (drop
   `reactive_closure_reads_signal`, add `reactive_write_closure_reads_signal`), the doc comment in
   `tuidom-ui-macros/tests/ui.rs`, and a runtime test in `tuidom-ui/src/view/reactive_tests.rs` (the
   macro's tests live there, as the macro crate cannot depend on `tuidom-ui`): `total` from
   `items.iter().map(|i| i + offset).sum()` follows both `items` and `offset`, and a closure reading the
   chain's own signal. Check: `cargo test -p tuidom-ui-macros -p tuidom-ui` (both trybuild suites,
   unchanged stderr in `tuidom-ui/tests/ui/` included).
2. Guide: the reactive bodies section of `docs/reactive-ui.md`. Check: workspace lint and tests.

Who builds: me. One code step and one text step, under the three that go to a coder.

## Findings

- Step 1 (3faaf7d): `hoist` takes an `Access` (read or write) and refuses a signal read inside a
  closure only for a write, with the message "this closure runs inside the update of `items`, where
  `items` reads as disposed and reading another signal can deadlock against another thread's update of
  it; read `offset` into a local before this line". The only place such a closure can sit in a write is
  an index that is itself a closure (`items[|i: &i32| *i == offset] = 0`): a write's value and other
  indices are hoisted ahead of the `update`, and a write target has no method calls. Trybuild case
  `tuidom-ui-macros/tests/ui/reactive_write_closure_reads_signal.{rs,stderr}`; the old read case is gone.
- A closure reading the chain's own signal (`items.iter().map(|i| i * items.len() as i32)`) would have
  found the `with` parameter, which reused the signal's name. The parameter is now renamed to a
  mixed-site ident of the same name located at the signal, but only when the chain's arguments read the
  root: doing it always changed rustc's wording in `tuidom-ui/tests/ui/reactive_mutating_method.stderr`
  ("cannot borrow `*items`" became "cannot borrow data in a `&` reference") and
  `reactive_borrow_out_of_read.stderr` (a note that the error comes from the macro), since rustc treats
  a hygienic name as the macro's code. With the condition both stderr files are unchanged.
- Test: `tuidom-ui/src/view/reactive_tests.rs`,
  `a_closure_along_a_read_chain_reads_and_tracks_signals`: `total` follows `offset` and then `items`,
  and the self-reading chain recomputes when `items` changes.
- Step 2 (e6ce362): reactive bodies section of `docs/reactive-ui.md`.
- Workspace lint clean; workspace tests 1993 pass, 0 fail, 14 ignored.

### Docs to add

- `docs/FEATURES.md`, under "Reactive bodies": `- [x] Closures along a read chain may read signals,
  the chain's own included; one inside a write may not`.

