//! Signal-runtime tests. Every test here runs without a `Document` — the reactive graph is
//! self-contained, which is the point of building it as its own layer.
//!
//! Tests share one process-wide runtime, so each builds a *disjoint* graph (its own signals
//! and effects) and observes reruns through per-graph counters rather than any global, which
//! keeps them correct under the default parallel test runner.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use super::{
    Scope, SessionId, batch, derived, effect, flush_session, provide_context, register_session,
    remove_session, spawn, state, tracking, untracked, use_context,
};

/// A shared counter an effect or compute closure can bump, so a test can assert how many
/// times it ran.
fn counter() -> Arc<AtomicUsize> {
    Arc::new(AtomicUsize::new(0))
}

fn count(c: &Arc<AtomicUsize>) -> usize {
    c.load(Ordering::SeqCst)
}

// ---- Storage ----------------------------------------------------------------------------

#[test]
fn read_and_write_round_trip() {
    let s = state(10);
    assert_eq!(s.get(), 10);
    s.set(42);
    assert_eq!(s.get(), 42);
}

#[test]
fn with_projects_without_cloning() {
    let s = state(String::from("hello"));
    let len = s.with(|v| v.len());
    assert_eq!(len, 5);
}

#[test]
fn signals_are_equal_when_they_are_the_same_signal() {
    let a = state(1);
    let b = state(1);
    let copy = a;
    assert!(a == copy);
    assert!(a != b);
    a.set(2);
    assert!(a == copy);
}

#[test]
fn a_panicking_update_keeps_the_value_it_reached() {
    let s = state(vec![1, 2, 3]);
    let caught = catch_unwind(AssertUnwindSafe(|| {
        s.update(|v| {
            v.push(4);
            panic!("update panics");
        })
    }));
    assert!(caught.is_err());
    assert_eq!(s.try_get(), Some(vec![1, 2, 3, 4]));
}

#[test]
fn update_mutates_in_place() {
    let s = state(vec![1, 2, 3]);
    s.update(|v| v.push(4));
    assert_eq!(s.get(), vec![1, 2, 3, 4]);
}

#[test]
fn concurrent_updates_keep_every_write() {
    let s = state(0usize);
    let threads: Vec<_> = (0..4)
        .map(|_| {
            thread::spawn(move || {
                for _ in 0..2000 {
                    s.update(|v| *v += 1);
                }
            })
        })
        .collect();
    for t in threads {
        t.join().unwrap();
    }
    assert_eq!(s.get(), 8000);
}

#[test]
fn a_read_during_another_threads_update_waits_for_its_value() {
    let s = state(vec![1]);
    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
    let updater = thread::spawn(move || {
        s.update(|v| {
            started_tx.send(()).unwrap();
            release_rx.recv().unwrap();
            v.push(2);
        })
    });
    started_rx.recv().unwrap();
    let reader = thread::spawn(move || s.get());
    let setter = thread::spawn(move || s.set(vec![3]));
    // Give both a chance to reach the signal while the update holds its value.
    thread::sleep(std::time::Duration::from_millis(50));
    assert!(!reader.is_finished() && !setter.is_finished());
    release_tx.send(()).unwrap();
    updater.join().unwrap();
    let read = reader.join().unwrap();
    setter.join().unwrap();
    assert!(read == vec![1, 2] || read == vec![3], "read {read:?}");
    assert!(
        s.get() == vec![3] || s.get() == vec![3, 2],
        "the set was lost: {:?}",
        s.get()
    );
}

#[test]
fn setting_an_equal_value_does_not_rerun() {
    let s = state(1);
    let runs = counter();
    let r = runs.clone();
    effect(move || {
        s.get();
        r.fetch_add(1, Ordering::SeqCst);
    });
    assert_eq!(count(&runs), 1); // ran once on creation

    s.set(1); // equal — equality skip, no rerun
    assert_eq!(count(&runs), 1);

    s.set(2); // different — reruns
    assert_eq!(count(&runs), 2);
}

// ---- Effects and tracking ---------------------------------------------------------------

#[test]
fn effect_reruns_on_dependency_change() {
    let s = state(0);
    let seen = state(0);
    effect(move || seen.set(s.get()));

    assert_eq!(seen.get(), 0);
    s.set(7);
    assert_eq!(seen.get(), 7);
}

