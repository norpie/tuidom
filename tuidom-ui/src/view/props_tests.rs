//! Tests for `ComponentProps` and `WithChildren`: props built by hand, mounted, and assigned newer
//! values while the component stays mounted.

use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex};

use tuidom::Document;
use tuidom::headless::HeadlessRuntime;
use tuidom::style::{Length, Style};

use super::{
    Children, View, boxed, dyn_text, dynamic, mount, text, virtual_grid, virtual_grid_ref,
    virtual_list, virtual_list_ref,
};
use crate::testing::Harness;
use crate::{
    Callback, ComponentProps, Derived, Scope, Signal, VirtualGridRef, VirtualListRef, WithChildren,
    derived, effect, state,
};

fn row0(rt: &HeadlessRuntime) -> String {
    let row: String = (0..40)
        .filter_map(|x| rt.cell(x, 0).map(|c| c.text))
        .collect();
    row.trim_end().to_string()
}

/// Props built in a scope of their own and assigned from there, as a caller replacing a mounted
/// component's props would, so the newer props' signals are freed afterwards.
fn assign_built<P: ComponentProps>(mounted: &P, build: impl FnOnce() -> P) {
    let scope = Scope::new();
    let next = scope.run(build);
    mounted.assign(next);
    scope.dispose();
}

static LABEL_BODIES: AtomicI32 = AtomicI32::new(0);
static LABEL_BLOCKS: AtomicI32 = AtomicI32::new(0);

fn count_block(count: Signal<i32>) -> View {
    LABEL_BLOCKS.fetch_add(1, Ordering::SeqCst);
    text(count.get().to_string()).into()
}

#[crate::component]
fn Label(name: String, count: i32) -> View {
    LABEL_BODIES.fetch_add(1, Ordering::SeqCst);
    crate::view! {
        box {
            text(name.get()),
            text(" "),
            { count_block(count) },
        }
    }
}

#[test]
fn assigned_props_update_a_mounted_component_in_place() {
    let doc = Document::new();
    let props = Label::builder()
        .name(state("a".to_string()))
        .count(state(1))
        .build();
    let mounted = mount(&doc, doc.root(), props.clone().into_view()).unwrap();
    let roots = mounted.roots();
    let mut rt = HeadlessRuntime::new(doc, 40, 1);
    rt.render().unwrap();
    assert_eq!(row0(&rt), "a 1");
    let bodies = LABEL_BODIES.load(Ordering::SeqCst);
    let blocks = LABEL_BLOCKS.load(Ordering::SeqCst);

    assign_built(&props, || {
        Label::builder()
            .name(state("b".to_string()))
            .count(state(1))
            .build()
    });
    rt.render().unwrap();
    assert_eq!(row0(&rt), "b 1");
    assert_eq!(
        LABEL_BLOCKS.load(Ordering::SeqCst),
        blocks,
        "an equal value reran a reader"
    );

    assign_built(&props, || {
        Label::builder()
            .name(state("b".to_string()))
            .count(state(2))
            .build()
    });
    rt.render().unwrap();
    assert_eq!(row0(&rt), "b 2");
    assert_eq!(LABEL_BLOCKS.load(Ordering::SeqCst), blocks + 1);
    assert_eq!(LABEL_BODIES.load(Ordering::SeqCst), bodies);
    assert_eq!(mounted.roots(), roots);
}

#[derive(Default)]
struct Opaque(i32);

#[crate::component]
fn ShowOpaque(value: Opaque) -> View {
    dyn_text(move || value.with(|v| v.0.to_string())).into()
}

#[test]
fn a_prop_without_partial_eq_is_assigned_too() {
    let doc = Document::new();
    let props = ShowOpaque::builder().value(state(Opaque(1))).build();
    let _mounted = mount(&doc, doc.root(), props.clone().into_view()).unwrap();
    let mut rt = HeadlessRuntime::new(doc, 40, 1);
    rt.render().unwrap();
    assert_eq!(row0(&rt), "1");

    assign_built(&props, || {
        ShowOpaque::builder().value(state(Opaque(7))).build()
    });
    rt.render().unwrap();
    assert_eq!(row0(&rt), "7");
}

#[crate::component]
fn Reporter(trigger: i32, on_change: Callback<i32>) -> View {
    effect(move || on_change.call(trigger.get()));
    text("").into()
}

#[test]
fn a_callback_prop_keeps_the_closure_it_mounted_with() {
    let doc = Document::new();
    let first = Arc::new(Mutex::new(Vec::new()));
    let second = Arc::new(Mutex::new(Vec::new()));
    let seen = first.clone();
    let props = Reporter::builder()
        .trigger(state(1))
        .on_change(Callback::new(move |n| seen.lock().unwrap().push(n)))
        .build();
    let _mounted = mount(&doc, doc.root(), props.clone().into_view()).unwrap();

    let seen = second.clone();
    assign_built(&props, move || {
        Reporter::builder()
            .trigger(state(2))
            .on_change(Callback::new(move |n| seen.lock().unwrap().push(n)))
            .build()
    });
    assert_eq!(*first.lock().unwrap(), vec![1, 2]);
    assert!(second.lock().unwrap().is_empty());
}

