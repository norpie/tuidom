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

Design: hold every signal's and derived's value as an `Arc<dyn Any + Send + Sync>` instead of a `Box`. A read
takes the lock, clones the `Arc`, releases the lock and runs the closure on the clone, so a closure may read,
recompute and write freely. `set` swaps in a new `Arc`; a reader still running keeps the old value. `update`
needs the value unshared to hand out `&mut T` (no `Clone` bound), so it waits for readers to drop their
clones: it marks the signal as updating (new readers on other threads wait, as now), waits until the slot's
`Arc` is unique, then takes it out. A thread that already holds a read of the signal is not made to wait by
that mark, so a nested read on a thread the updater waits for cannot close a cycle. An `update` of a signal
this thread is reading inside that read's closure can never get the value; it logs an error and is ignored
instead of hanging. Cost: one atomic increment and decrement per read, and two words per value.

1. Signals and deriveds hold `Arc` values; `with`/`try_with` run their closure unlocked; `set`, `take_from`
   and a recompute drop the replaced value unlocked; `update` waits for readers as above. Files:
   `tuidom-ui/src/runtime/{mod,signal,computed}.rs`, `tuidom-ui/src/runtime/tests.rs`. Tests: a derived read
   inside another derived's `with` in an effect (reruns on change); a signal read and write inside a signal's
   `with`; nested reads while another thread writes in a loop, run on a thread joined with a timeout; an
   `update` waits for a reader on another thread; an `update` inside its own signal's `with` is ignored, not
   hung; a nested read inside a `with` while another thread's `update` of that signal waits does not
   deadlock. Check: runtime tests pass, existing concurrency ones included.
2. `use_context` clones its value with the lock released (contexts held as `Arc` too), the same hang in a
   context's `Clone`. Files: `tuidom-ui/src/runtime/scope.rs`, `mod.rs`, `tests.rs`. Check: a context whose
   `Clone` reads a signal returns.
3. Docs: the rule in `docs/reactive-ui.md` (signals, context, reactive bodies paragraphs) and the doc
   comments on `with`/`try_with`/`update`/`use_context`; stale comments at call sites. Check: workspace lint
   and tests from `CLAUDE.md`.

Who builds: me. Step 1 is one coupled change to one data type across three files, step 2 is a few lines and
step 3 is text, so there are two code steps, under the three that go to a coder.

## Findings

- Step 1 (5a0f109): values are `ArcAny` (`Arc<dyn Any + Send + Sync>`) in `Kind::Signal` and
  `Kind::Derived`; `Signal::with`/`try_with` and `Derived::with`/`try_with` clone the `Arc` under the read
  lock and run the closure after releasing it. A signal read is held in a `Read` guard that records the
  signal in a thread-local `READING` stack and, when it ends while an update waits, notifies `READ_CV`.
  `update` is now three phases: claim (`updating` entry with `taken: false`; new readers on other threads
  wait in `settled`), wait in `take_unshared` until `Arc::get_mut` succeeds on the slot, then take the
  value (`taken: true`). `settled` (`blocked`) lets a thread that holds a read of the signal through while
  the update has not taken the value, so a nested read on a thread the updater waits for cannot close a
  cycle. `set` swaps in a new `Arc` and drops the old one unlocked; a reader keeps its value. Same-thread
  `update` inside a `with` of the same signal logs an error and does nothing (it could never get the
  value); a nested update of a signal this thread is already updating is treated as disposed, as before.
- Tests added (`runtime/tests.rs`, "Reads nested inside `with`"): the suggestions-shaped case (a derived
  read inside another derived's `with`, in an effect, rerun on a change); a signal read and written inside
  a signal's `with`; nested reads in both orders while a second thread `set`s and `update`s 2000 times;
  an `update` waiting for another thread's read; an `update` inside its own signal's `with`; a nested read
  inside a read an update waits for. Each hang-prone one runs under `within(secs, ..)`, which fails on a
  timeout. Checked against the old runtime (`git checkout HEAD~1 -- tuidom-ui/src/runtime/{mod,signal,
  computed,scope}.rs`, new tests kept): the three single-thread cases fail by timeout after 10 s, so they
  catch the hang. Runtime tests: 57 pass.
- Step 2 (2a313d0): contexts are `ArcAny` too; `use_context` clones the `Arc` under the lock and the value
  after. Test: a context whose `Clone` updates a signal is injected. 58 runtime tests pass.
- Cost: an `Arc` instead of a `Box` per value (two more words, same one allocation), an atomic increment
  and decrement plus a thread-local push and pop per signal read, an `Arc` clone per derived read. The
  notify on a read's end only happens while an update is waiting.
- What still runs under the lock: `PartialEq` in `set` and in a derived's recompute comparison, and the
  `Drop` of nodes removed by a scope's dispose (`scope.rs`, `detach_and_remove`). A `Drop` or `PartialEq`
  that touches a signal still deadlocks. Not changed; both are rare and documented as before for
  `PartialEq`.
- Step 3: `docs/reactive-ui.md` (signals: the `with` and `update` paragraphs; context; reactive bodies).
  Workspace lint clean; workspace tests 1953 pass, 0 fail, 14 ignored.

### Open

- `tuidom-ui-macros/src/reactive.rs` (module doc, line 9, and the error at line 452, with
  `tests/ui/reactive_closure_reads_signal.stderr`): a `#[component(reactive)]` body rejects a closure in a
  chain that reads a signal, saying the read "can deadlock". For a read chain (`with`) that is no longer
  true and the restriction could go; for a write chain (`update`) a read of the root signal inside it
  still sees the placeholder. Left unchanged, since relaxing it is a change to the macro's rules; the
  guide's paragraph now gives the `update` reason. Needs the lead's call.
- The call sites in `file_picker` and `suggestions` that read one value and then the other carry no
  comment about it and are correct as they are; left alone.

### Docs to add

`docs/FEATURES.md`, reactive runtime section: `- [x] A signal's or derived's `with` closure runs with the
runtime unlocked, so it may read, recompute and write other signals`.

`docs/GLOSSARY.md`: nothing new. The **Signal** entry still holds.