#[test]
fn unrelated_writes_do_not_rerun() {
    let watched = state(0);
    let other = state(0);
    let runs = counter();
    let r = runs.clone();
    effect(move || {
        watched.get();
        r.fetch_add(1, Ordering::SeqCst);
    });
    assert_eq!(count(&runs), 1);

    other.set(99); // not a dependency
    assert_eq!(count(&runs), 1);
}

#[test]
fn dependencies_are_dropped_when_a_branch_stops_reading_them() {
    let toggle = state(true);
    let a = state(1);
    let b = state(2);
    let runs = counter();
    let r = runs.clone();
    effect(move || {
        // Reads `a` only while `toggle` is true, `b` only while false.
        let _ = if toggle.get() { a.get() } else { b.get() };
        r.fetch_add(1, Ordering::SeqCst);
    });
    assert_eq!(count(&runs), 1);

    toggle.set(false); // now depends on b, not a — rerun 2
    assert_eq!(count(&runs), 2);

    a.set(100); // a is no longer a dependency
    assert_eq!(count(&runs), 2);

    b.set(200); // b is now a dependency
    assert_eq!(count(&runs), 3);
}

#[test]
fn an_untracked_read_does_not_subscribe_the_effect() {
    let tracked = state(0);
    let ignored = state(0);
    let runs = counter();
    let r = runs.clone();
    effect(move || {
        tracked.get();
        untracked(|| ignored.get());
        r.fetch_add(1, Ordering::SeqCst);
    });
    assert_eq!(count(&runs), 1);

    ignored.set(1);
    assert_eq!(count(&runs), 1);

    tracked.set(1);
    assert_eq!(count(&runs), 2);
}

// ---- Derived ----------------------------------------------------------------------------

#[test]
fn derived_memoizes_between_reads() {
    let s = state(2);
    let computes = counter();
    let c = computes.clone();
    let doubled = derived(move || {
        c.fetch_add(1, Ordering::SeqCst);
        s.get() * 2
    });

    assert_eq!(doubled.get(), 4);
    assert_eq!(doubled.get(), 4); // second read is cached
    assert_eq!(count(&computes), 1);

    s.set(5);
    assert_eq!(doubled.get(), 10); // recomputes once, lazily
    assert_eq!(count(&computes), 2);
}

#[test]
fn an_effect_reruns_through_a_derived() {
    let s = state(1);
    let doubled = derived(move || s.get() * 2);
    let seen = state(0);
    effect(move || seen.set(doubled.get()));

    assert_eq!(seen.get(), 2);
    s.set(10);
    assert_eq!(seen.get(), 20);
}

#[test]
fn an_effect_reruns_through_a_derived_read_by_projection() {
    let s = state(String::from("ab"));
    let upper = derived(move || s.get().to_uppercase());
    let seen = state(0);
    effect(move || seen.set(upper.with(|v| v.len())));

    assert_eq!(seen.get(), 2);
    s.set(String::from("abcd"));
    assert_eq!(seen.get(), 4);
}

#[test]
fn the_derived_macro_recomputes_its_expression() {
    let s = state(2);
    let doubled = crate::derived!(s.get() * 2);

    assert_eq!(doubled.get(), 4);
    s.set(5);
    assert_eq!(doubled.get(), 10);
}

#[test]
fn an_effect_reading_a_derived_whose_value_is_unchanged_does_not_rerun() {
    let s = state(1);
    let positive = derived(move || s.get() > 0);
    let runs = counter();
    let r = runs.clone();
    effect(move || {
        positive.get();
        r.fetch_add(1, Ordering::SeqCst);
    });

    s.set(2);
    s.set(3);
    assert_eq!(count(&runs), 1);
    s.set(-1);
    assert_eq!(count(&runs), 2);
}

#[test]
fn a_chain_stops_at_the_first_unchanged_value() {
    let s = state(1);
    let firsts = counter();
    let f = firsts.clone();
    let parity = derived(move || {
        f.fetch_add(1, Ordering::SeqCst);
        s.get() % 2
    });
    let seconds = counter();
    let c = seconds.clone();
    let label = derived(move || {
        c.fetch_add(1, Ordering::SeqCst);
        if parity.get() == 0 { "even" } else { "odd" }
    });
    let runs = counter();
    let r = runs.clone();
    effect(move || {
        label.get();
        r.fetch_add(1, Ordering::SeqCst);
    });

    s.set(3);
    assert_eq!(
        (count(&firsts), count(&seconds), count(&runs)),
        (2, 1, 1),
        "parity recomputed to the same value, so label and the effect did not rerun"
    );
    s.set(4);
    assert_eq!((count(&firsts), count(&seconds), count(&runs)), (3, 2, 2));
}

