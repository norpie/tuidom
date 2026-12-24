use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use tuidom::event::{MouseButton, SelectionPressEvent};
use tuidom::style::{FlexDirection, Style};

use super::{View, on_selection_end, use_selection};
use crate::testing::Harness;
use crate::{Signal, effect, state, view};

fn column() -> Style {
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style
}

/// "selected" or "none" from `use_selection`, counting selection ends into `ends`.
fn watcher(ends: Signal<usize>) -> View {
    let selection = use_selection();
    on_selection_end(move |_| ends.update(|n| *n += 1));
    view! {
        text(if selection.get().is_some() { "selected" } else { "none" })
    }
}

/// A selectable line, shown while `line` is true, over the watcher, shown while `watching`
/// is.
fn harness(line: Signal<bool>, watching: Signal<bool>, ends: Signal<usize>) -> Harness {
    Harness::new(20, 3, move || {
        view! {
            box {
                style: column(),
                box {
                    if line.get() {
                        text("hello world")
                    }
                },
                if watching.get() {
                    { watcher(ends) }
                },
            }
        }
    })
}

#[test]
fn use_selection_follows_a_drag_a_clear_and_pruning() {
    let line = state(true);
    let mut h = harness(line, state(true), state(0));
    assert_eq!(h.row(1), "none");

    h.drag((0, 0), &[(4, 0)]);
    assert_eq!(h.row(1), "selected");
    h.click(8, 0);
    assert_eq!(h.row(1), "none");

    h.drag((0, 0), &[(4, 0)]);
    assert_eq!(h.row(1), "selected");
    // Without the line its row collapses, and the label moves up.
    line.set(false);
    assert_eq!(h.row(0), "none");
    assert_eq!(h.document().selection(), None);
}

#[test]
fn use_selection_starts_from_the_current_selection() {
    let watching = state(false);
    let mut h = harness(state(true), watching, state(0));
    h.drag((0, 0), &[(4, 0)]);
    watching.set(true);
    assert_eq!(h.row(1), "selected");
}

#[test]
fn on_selection_end_runs_once_per_drag_and_stops_after_unmount() {
    let (watching, ends) = (state(true), state(0));
    let mut h = harness(state(true), watching, ends);

    h.drag((0, 0), &[(2, 0), (4, 0)]);
    assert_eq!(ends.get(), 1);
    h.click(8, 0);
    assert_eq!(ends.get(), 1);

    watching.set(false);
    assert_eq!(h.row(1), "");
    h.drag((0, 0), &[(4, 0)]);
    assert_eq!(ends.get(), 1);
}

#[test]
fn signals_written_on_a_selection_end_rerun_effects_in_the_same_step() {
    let seen = Arc::new(AtomicUsize::new(0));
    let seen_in_effect = seen.clone();
    let mut h = Harness::new(20, 3, move || {
        let ends = state(0usize);
        on_selection_end(move |_| ends.update(|n| *n += 1));
        let seen = seen_in_effect.clone();
        effect(move || seen.store(ends.get(), Ordering::SeqCst));
        view! { text("hello world") }
    });

    // Straight through the runtime, so nothing pumps queued flushes in between.
    h.runtime().simulate_mouse_drag((0, 0), (4, 0));
    assert_eq!(seen.load(Ordering::SeqCst), 1);
}

#[test]
fn an_element_hears_a_press_on_the_selection_inside_it() {
    let presses = Arc::new(Mutex::new(Vec::new()));
    let recorded = presses.clone();
    let mut h = Harness::new(20, 3, move || {
        let recorded = recorded.clone();
        view! {
            box {
                on_selection_press: move |event: &mut SelectionPressEvent| {
                    recorded.lock().unwrap().push((event.button, event.selection));
                },
                text("hello world"),
            }
        }
    });

    h.drag((0, 0), &[(4, 0)]);
    let selection = h.document().selection().unwrap();
    h.runtime().simulate_mouse_down(2, 0, MouseButton::Right);
    h.runtime().simulate_mouse_up(2, 0, MouseButton::Right);
    h.runtime().simulate_mouse_down(8, 0, MouseButton::Right);
    assert_eq!(
        *presses.lock().unwrap(),
        vec![(MouseButton::Right, selection)]
    );
}
