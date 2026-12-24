//! What the closures of dynamic blocks and keyed items can do when they run again, after the
//! first mount.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use tuidom::Document;
use tuidom::headless::HeadlessRuntime;
use tuidom::style::Style;

use super::{Mounted, View, boxed, component, dynamic, fragment, keyed, mount, on_mount, text};
use crate::view::use_document;
use crate::{Signal, effect, on_cleanup, provide_context, state, use_context};

#[derive(Clone, Copy, PartialEq, Debug)]
struct Outer(i32);
#[derive(Clone, Copy)]
struct Inner(i32);

#[derive(Clone, Copy)]
enum Rebuilt {
    Block,
    Item,
}

/// Mount, under a provider of [`Outer`], a dynamic block or a keyed list that holds `build`'s
/// view while `shown` is true.
fn rebuilt(
    doc: &Document,
    kind: Rebuilt,
    shown: Signal<bool>,
    build: impl Fn() -> View + Send + Sync + 'static,
) -> Mounted {
    let build = Arc::new(build);
    let view = component(move || {
        provide_context(Outer(1));
        match kind {
            Rebuilt::Block => dynamic(move || {
                if shown.get() {
                    build()
                } else {
                    fragment(Vec::<View>::new())
                }
            }),
            Rebuilt::Item => keyed(move || {
                let build = build.clone();
                shown.get().then_some(("key", move || build()))
            }),
        }
    });
    mount(doc, doc.root(), view).unwrap()
}

fn row0(doc: &Document) -> String {
    let mut rt = HeadlessRuntime::new(doc.clone(), 10, 1);
    rt.render().unwrap();
    (0..10)
        .filter_map(|x| rt.cell(x, 0).map(|c| c.text))
        .collect::<String>()
        .trim_end()
        .to_string()
}

fn finds_context_and_document(kind: Rebuilt) {
    let doc = Document::new();
    let shown = state(false);
    let seen = Arc::new(Mutex::new(None));
    let record = seen.clone();
    let _mounted = rebuilt(&doc, kind, shown, move || {
        *record.lock().unwrap() = Some((use_context::<Outer>(), use_document().is_some()));
        text("x").into()
    });
    shown.set(true);
    assert_eq!(*seen.lock().unwrap(), Some((Some(Outer(1)), true)));
}

#[test]
fn a_rebuilt_block_finds_context_and_the_document() {
    finds_context_and_document(Rebuilt::Block);
}

#[test]
fn a_later_keyed_item_finds_context_and_the_document() {
    finds_context_and_document(Rebuilt::Item);
}

fn provides_to_what_it_builds(kind: Rebuilt) {
    let doc = Document::new();
    let shown = state(false);
    let _mounted = rebuilt(&doc, kind, shown, || {
        provide_context(Inner(7));
        component(|| text(use_context::<Inner>().map_or(0, |i| i.0).to_string()).into())
    });
    shown.set(true);
    assert_eq!(row0(&doc), "7");
}

#[test]
fn a_rebuilt_block_provides_context_to_what_it_builds() {
    provides_to_what_it_builds(Rebuilt::Block);
}

#[test]
fn a_later_keyed_item_provides_context_to_what_it_builds() {
    provides_to_what_it_builds(Rebuilt::Item);
}

fn cleans_up_when_it_goes(kind: Rebuilt) {
    let doc = Document::new();
    let shown = state(false);
    let cleaned = Arc::new(AtomicUsize::new(0));
    let counted = cleaned.clone();
    let _mounted = rebuilt(&doc, kind, shown, move || {
        let counted = counted.clone();
        on_cleanup(move || {
            counted.fetch_add(1, Ordering::SeqCst);
        });
        text("x").into()
    });
    shown.set(true);
    assert_eq!(cleaned.load(Ordering::SeqCst), 0);
    shown.set(false);
    assert_eq!(cleaned.load(Ordering::SeqCst), 1);
}

#[test]
fn a_rebuilt_block_cleans_up_on_the_next_rebuild() {
    cleans_up_when_it_goes(Rebuilt::Block);
}

#[test]
fn a_later_keyed_item_cleans_up_when_its_key_leaves() {
    cleans_up_when_it_goes(Rebuilt::Item);
}

fn mounts_with_its_nodes_in_place(kind: Rebuilt) {
    let doc = Document::new();
    let shown = state(false);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (record, held) = (seen.clone(), doc.clone());
    let _mounted = rebuilt(&doc, kind, shown, move || {
        let (record, doc) = (record.clone(), held.clone());
        on_mount(move || {
            let nodes = doc.children(doc.root()).len();
            record.lock().unwrap().push(nodes);
        });
        text("x").into()
    });
    shown.set(true);
    // The text and the marker after it.
    assert_eq!(*seen.lock().unwrap(), vec![2]);
}