#[test]
fn a_derived_that_changes_reruns_its_reader_once_its_other_sources_settle() {
    // The second derived changes in value while the first does not: the effect must still
    // rerun, and once only.
    let s = state(1);
    let positive = derived(move || s.get() > 0);
    let doubled = derived(move || s.get() * 2);
    let seen = state((false, 0));
    effect(move || seen.set((positive.get(), doubled.get())));

    s.set(5);
    assert_eq!(seen.get(), (true, 10));
}

#[test]
fn a_guard_read_first_keeps_the_derived_it_guards_from_recomputing() {
    let open = state(true);
    let s = state(1);
    let computes = counter();
    let c = computes.clone();
    let guarded = derived(move || {
        c.fetch_add(1, Ordering::SeqCst);
        s.get() * 2
    });
    let open_d = derived(move || open.get());
    let seen = state(0);
    effect(move || seen.set(if open_d.get() { guarded.get() } else { 0 }));
    assert_eq!(count(&computes), 1);

    // Both change at once; the effect checks `open_d` first, finds it changed, and reruns
    // without reading `guarded`, so `guarded` is never recomputed.
    batch(|| {
        s.set(2);
        open.set(false);
    });
    assert_eq!(seen.get(), 0);
    assert_eq!(count(&computes), 1);
}

#[test]
fn an_unchanged_derived_still_passes_on_a_later_change() {
    // After a check settles `positive` clean, a later change must reach the effect again.
    let s = state(1);
    let positive = derived(move || s.get() > 0);
    let seen = state(true);
    effect(move || seen.set(positive.get()));

    s.set(2);
    s.set(-2);
    assert!(!seen.get());
    s.set(-3);
    s.set(4);
    assert!(seen.get());
}

// ---- Reads nested inside `with` ---------------------------------------------------------

/// Run `f` on its own thread and return its result, failing the test if it takes longer than
/// `secs` instead of hanging the suite.
fn within<R: Send + 'static>(secs: u64, f: impl FnOnce() -> R + Send + 'static) -> R {
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(Duration::from_secs(secs))
        .expect("timed out: a nested read deadlocked")
}

#[test]
fn a_derived_read_inside_another_deriveds_with_recomputes_in_an_effect() {
    let seen = within(10, || {
        let source = state(vec![3, 1, 2]);
        let order = derived(move || {
            let mut v = source.get();
            v.sort();
            v
        });
        let shown = derived(move || order.with(|o| o.iter().take(2).copied().collect::<Vec<_>>()));
        let seen = state(Vec::new());
        effect(move || {
            let pairs = order.with(|o| shown.with(|s| (o.len(), s.clone())));
            seen.set(vec![pairs.0 as i32, pairs.1.iter().sum()]);
        });
        let first = seen.get();
        source.set(vec![9, 8, 7, 6]);
        (first, seen.get())
    });
    assert_eq!(seen, (vec![3, 3], vec![4, 13]));
}

#[test]
fn a_signal_read_and_written_inside_a_signals_with() {
    let (inner, outer, a_after) = within(10, || {
        let a = state(1);
        let b = state(10);
        let c = state(0);
        let inner = a.with(|x| {
            c.set(*x + b.get());
            a.set(*x + 1);
            (*x, a.get())
        });
        (inner, c.get(), a.get())
    });
    assert_eq!(
        inner,
        (1, 2),
        "the outer read keeps the value it began with"
    );
    assert_eq!(outer, 11);
    assert_eq!(a_after, 2);
}

#[test]
fn nested_reads_hold_while_another_thread_writes() {
    let total = within(30, || {
        let s = state(0u64);
        let doubled = derived(move || s.get() * 2);
        let seen = state(0u64);
        let reads = counter();
        let r = reads.clone();
        effect(move || {
            r.fetch_add(1, Ordering::SeqCst);
            let v = s.with(|x| doubled.with(|d| *x + *d));
            seen.set(v);
        });
        let writer = thread::spawn(move || {
            for i in 0..2000 {
                s.set(i);
                s.update(|v| *v += 1);
            }
        });
        for _ in 0..2000 {
            let _ = doubled.with(|d| s.with(|x| *d + *x));
        }
        writer.join().unwrap();
        let x = s.get();
        assert_eq!(doubled.get(), x * 2);
        count(&reads)
    });
    assert!(total > 1);
}

