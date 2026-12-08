# Brief: a read inside a signal's or derived's `with` hangs

Role: worker. Branch: `worktree-with-reentry` from `main`. Files it may touch: `tuidom-ui/src/runtime/`,
`docs/reactive-ui.md`, and call sites in the workspace whose comments or workarounds the fix makes stale.

Shared files: `docs/GLOSSARY.md`, `docs/FEATURES.md`, `docs/code.md` and `docs/components.md` are the
lead's while several workers run. Don't edit them; write the text you'd add into Findings under
"Docs to add". Other workers are in `tuidom-components/` (file_picker, tree, status_bar) and
`tuidom-ui/src/view/` (virtual list); keep out of those unless a call site there must change, and list it.

## The symptom

Two workers hit the same hang on 2026-12-08, with no error and no panic:

- `briefs/done/picker-loading.md` (Findings, "A trap met on the way"): `entries.with` read inside
  `nodes.with`, both deriveds, in an effect; the async listing test hung while the listing task waited to
  write.
- `briefs/done/suggestions-keys.md` (Findings, around line 105): `shown.with` nested inside `order.with`,
  where `shown` is a derived reading `order`; every suggestions test hung.

Both worked around it by reading one value, then the other. App code will hit it the same way.

## The evidence

- `Signal::with`/`try_with` (`tuidom-ui/src/runtime/signal.rs`, around line 125) and `Derived::with`/
  `try_with` (`computed.rs`) take `rt().read()` and run the caller's closure while holding it. Their docs
  say the closure "must not read or write any signal".
- The runtime is one `std::sync::RwLock<Inner>` (`runtime/mod.rs`, around line 229). A nested read that has
  to recompute a derived takes the write lock on the same thread: a self-deadlock. Even a plain nested read
  can block behind a waiting writer, since std's RwLock on Linux does not let new readers past a queued
  writer.
- The push-pull change (`briefs/done/derived-eq.md`) made deriveds recompute during reads more often (a
  `Check` resolves by refreshing sources), which widens the window.

## What was ruled out, and how

Nothing yet.

## What a good answer looks like

A nested read inside any `with` closure works: it tracks, recomputes a stale derived, and returns, from the
event task and from another thread while a writer waits. One way is to hold values as `Arc`s, clone the
`Arc` under the lock and run the closure after releasing it; weigh that against what `update` and the
`settled` wait in `signal.rs` rely on, and against the cost of an `Arc` per value. If a full fix is wrong,
the fallback is a check that turns the hang into a logged error and a documented rule; say which and why.
Tests: a derived read inside another derived's `with` in an effect; a signal read inside a signal's `with`;
the same with a second thread writing in a loop meanwhile (bounded, with a timeout so a regression fails
rather than hangs the suite). Existing runtime tests pass, including the concurrency ones. The workspace
lint and tests from `CLAUDE.md` pass.

## Steps

## Findings