#[test]
fn a_rebuilt_block_runs_on_mount_with_its_nodes_in_place() {
    mounts_with_its_nodes_in_place(Rebuilt::Block);
}

#[test]
fn a_later_keyed_item_runs_on_mount_with_its_nodes_in_place() {
    mounts_with_its_nodes_in_place(Rebuilt::Item);
}

fn stops_its_effect_when_it_goes(kind: Rebuilt) {
    let doc = Document::new();
    let shown = state(false);
    let tick = state(0);
    let runs = Arc::new(AtomicUsize::new(0));
    let counted = runs.clone();
    let _mounted = rebuilt(&doc, kind, shown, move || {
        let counted = counted.clone();
        effect(move || {
            tick.get();
            counted.fetch_add(1, Ordering::SeqCst);
        });
        text("x").into()
    });
    shown.set(true);
    tick.set(1);
    assert_eq!(runs.load(Ordering::SeqCst), 2);
    shown.set(false);
    tick.set(2);
    assert_eq!(runs.load(Ordering::SeqCst), 2);
}

#[test]
fn a_rebuilt_blocks_effect_stops_with_it() {
    stops_its_effect_when_it_goes(Rebuilt::Block);
}

#[test]
fn a_later_keyed_items_effect_stops_with_it() {
    stops_its_effect_when_it_goes(Rebuilt::Item);
}

#[test]
fn state_made_in_a_keyed_items_closure_lasts_as_long_as_the_item() {
    let doc = Document::new();
    let order = state(vec!["a", "b"]);
    let made = Arc::new(Mutex::new(Vec::new()));
    let record = made.clone();
    let _mounted = mount(
        &doc,
        doc.root(),
        keyed(move || {
            let record = record.clone();
            order.get().into_iter().map(move |key| {
                let record = record.clone();
                (key, move || -> View {
                    let own = state(key.to_string());
                    record.lock().unwrap().push(own);
                    text(key).into()
                })
            })
        }),
    )
    .unwrap();

    order.set(vec!["b", "a"]);
    order.set(vec!["b", "a", "c"]);
    let values: Vec<_> = made.lock().unwrap().iter().map(|s| s.try_get()).collect();
    // Items mount right to left, and survivors are not built again.
    assert_eq!(
        values,
        ["b", "a", "c"].map(|key| Some(key.to_string())).to_vec()
    );

    order.set(vec!["c"]);
    let values: Vec<_> = made.lock().unwrap().iter().map(|s| s.try_get()).collect();
    assert_eq!(values, vec![None, None, Some("c".to_string())]);
}

#[test]
fn the_old_content_is_gone_before_the_closure_runs_again() {
    let doc = Document::new();
    let round = state(0);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (record, held) = (seen.clone(), doc.clone());
    let _mounted = mount(
        &doc,
        doc.root(),
        dynamic(move || {
            record
                .lock()
                .unwrap()
                .push(held.children(held.root()).len());
            text(round.get().to_string()).into()
        }),
    )
    .unwrap();
    round.set(1);
    // Only the marker, both times.
    assert_eq!(*seen.lock().unwrap(), vec![1, 1]);
}

fn discards_the_callbacks_of_a_panicking_mount(kind: Rebuilt) {
    let doc = Document::new();
    let shown = state(false);
    let held = Arc::new(());
    let captured = held.clone();
    let _mounted = rebuilt(&doc, kind, shown, move || {
        let captured = captured.clone();
        on_mount(move || drop(captured));
        component(|| panic!("content panics while mounting"))
    });
    shown.set(true);
    // One here and one in the closure that builds the content.
    assert_eq!(Arc::strong_count(&held), 2);
}

#[test]
fn a_panicking_rebuild_leaves_no_on_mount_queued() {
    discards_the_callbacks_of_a_panicking_mount(Rebuilt::Block);
}

#[test]
fn a_panicking_keyed_item_leaves_no_on_mount_queued() {
    discards_the_callbacks_of_a_panicking_mount(Rebuilt::Item);
}

#[test]
fn a_panicking_on_mount_does_not_stop_the_next() {
    let doc = Document::new();
    let ran = Arc::new(AtomicUsize::new(0));
    let counted = ran.clone();
    let _mounted = mount(
        &doc,
        doc.root(),
        component(move || {
            on_mount(|| panic!("on_mount panics"));
            on_mount(move || {
                counted.fetch_add(1, Ordering::SeqCst);
            });
            text("x").into()
        }),
    )
    .unwrap();
    assert_eq!(ran.load(Ordering::SeqCst), 1);
    assert_eq!(row0(&doc), "x");
}