#[crate::component]
fn Editor(value: Signal<i32>) -> View {
    dyn_text(move || value.get().to_string()).into()
}

#[test]
fn a_bound_signal_prop_stays_bound_to_the_caller_it_mounted_with() {
    let doc = Document::new();
    let original = state(1);
    let props = Editor::builder().value(crate::Bound(original)).build();
    let _mounted = mount(&doc, doc.root(), props.clone().into_view()).unwrap();
    let mut rt = HeadlessRuntime::new(doc, 40, 1);

    let other = state(9);
    assign_built(&props, || Editor::builder().value(other.into()).build());
    rt.render().unwrap();
    assert_eq!(row0(&rt), "1");
    assert_eq!(original.get(), 1);
    assert_eq!(other.get(), 9);

    original.set(3);
    rt.render().unwrap();
    assert_eq!(row0(&rt), "3");
}

#[crate::component]
fn Frame(title: String, children: Children) -> View {
    crate::view! {
        box {
            text(title.get()),
            { children },
        }
    }
}

#[test]
fn children_set_on_props_mount_inside_the_component() {
    let doc = Document::new();
    let mut props = Frame::builder().title(state("t:".to_string())).build();
    props.set_children(Children::new(|| text("inside").into()));
    let _mounted = mount(&doc, doc.root(), props.into_view()).unwrap();
    let mut rt = HeadlessRuntime::new(doc, 40, 1);
    rt.render().unwrap();
    assert_eq!(row0(&rt), "t:inside");
}

#[test]
fn props_mount_without_a_view_template() {
    let doc = Document::new();
    let props = ShowOpaque::builder().value(state(Opaque(5))).build();
    let view = boxed()
        .child(props.into_view())
        .child(dynamic(|| text("!").into()));
    let _mounted = mount(&doc, doc.root(), view).unwrap();
    let mut rt = HeadlessRuntime::new(doc, 40, 1);
    rt.render().unwrap();
    assert_eq!(row0(&rt), "5!");
}

#[crate::component]
fn Lists(list: VirtualListRef, grid: VirtualGridRef) -> View {
    let mut style = Style::new();
    style.width(Length::Cells(6));
    style.height(Length::Cells(2));
    let rows = virtual_list(|| 10, |i| text(i.to_string()).into()).style(style.clone());
    let cells = virtual_grid(
        || 10,
        || vec![3, 3],
        |row, column| text(format!("{row}{column}")).into(),
    )
    .style(style);
    boxed()
        .child(rows.list_ref(list))
        .child(cells.grid_ref(grid))
        .into()
}

#[test]
fn virtual_list_and_grid_refs_are_passed_as_they_are() {
    let list = virtual_list_ref();
    let grid = virtual_grid_ref();
    let _h = Harness::new(10, 4, move || {
        crate::view! { Lists { list: list, grid: grid } }
    });
    assert!(list.node().is_some());
    assert!(grid.node().is_some());
}

/// Calls both of its callbacks with 3 when it mounts, and shows whether the optional one is there.
#[crate::component]
fn Callers(plain: Callback<u32>, maybe: Option<Callback<u32>>) -> View {
    plain.call(3);
    if let Some(maybe) = &maybe {
        maybe.call(3);
    }
    text(if maybe.is_some() { "some" } else { "none" }).into()
}

fn mounted_row(view: fn(Signal<u32>) -> View, seen: Signal<u32>) -> String {
    let mut h = Harness::new(10, 1, move || view(seen));
    h.row(0)
}

#[test]
fn an_optional_callback_takes_a_closure_a_callback_an_option_or_nothing() {
    let seen = state(0);
    let row = mounted_row(
        |seen| {
            crate::view! {
                Callers {
                    plain: move |n| seen.set(n),
                    maybe: move |n| seen.update(|s| *s += n),
                }
            }
        },
        seen,
    );
    assert_eq!((row.as_str(), seen.get()), ("some", 6));

    // Closures that take no argument.
    let seen = state(0);
    let row = mounted_row(
        |seen| {
            crate::view! {
                Callers {
                    plain: move || seen.set(1),
                    maybe: move || seen.update(|s| *s += 1),
                }
            }
        },
        seen,
    );
    assert_eq!((row.as_str(), seen.get()), ("some", 2));

    let seen = state(0);
    let row = mounted_row(
        |seen| {
            let add = Callback::new(move |n| seen.update(|s| *s += n));
            let held = add.clone();
            crate::view! { Callers { plain: held, maybe: add } }
        },
        seen,
    );
    assert_eq!((row.as_str(), seen.get()), ("some", 6));

    let seen = state(0);
    let row = mounted_row(
        |seen| {
            let add = Callback::new(move |n| seen.update(|s| *s += n));
            let optional = Some(add.clone());
            crate::view! { Callers { plain: add, maybe: optional } }
        },
        seen,
    );
    assert_eq!((row.as_str(), seen.get()), ("some", 6));

    let seen = state(0);
    let row = mounted_row(
        |seen| crate::view! { Callers { plain: move |n| seen.set(n), maybe: None } },
        seen,
    );
    assert_eq!((row.as_str(), seen.get()), ("none", 3));

    let seen = state(0);
    let row = mounted_row(
        |seen| crate::view! { Callers { plain: move |n| seen.set(n) } },
        seen,
    );
    assert_eq!((row.as_str(), seen.get()), ("none", 3));
}