#[test]
fn an_update_waits_for_another_threads_read_to_end() {
    let s = state(vec![1]);
    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
    let reader = thread::spawn(move || {
        s.with(|v| {
            started_tx.send(()).unwrap();
            release_rx.recv().unwrap();
            v.clone()
        })
    });
    started_rx.recv().unwrap();
    let updater = thread::spawn(move || s.update(|v| v.push(2)));
    thread::sleep(Duration::from_millis(50));
    assert!(!updater.is_finished());
    release_tx.send(()).unwrap();
    assert_eq!(reader.join().unwrap(), vec![1]);
    updater.join().unwrap();
    assert_eq!(s.get(), vec![1, 2]);
}

#[test]
fn an_update_inside_a_read_of_the_same_signal_is_ignored() {
    let read = within(10, || {
        let s = state(1);
        let read = s.with(|v| {
            s.update(|v| *v += 1);
            *v
        });
        (read, s.get())
    });
    assert_eq!(read, (1, 1));
}

#[test]
fn a_read_nested_in_a_read_an_update_waits_for_does_not_deadlock() {
    let s = state(vec![1]);
    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
    let reader = thread::spawn(move || {
        s.with(|v| {
            started_tx.send(()).unwrap();
            release_rx.recv().unwrap();
            (v.clone(), s.get())
        })
    });
    started_rx.recv().unwrap();
    let updater = thread::spawn(move || s.update(|v| v.push(2)));
    // Let the update claim the signal and start waiting for the read.
    thread::sleep(Duration::from_millis(50));
    release_tx.send(()).unwrap();
    let read = within(10, move || reader.join().unwrap());
    assert_eq!(read, (vec![1], vec![1]));
    updater.join().unwrap();
    assert_eq!(s.get(), vec![1, 2]);
}

// ---- Flush, diamond, batching, operators ------------------------------------------------

#[test]
fn diamond_reruns_the_effect_once_per_write() {
    let a = state(1);
    let b = derived(move || a.get() + 1);
    let c = derived(move || a.get() + 2);
    let runs = counter();
    let r = runs.clone();
    effect(move || {
        let _ = b.get() + c.get();
        r.fetch_add(1, Ordering::SeqCst);
    });
    assert_eq!(count(&runs), 1);

    a.set(2); // dirties both b and c, but the effect must run exactly once
    assert_eq!(count(&runs), 2);
}

#[test]
fn effects_rerun_in_the_order_they_were_created() {
    let s = state(0);
    let order = Arc::new(Mutex::new(Vec::new()));
    for index in 0..32 {
        let o = order.clone();
        if index % 2 == 0 {
            effect(move || {
                s.get();
                o.lock().unwrap().push(index);
            });
        } else {
            let doubled = derived(move || s.get() * 2);
            effect(move || {
                doubled.get();
                o.lock().unwrap().push(index);
            });
        }
    }
    order.lock().unwrap().clear();

    s.set(1);
    assert_eq!(*order.lock().unwrap(), (0..32).collect::<Vec<_>>());
}

#[test]
fn a_batch_flushes_once() {
    let s = state(0);
    let runs = counter();
    let r = runs.clone();
    effect(move || {
        s.get();
        r.fetch_add(1, Ordering::SeqCst);
    });
    assert_eq!(count(&runs), 1);

    batch(|| {
        s.set(1);
        s.set(2);
        s.set(3);
    });
    assert_eq!(count(&runs), 2); // one flush for the whole batch
    assert_eq!(s.get(), 3);
}

#[test]
fn add_assign_updates_and_notifies() {
    let mut count_sig = state(0);
    let seen = state(0);
    effect(move || seen.set(count_sig.get()));

    count_sig += 5;
    assert_eq!(count_sig.get(), 5);
    assert_eq!(seen.get(), 5);

    count_sig -= 2;
    assert_eq!(count_sig.get(), 3);
    assert_eq!(seen.get(), 3);
}

// ---- Scopes -----------------------------------------------------------------------------

#[test]
fn dispose_frees_signals_and_read_is_inert() {
    let scope = Scope::new();
    let s = scope.run(|| state(5));
    assert_eq!(s.get(), 5);

    scope.dispose();
    // Read after dispose is inert (falls back to Default), not a panic.
    assert_eq!(s.get(), 0);
    // Write after dispose is a silent no-op.
    s.set(123);
    assert_eq!(s.get(), 0);
}

