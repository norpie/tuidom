# Brief: a derived notifies its readers when its value did not change

Role: worker. Branch: `worktree-derived-eq` from `main`. Files it may touch: `tuidom-ui/src/runtime/*`, `docs/reactive-ui.md`, and any call site in the workspace that no longer compiles (keep those edits minimal: derive `PartialEq` on the type, or the smallest equivalent).

Shared files: `docs/components.md`, `docs/GLOSSARY.md`, `docs/FEATURES.md` and `docs/code.md` are the lead's
while several workers run. Don't edit them; write the text you'd add or change into Findings under
"Docs to add", and the lead puts it in on landing. A `pub use` line in `tuidom-components/src/lib.rs` is
fine; the lead resolves those at rebase.

## The symptom

From `.plans/ISSUES.md`, "A `match` on a derived rebuilds its branch when the derived's inputs change but its value doesn't" (found in `claude-tui`, `~/repos/claude`). Read that entry in full.

The user decided (2026-12-08): `derived` requires `T: PartialEq` and stops propagation when a recompute yields a value equal to the old one, as `docs/reactive-ui.md` ("Derived values and effects") already promises. Today `Derived` (`tuidom-ui/src/runtime/computed.rs`) never compares; a write to an input marks everything downstream dirty at once. A lazy derived needs a way to tell readers "maybe changed" and confirm by recomputing before they rerun (push-pull, as Leptos/Solid/Preact signals do); the design is yours, write it in Steps first. Watch the frame gate and the off-task rules in `CLAUDE.md` and the existing runtime tests (`runtime/tests.rs`), including the concurrency ones. About 120 `derived(` calls exist across the crates; the `derived!` macro and `#[component(reactive)]` lowering may need the bound too.

## The evidence

See the issue entry, and the component's sources and tests under the paths above.

## What was ruled out, and how

Nothing yet.

## What a good answer looks like

A test like the issue's repro: `flag = derived(move || { rev.get(); true })`, a `match flag.get()` in a template builds its arm once across two `rev.set(..)`. A test that an effect reading a derived whose value is unchanged does not rerun, and one that a chain derived → derived → effect stops at the first unchanged value. Existing runtime and view tests pass unchanged. The workspace lint and tests from `CLAUDE.md` pass.

## Steps

Design (push-pull, after reactively/Leptos): a derived or effect is `Clean`, `Check` (a source further up
changed, maybe not this one) or `Dirty` (a direct source changed). A signal write marks its direct
subscribers `Dirty` and everything further down `Check`; effects reached either way are queued as now.
Refreshing a `Check` node refreshes its derived sources in the order it first read them and stops as soon as
one of them, having recomputed to a different value, has marked it `Dirty`; if none did, it goes `Clean`
without running. A recompute compares the new value with the old (`PartialEq`, under the write lock as
`Signal::set` already does) and only when they differ moves its subscribers from `Check` to `Dirty`; it never
touches a `Clean` subscriber, so the effect reading it mid-run is not requeued. An effect in the flush is
checked the same way before its body runs. Sources keep their read order (a `Vec` beside the `HashSet`), so
a guard read first stops the check before a derived it guards is recomputed.

1. Runtime: replace the dirty bit on `Kind::Derived` and `Kind::Effect` with the three states, give
   `Kind::Derived` a type-erased `eq`, keep source order, rewrite `mark_dirty`, `ensure_fresh`, `run_effect`
   and `abandon` for it, and bound `derived` on `T: PartialEq`. Files: `tuidom-ui/src/runtime/*`. Ends when
   `tuidom-ui` builds and new runtime tests pass: an effect reading a derived whose value is unchanged does
   not rerun; derived -> derived -> effect stops at the first unchanged value; a guard read first keeps a
   guarded derived from recomputing; plus the existing `runtime/tests.rs`.
2. Call sites: make every crate in the workspace build under the bound with the smallest edit (derive
   `PartialEq` on the type), and add the issue's repro as a view test (`match flag.get()` over
   `flag = derived(move || { rev.get(); true })` builds its arm once across two `rev.set`). Files: whatever
   fails to compile, `tuidom-ui/src/view/reactive_tests.rs`. Ends with the workspace lint and tests passing.
3. Docs: check `docs/reactive-ui.md` ("Derived values and effects") states the bound and the behaviour;
   the text for the lead's shared docs goes under Findings, "Docs to add". No code.

Built by the worker: two steps write code, and step 1 is one tightly coupled change to the runtime's
graph algorithm that is easier to get right in one head than to hand over.

## Findings