#[crate::component]
fn Total(total: Derived<i64>) -> View {
    dyn_text(move || total.get().to_string()).into()
}

#[crate::component(reactive)]
fn ReactiveTotal(total: Derived<i64>) -> View {
    crate::view! { text("{total}") }
}

#[test]
fn a_derived_prop_follows_the_derived() {
    let count = state(1);
    let doubled = derived(move || count.get() * 2);
    let mut h = Harness::new(10, 2, move || {
        crate::view! {
            box {
                Total { total: doubled },
                ReactiveTotal { total: doubled },
            }
        }
    });
    assert_eq!(h.row(0), "22");

    count.set(4);
    assert_eq!(h.row(0), "88");
}

#[crate::component]
fn Literals(owned: String, borrowed: &'static str, wide: i64, narrow: u8) -> View {
    dyn_text(move || {
        format!(
            "{} {} {} {}",
            owned.get(),
            borrowed.get(),
            wide.get(),
            narrow.get()
        )
    })
    .into()
}

mod shelf {
    use crate::{View, component, view};

    /// A spine with its title.
    #[component]
    pub(super) fn Spine(title: String) -> View {
        view! { text(title.get()) }
    }
}

mod reader {
    use super::shelf::Spine;
    use crate::{ComponentProps, View, state, view};

    pub(super) fn from_template() -> View {
        view! { Spine { title: "a" } }
    }

    pub(super) fn by_hand() -> View {
        Spine::builder()
            .title(state("b".to_string()))
            .build()
            .into_view()
    }
}

#[test]
fn a_component_s_name_is_all_another_module_imports() {
    let mut h = Harness::new(10, 2, || {
        boxed()
            .child(reader::from_template())
            .child(reader::by_hand())
    });
    assert_eq!(h.row(0), "ab");
}

#[test]
fn a_component_can_be_declared_in_a_function_body() {
    #[crate::component]
    fn Local(n: u8) -> View {
        dyn_text(move || n.get().to_string()).into()
    }

    let mut h = Harness::new(10, 1, || crate::view! { Local { n: 7 } });
    assert_eq!(h.row(0), "7");
}

/// The props under a false `cfg` have a type that does not exist, so any trace of them left in the
/// expansion fails to compile.
#[crate::component]
fn Gated(
    #[cfg(test)] kept: u8,
    #[cfg(any())] dropped: NoSuchType,
    #[cfg(test)]
    #[prop(default = 2)]
    kept_optional: u8,
    #[cfg(any())]
    #[prop(default)]
    dropped_optional: NoSuchType,
    #[cfg(test)]
    #[cfg(any())]
    dropped_by_the_second: NoSuchType,
    #[cfg(any())] children: Children,
) -> View {
    dyn_text(move || format!("{}{}", kept.get(), kept_optional.get())).into()
}

#[crate::component]
fn AllGated(#[cfg(any())] gone: NoSuchType) -> View {
    text("-").into()
}

#[test]
fn a_cfg_on_a_parameter_removes_or_keeps_its_prop() {
    let mut h = Harness::new(10, 1, || {
        crate::view! {
            box {
                Gated { kept: 1 },
                Gated { kept: 3, kept_optional: 4 },
                AllGated {},
            }
        }
    });
    assert_eq!(h.row(0), "1234-");
}

#[test]
fn a_cfg_d_prop_is_assigned() {
    let doc = Document::new();
    let props = Gated::builder().kept(state(1)).build();
    let _mounted = mount(&doc, doc.root(), props.clone().into_view()).unwrap();
    let mut rt = HeadlessRuntime::new(doc, 40, 1);

    assign_built(&props, || Gated::builder().kept(state(5)).build());
    rt.render().unwrap();
    assert_eq!(row0(&rt), "52");
}

mod documented {
    #![deny(missing_docs, unused_variables)]

    use crate::{View, component, text};

    /// A note.
    #[component]
    pub(super) fn Note(
        /// What it says.
        body: &'static str,
        /// A second line of this comment,
        /// and a third.
        #[allow(unused_variables)]
        unread: u8,
        #[expect(unused_variables)] unread_too: u8,
    ) -> View {
        text(body.get()).into()
    }
}

#[test]
fn a_parameter_takes_doc_comments_and_lint_levels() {
    use documented::Note;

    let mut h = Harness::new(10, 1, || {
        crate::view! { Note { body: "n", unread: 0, unread_too: 0 } }
    });
    assert_eq!(h.row(0), "n");
}

#[test]
fn literals_fill_props_of_their_type_and_strings_of_either_kind() {
    let mut h = Harness::new(20, 1, || {
        crate::view! { Literals { owned: "a", borrowed: "b", wide: 5000000000, narrow: 7 } }
    });
    assert_eq!(h.row(0), "a b 5000000000 7");
}