#[test]
fn cleanups_run_in_reverse_order() {
    let order = Arc::new(Mutex::new(Vec::new()));
    let scope = Scope::new();

    for i in 0..3 {
        let o = order.clone();
        scope.on_cleanup(move || o.lock().unwrap().push(i));
    }
    scope.dispose();

    assert_eq!(*order.lock().unwrap(), vec![2, 1, 0]);
}

#[test]
fn a_child_scope_disposes_with_its_parent() {
    let parent = Scope::new();
    let child = parent.child();
    let s = child.run(|| state(1));
    assert_eq!(s.get(), 1);

    parent.dispose(); // disposing the parent disposes the child too
    assert_eq!(s.get(), 0); // child's signal is gone
}

/// A cleanup that writes `s` from another thread and waits for the write to finish, so the
/// write lands while the scope is being disposed.
fn write_from_another_thread_on_cleanup(scope: &Scope, s: super::Signal<i32>) {
    scope.on_cleanup(move || {
        thread::spawn(move || s.set(1)).join().unwrap();
    });
}

#[test]
fn a_write_during_dispose_reruns_none_of_the_scopes_effects() {
    let scope = Scope::new();
    let s = state(0);
    let runs = counted_effect_in(&scope, s);
    write_from_another_thread_on_cleanup(&scope, s);

    scope.dispose();
    assert_eq!(count(&runs), 1);
}

#[test]
fn a_write_during_a_parents_cleanup_reruns_none_of_its_childrens_effects() {
    let parent = Scope::new();
    let child = parent.child();
    let s = state(0);
    let runs = counted_effect_in(&child, s);
    write_from_another_thread_on_cleanup(&parent, s);

    parent.dispose();
    assert_eq!(count(&runs), 1);
}

#[test]
fn a_write_during_a_childs_cleanup_reruns_none_of_its_parents_effects() {
    let parent = Scope::new();
    let child = parent.child();
    let s = state(0);
    let runs = counted_effect_in(&parent, s);
    write_from_another_thread_on_cleanup(&child, s);

    parent.dispose();
    assert_eq!(count(&runs), 1);
}

#[tokio::test]
async fn a_spawned_task_is_aborted_on_dispose() {
    let ran_after = Arc::new(AtomicUsize::new(0));
    let scope = Scope::new();

    let flag = ran_after.clone();
    scope.spawn(async move {
        // Long enough that dispose beats it to the increment.
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        flag.fetch_add(1, Ordering::SeqCst);
    });

    scope.dispose(); // aborts the task before it can increment
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(ran_after.load(Ordering::SeqCst), 0);
}

// ---- Guards -----------------------------------------------------------------------------

#[test]
fn a_self_feeding_effect_terminates_instead_of_hanging() {
    // The effect writes a signal it reads. Without the flush's reentrancy and iteration
    // guards this would loop forever; the point of the test is that it returns at all.
    let s = state(0);
    effect(move || {
        let v = s.get();
        if v < 5 {
            s.set(v + 1);
        }
    });
    // The reentrancy guard means the in-effect writes queue rather than nesting, and the
    // fixpoint (v == 5) is reached without a hang.
    assert_eq!(s.get(), 5);
}

#[test]
fn an_unbounded_cycle_is_broken_by_the_iteration_guard() {
    // Unlike the fixpoint above, this effect always writes a *new* value, so it never
    // settles. The iteration backstop is the only thing standing between it and an infinite
    // flush; the test simply has to return. It runs in its own scope so the runaway effect
    // is disposed afterwards rather than left in the shared arena.
    let scope = Scope::new();
    let s = scope.run(|| state(0i64));
    scope.run(|| {
        effect(move || {
            let v = s.get();
            s.set(v + 1);
        });
    });

    // Reaching here at all is the assertion: the guard bailed instead of hanging. The value
    // landed at the guard's ceiling rather than diverging.
    assert!(s.get() > 0);
    scope.dispose();
}

#[test]
fn an_effect_dropped_by_the_iteration_guard_still_follows_later_writes() {
    let scope = Scope::new();
    let (c, x, seen) = scope.run(|| (state(0i64), state(0i64), state(0i64)));
    scope.run(|| {
        effect(move || {
            let v = c.get();
            if v > 0 {
                c.set(v + 1);
                x.set(v);
            }
        });
        let doubled = derived(move || x.get() * 2);
        effect(move || seen.set(doubled.get()));
    });

    // The cycle queues the second effect behind itself on every pass, so the guard trips with
    // it still queued and `doubled` dirty.
    c.set(1);
    x.set(100);
    assert_eq!(seen.get(), 200);
    scope.dispose();
}