#[test]
fn content_that_panics_while_mounting_leaves_no_focus_trap() {
    let doc = Document::new();
    let round = state(0);
    let _mounted = mount(
        &doc,
        doc.root(),
        dynamic(move || {
            let broken = round.get() == 1;
            let mut trapping = Style::new();
            trapping.stacking_context(true);
            boxed()
                .style(trapping)
                .trap_focus(round.get() > 0)
                .child(component(move || {
                    if broken {
                        panic!("content panics while mounting");
                    }
                    text("ok").into()
                }))
                .into()
        }),
    )
    .unwrap();

    // A depth of 1 is the root's context alone.
    round.set(1);
    assert_eq!(doc.focus_context_depth(), 1);
    assert_eq!(doc.children(doc.root()).len(), 1);

    round.set(2);
    assert_eq!(doc.focus_context_depth(), 2);
    assert_eq!(row0(&doc), "ok");
}

#[test]
fn a_keyed_item_that_panicked_is_tried_again_on_the_next_pass() {
    let doc = Document::new();
    let keys = state(vec!["a"]);
    let tries = Arc::new(AtomicUsize::new(0));
    let counted = tries.clone();
    let _mounted = mount(
        &doc,
        doc.root(),
        keyed(move || {
            let counted = counted.clone();
            keys.get().into_iter().map(move |key| {
                let counted = counted.clone();
                (key, move || -> View {
                    if key == "b" && counted.fetch_add(1, Ordering::SeqCst) == 0 {
                        panic!("item panics once");
                    }
                    text(key).into()
                })
            })
        }),
    )
    .unwrap();

    keys.set(vec!["a", "b"]);
    assert_eq!(doc.children(doc.root()).len(), 2);

    keys.set(vec!["b", "a"]);
    assert_eq!(tries.load(Ordering::SeqCst), 2);
    assert_eq!(doc.children(doc.root()).len(), 3);
}

#[test]
fn on_mount_from_an_on_mount_callback_runs_too() {
    let doc = Document::new();
    let ran = Arc::new(AtomicUsize::new(0));
    let counted = ran.clone();
    let _mounted = mount(
        &doc,
        doc.root(),
        component(move || {
            on_mount(move || {
                on_mount(move || {
                    on_mount(move || {
                        counted.fetch_add(1, Ordering::SeqCst);
                    })
                })
            });
            text("x").into()
        }),
    )
    .unwrap();
    assert_eq!(ran.load(Ordering::SeqCst), 1);
}

/// The write is made during the list's first run, which is outside any flush.
#[test]
fn an_item_that_changes_its_list_from_on_mount_leaves_only_the_new_items() {
    let doc = Document::new();
    let items = state(vec!["a"]);
    let mounted = mount(
        &doc,
        doc.root(),
        keyed(move || {
            items.get().into_iter().map(move |key| {
                (key, move || -> View {
                    if key == "a" {
                        on_mount(move || items.set(vec!["b", "c"]));
                    }
                    text(key).into()
                })
            })
        }),
    )
    .unwrap();
    assert_eq!(doc.children(doc.root()).len(), 3);

    mounted.unmount();
    assert_eq!(doc.children(doc.root()).len(), 0);
}

/// The block's first run is not inside a flush; the run its own content asks for waits for it.
#[test]
fn content_that_reruns_its_block_from_on_mount_is_replaced() {
    let doc = Document::new();
    let ready = state(false);
    let mounted = mount(
        &doc,
        doc.root(),
        dynamic(move || {
            let was = ready.get();
            component(move || {
                if !was {
                    on_mount(move || ready.set(true));
                }
                text(if was { "B" } else { "A" }).into()
            })
        }),
    )
    .unwrap();
    assert_eq!(row0(&doc), "B");
    assert_eq!(doc.children(doc.root()).len(), 2);

    mounted.unmount();
    assert_eq!(doc.children(doc.root()).len(), 0);
}

/// The closure's write during the first run is followed by a second run, which replaces the
/// content of the first.
#[test]
fn a_block_whose_closure_reruns_it_keeps_only_the_newer_content() {
    let doc = Document::new();
    let n = state(0);
    let mounted = mount(
        &doc,
        doc.root(),
        dynamic(move || {
            let value = n.get();
            if value == 0 {
                n.set(1);
            }
            text(value.to_string()).into()
        }),
    )
    .unwrap();
    assert_eq!(row0(&doc), "1");
    assert_eq!(doc.children(doc.root()).len(), 2);

    n.set(2);
    assert_eq!(row0(&doc), "2");
    assert_eq!(doc.children(doc.root()).len(), 2);

    mounted.unmount();
    assert_eq!(doc.children(doc.root()).len(), 0);
}
