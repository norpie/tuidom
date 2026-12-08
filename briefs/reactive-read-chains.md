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

## Findings