#[test]
fn a_panicking_effect_does_not_stop_later_flushes() {
    let s = state(0);
    let seen = state(0);
    effect(move || {
        let v = s.get();
        if v == 1 {
            panic!("effect panics once");
        }
        seen.set(v);
    });

    let caught = catch_unwind(AssertUnwindSafe(|| s.set(1)));
    assert!(caught.is_err());
    assert!(!tracking());

    s.set(2);
    assert_eq!(seen.get(), 2);
}

#[test]
fn effects_queued_behind_a_panicking_one_run_on_the_next_flush() {
    let s = state(0);
    let seen = state(0);
    effect(move || {
        if s.get() == 1 {
            panic!("the first effect panics");
        }
    });
    effect(move || seen.set(s.get()));

    let caught = catch_unwind(AssertUnwindSafe(|| s.set(1)));
    assert!(caught.is_err());
    assert_eq!(seen.get(), 0);

    let other = state(0);
    effect(move || {
        other.get();
    });
    other.set(1);
    assert_eq!(seen.get(), 1);
}

#[test]
fn a_panicking_derived_stops_tracking_its_reads() {
    let s = state(0);
    let d = derived(move || {
        if s.get() == 0 {
            panic!("derived panics");
        }
        s.get()
    });

    let caught = catch_unwind(AssertUnwindSafe(|| d.get()));
    assert!(caught.is_err());
    assert!(!tracking());
}

#[test]
fn a_panic_inside_untracked_restores_tracking() {
    let s = state(0);
    let ran = counter();
    let r = ran.clone();
    effect(move || {
        r.fetch_add(1, Ordering::SeqCst);
        let caught = catch_unwind(AssertUnwindSafe(|| {
            untracked(|| panic!("untracked panics"))
        }));
        assert!(caught.is_err());
        s.get();
    });
    assert_eq!(count(&ran), 1);

    s.set(1);
    assert_eq!(count(&ran), 2);
}

// ---- Context provide / inject -----------------------------------------------------------

// Distinct newtypes so a test's context cannot collide with another's by sharing `i32`'s
// `TypeId` — though scope trees are already disjoint, so the parent-chain walk keeps them
// apart regardless.
#[derive(Clone, PartialEq, Debug)]
struct Ctx(i32);
#[derive(Clone, PartialEq, Debug)]
struct Absent;

#[test]
fn a_context_injects_across_an_intervening_scope() {
    // Provided at the root, injected at the leaf, with a middle scope that provides nothing —
    // the value crosses the gap without being threaded through `mid`.
    let root = Scope::new();
    let mid = root.child();
    let leaf = mid.child();

    root.run(|| provide_context(Ctx(7)));
    let got = leaf.run(use_context::<Ctx>);

    assert_eq!(got, Some(Ctx(7)));
    root.dispose();
}

#[test]
fn a_nearer_context_shadows_a_farther_one() {
    // Both root and mid provide a `Ctx`; the leaf's walk stops at the nearer provider.
    let root = Scope::new();
    let mid = root.child();
    let leaf = mid.child();

    root.run(|| provide_context(Ctx(1)));
    mid.run(|| provide_context(Ctx(2)));
    let got = leaf.run(use_context::<Ctx>);

    assert_eq!(got, Some(Ctx(2)));
    root.dispose();
}

#[test]
fn an_absent_context_is_none_not_a_panic() {
    // Nothing up the chain provides an `Absent`, so injection returns `None` rather than
    // faulting — the caller owns what a missing value means.
    let scope = Scope::new();
    let got = scope.run(use_context::<Absent>);

    assert_eq!(got, None);
    scope.dispose();
}

#[test]
fn a_disposed_scope_drops_its_provided_context() {
    // The context map holds the value; disposing the scope must release it, not leak it. A
    // `Weak` outliving the strong `Arc` proves the map actually dropped the box.
    let arc = Arc::new(());
    let weak = Arc::downgrade(&arc);

    let scope = Scope::new();
    scope.run(move || provide_context(arc));
    assert!(weak.upgrade().is_some()); // the context still holds the only strong ref

    scope.dispose();
    assert!(weak.upgrade().is_none()); // dropped along with the scope
}

/// A context whose `Clone` reads a signal, counting the clones it makes.
struct ReadsOnClone(super::Signal<i32>);

impl Clone for ReadsOnClone {
    fn clone(&self) -> Self {
        self.0.update(|n| *n += 1);
        ReadsOnClone(self.0)
    }
}

