//! The scope a listener's handler runs in.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tuidom::Document;
use tuidom::headless::HeadlessRuntime;
use tuidom::style::{Length, Style};

use super::{Mounted, View, boxed, component, dynamic, fragment, mount, on_selection_end, text};
use crate::view::use_document;
use crate::{Signal, effect, provide_context, spawn, state, use_context};

#[derive(Clone, Copy, PartialEq, Debug)]
struct Tag(i32);

/// A box covering the first cells of row 0, so a click can land on it.
fn button(handler: impl Fn() + Send + Sync + 'static) -> View {
    let mut style = Style::new();
    style.width(Length::Cells(4));
    style.height(Length::Cells(1));
    boxed().style(style).on_click(move |_| handler()).into()
}

fn click(rt: &mut HeadlessRuntime) {
    rt.render().unwrap();
    rt.simulate_click(0, 0);
}

/// Mount a component holding a button with `handler`, shown while `shown` is true.
fn mounted_button(
    shown: Signal<bool>,
    handler: impl Fn() + Send + Sync + 'static,
) -> (HeadlessRuntime, Mounted) {
    let doc = Document::new();
    let handler = Arc::new(handler);
    let mounted = mount(
        &doc,
        doc.root(),
        dynamic(move || {
            if !shown.get() {
                return fragment(Vec::<View>::new());
            }
            let handler = handler.clone();
            component(move || {
                provide_context(Tag(1));
                button(move || handler())
            })
        }),
    )
    .unwrap();
    (HeadlessRuntime::new(doc, 10, 1), mounted)
}

/// Lets spawned tasks run, and aborted ones be dropped.
async fn settle() {
    tokio::time::sleep(Duration::from_millis(20)).await;
}

#[test]
fn a_click_handler_finds_its_context_and_the_document() {
    let seen = Arc::new(Mutex::new(None));
    let record = seen.clone();
    let (mut rt, _mounted) = mounted_button(state(true), move || {
        *record.lock().unwrap() = Some((use_context::<Tag>(), use_document().is_some()));
    });
    click(&mut rt);
    assert_eq!(*seen.lock().unwrap(), Some((Some(Tag(1)), true)));
}

#[tokio::test]
async fn a_task_spawned_in_a_handler_lasts_as_long_as_the_component() {
    let shown = state(true);
    let held = Arc::new(());
    let captured = held.clone();
    let (mut rt, _mounted) = mounted_button(shown, move || {
        let held = captured.clone();
        spawn(async move {
            let _held = held;
            std::future::pending::<()>().await;
        });
    });
    click(&mut rt);
    click(&mut rt);
    settle().await;
    // One here, one in the handler and one in each task.
    assert_eq!(Arc::strong_count(&held), 4, "both tasks run");

    shown.set(false);
    settle().await;
    // The block's closure keeps the handler.
    assert_eq!(Arc::strong_count(&held), 2, "aborted with the component");
}

#[test]
fn state_made_in_a_handler_lasts_as_long_as_the_component() {
    let shown = state(true);
    let made = Arc::new(Mutex::new(Vec::new()));
    let record = made.clone();
    let (mut rt, _mounted) = mounted_button(shown, move || {
        record.lock().unwrap().push(state(5));
    });
    click(&mut rt);
    click(&mut rt);
    let made = made.lock().unwrap().clone();
    assert_eq!(made.len(), 2);
    assert!(made.iter().all(|s| s.try_get() == Some(5)));

    shown.set(false);
    assert!(made.iter().all(|s| s.try_get().is_none()));
}

#[test]
fn an_effect_made_in_a_handler_stops_with_the_component() {
    let shown = state(true);
    let tick = state(0);
    let runs = Arc::new(AtomicUsize::new(0));
    let counted = runs.clone();
    let (mut rt, _mounted) = mounted_button(shown, move || {
        let counted = counted.clone();
        effect(move || {
            tick.get();
            counted.fetch_add(1, Ordering::SeqCst);
        });
    });
    click(&mut rt);
    tick.set(1);
    assert_eq!(runs.load(Ordering::SeqCst), 2);

    shown.set(false);
    tick.set(2);
    assert_eq!(runs.load(Ordering::SeqCst), 2);
}

#[test]
fn a_handlers_reads_subscribe_nothing_that_dispatched_it() {
    let read_by_handler = state(0);
    let doc = Document::new();
    let _mounted = mount(
        &doc,
        doc.root(),
        button(move || {
            read_by_handler.get();
        }),
    )
    .unwrap();
    let runs = Arc::new(AtomicUsize::new(0));
    let counted = runs.clone();
    let rt = Mutex::new(HeadlessRuntime::new(doc, 10, 1));
    effect(move || {
        counted.fetch_add(1, Ordering::SeqCst);
        click(&mut rt.lock().unwrap());
    });
    read_by_handler.set(1);
    assert_eq!(runs.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn finished_tasks_of_a_handler_are_let_go() {
    let doc = Document::new();
    let mounted = mount(&doc, doc.root(), button(|| spawn(async {}))).unwrap();
    let mut rt = HeadlessRuntime::new(doc, 10, 1);
    for _ in 0..1000 {
        click(&mut rt);
        tokio::task::yield_now().await;
    }
    let kept = mounted.scope.task_count();
    assert!((1..=8).contains(&kept), "{kept} tasks kept");
}

#[test]
fn a_selection_end_handler_runs_in_the_scope_that_asked_for_it() {
    let doc = Document::new();
    let seen = Arc::new(Mutex::new(None));
    let record = seen.clone();
    let _mounted = mount(
        &doc,
        doc.root(),
        component(move || {
            provide_context(Tag(2));
            on_selection_end(move |_| {
                *record.lock().unwrap() = Some(use_context::<Tag>());
            });
            text("hello world").into()
        }),
    )
    .unwrap();
    let mut rt = HeadlessRuntime::new(doc, 20, 1);
    rt.render().unwrap();
    rt.simulate_mouse_drag((0, 0), (4, 0));
    assert_eq!(*seen.lock().unwrap(), Some(Some(Tag(2))));
}