#[test]
fn a_context_whose_clone_touches_a_signal_is_injected() {
    let clones = within(10, || {
        let clones = state(0);
        let scope = Scope::new();
        let got = scope.run(move || {
            provide_context(ReadsOnClone(clones));
            use_context::<ReadsOnClone>().is_some()
        });
        assert!(got);
        scope.dispose();
        clones.get()
    });
    assert_eq!(clones, 1);
}

// ---- Session routing ----------------------------------------------------------------------
//
// A test thread is outside any inline span, so its writes take the deferred path just like a
// spawned task's. A counting waker stands in for the engine's flush request.

/// Register a session whose waker counts how often it fired.
fn counted_session() -> (SessionId, Arc<AtomicUsize>) {
    let wakes = counter();
    let w = wakes.clone();
    let id = register_session(Arc::new(move || {
        w.fetch_add(1, Ordering::SeqCst);
    }));
    (id, wakes)
}

/// An effect owned by `scope` that reads `s` and counts its runs.
fn counted_effect_in(scope: &Scope, s: super::Signal<i32>) -> Arc<AtomicUsize> {
    let runs = counter();
    let r = runs.clone();
    scope.run(|| {
        effect(move || {
            s.get();
            r.fetch_add(1, Ordering::SeqCst);
        })
    });
    runs
}

#[test]
fn an_off_task_write_defers_to_its_session_until_drained() {
    let (session, wakes) = counted_session();
    let root = Scope::for_session(session);
    let s = state(0);
    let runs = counted_effect_in(&root, s);
    assert_eq!(count(&runs), 1);

    let writer_runs = runs.clone();
    let ran_on_writer = thread::spawn(move || {
        s.set(1);
        count(&writer_runs)
    })
    .join()
    .unwrap();
    assert_eq!(
        ran_on_writer, 1,
        "the effect did not run on the writing thread"
    );
    assert_eq!(count(&wakes), 1);

    flush_session(session);
    assert_eq!(count(&runs), 2);

    root.dispose();
    remove_session(session);
}

#[test]
fn an_off_task_write_through_a_derived_is_checked_on_the_drain() {
    let (session, _wakes) = counted_session();
    let root = Scope::for_session(session);
    let s = state(1);
    let computes = counter();
    let c = computes.clone();
    let positive = root.run(|| {
        derived(move || {
            c.fetch_add(1, Ordering::SeqCst);
            s.get() > 0
        })
    });
    let runs = counter();
    let r = runs.clone();
    root.run(|| {
        effect(move || {
            positive.get();
            r.fetch_add(1, Ordering::SeqCst);
        })
    });

    thread::spawn(move || s.set(2)).join().unwrap();
    assert_eq!(
        count(&computes),
        1,
        "the writing thread recomputed nothing; the check waits for the drain"
    );
    flush_session(session);
    assert_eq!((count(&computes), count(&runs)), (2, 1));

    thread::spawn(move || s.set(-1)).join().unwrap();
    flush_session(session);
    assert_eq!((count(&computes), count(&runs)), (3, 2));

    root.dispose();
    remove_session(session);
}

/// A write from another thread can land while a check settles a node, after the check has
/// refreshed a source and before it marks the node `Clean`. The write finds the node in `Check`
/// already and goes no further, so the check has to notice the source went stale again.
#[test]
fn a_write_landing_while_a_check_settles_still_reaches_the_reader() {
    let (session, _wakes) = counted_session();
    let root = Scope::for_session(session);
    let revision = state(0);
    let poke = state(0);
    let menu = root.run(|| derived(move || revision.get() > 0));
    // Read after `menu` by `items`: its compute stands in for another thread's write landing
    // just after the check of `items` refreshed `menu`.
    let armed = Arc::new(AtomicBool::new(false));
    let a = armed.clone();
    let later = root.run(|| {
        derived(move || {
            poke.get();
            if a.swap(false, Ordering::SeqCst) {
                thread::spawn(move || revision.set(1)).join().unwrap();
            }
        })
    });
    let items = root.run(|| {
        derived(move || {
            let shown = menu.get();
            later.get();
            shown
        })
    });
    let open = root.run(|| derived(move || menu.get()));
    let seen = Arc::new(Mutex::new((false, false)));
    let s = seen.clone();
    root.run(|| effect(move || s.lock().unwrap().0 = items.get()));
    let s = seen.clone();
    root.run(|| effect(move || s.lock().unwrap().1 = open.get()));

    armed.store(true, Ordering::SeqCst);
    thread::spawn(move || poke.set(1)).join().unwrap();
    flush_session(session);
    flush_session(session);

    assert_eq!(
        *seen.lock().unwrap(),
        (true, true),
        "(items, open) as the effects saw them"
    );
    assert!(items.get(), "a read of items afterwards");

    root.dispose();
    remove_session(session);
}

#[test]
fn a_burst_of_off_task_writes_wakes_once_per_drain() {
    let (session, wakes) = counted_session();
    let root = Scope::for_session(session);
    let s = state(0);
    let runs = counted_effect_in(&root, s);

    for v in 1..=5 {
        s.set(v);
    }
    assert_eq!(count(&wakes), 1);
    flush_session(session);
    assert_eq!(count(&runs), 2, "five writes, one rerun");

    // The drain re-armed the gate, so the next write wakes again.
    s.set(6);
    assert_eq!(count(&wakes), 2);

    root.dispose();
    remove_session(session);
}

#[test]
fn child_scopes_inherit_their_session() {
    let (session, wakes) = counted_session();
    let root = Scope::for_session(session);
    let grandchild = root.child().child();
    let s = state(0);
    let runs = counted_effect_in(&grandchild, s);

    s.set(1);
    assert_eq!(count(&runs), 1, "deferred, not run inline");
    assert_eq!(count(&wakes), 1);
    flush_session(session);
    assert_eq!(count(&runs), 2);

    root.dispose();
    remove_session(session);
}

#[test]
fn sessions_route_only_their_own_effects() {
    let (a, a_wakes) = counted_session();
    let (b, b_wakes) = counted_session();
    let (a_root, b_root) = (Scope::for_session(a), Scope::for_session(b));
    let s = state(0);
    let a_runs = counted_effect_in(&a_root, s);
    let other = state(0);
    let b_runs = counted_effect_in(&b_root, other);

    s.set(1);
    assert_eq!(count(&a_wakes), 1);
    assert_eq!(count(&b_wakes), 0, "a write to A's effect does not wake B");

    flush_session(b);
    assert_eq!(count(&a_runs), 1, "draining B does not run A's effect");
    flush_session(a);
    assert_eq!(count(&a_runs), 2);
    assert_eq!(count(&b_runs), 1);

    a_root.dispose();
    b_root.dispose();
    remove_session(a);
    remove_session(b);
}

#[test]
fn removing_one_session_leaves_the_other_routing() {
    let (a, _) = counted_session();
    let (b, b_wakes) = counted_session();
    let (a_root, b_root) = (Scope::for_session(a), Scope::for_session(b));
    let s = state(0);
    let _a_runs = counted_effect_in(&a_root, s);
    let b_runs = counted_effect_in(&b_root, s);

    a_root.dispose();
    remove_session(a);

    s.set(1);
    assert_eq!(count(&b_wakes), 1);
    assert_eq!(count(&b_runs), 1);
    flush_session(b);
    assert_eq!(count(&b_runs), 2);

    b_root.dispose();
    remove_session(b);
}

#[test]
fn an_effect_without_a_session_flushes_inline_while_a_session_exists() {
    // The parallel-test case: one test has an app registered, another writes to its own
    // session-free graph and must still see its effect run immediately.
    let (session, wakes) = counted_session();
    let s = state(0);
    let runs = counter();
    let r = runs.clone();
    effect(move || {
        s.get();
        r.fetch_add(1, Ordering::SeqCst);
    });

    s.set(1);
    assert_eq!(count(&runs), 2);
    assert_eq!(count(&wakes), 0);

    remove_session(session);
}

// ---- Spawning without a runtime ---------------------------------------------------------

#[test]
fn spawning_outside_a_runtime_drops_the_task_instead_of_panicking() {
    // A plain `#[test]` has no Tokio runtime. Both spawn forms must drop the future unrun: the
    // `Arc` it captured goes back to one strong reference, so it was dropped rather than leaked.
    let ran = counter();
    let scope = Scope::new();

    let r = ran.clone();
    scope.spawn(async move {
        r.fetch_add(1, Ordering::SeqCst);
    });
    let r = ran.clone();
    scope.run(|| {
        spawn(async move {
            r.fetch_add(1, Ordering::SeqCst);
        })
    });

    assert_eq!(Arc::strong_count(&ran), 1);
    assert_eq!(count(&ran), 0);
    scope.dispose();
}
