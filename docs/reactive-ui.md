# Reactive UI

`tuidom-ui` is a framework on top of the engine: signals for state, a `view!` template for
building node trees from them, and components for reusing those trees. Terms in **bold** are
defined in the [glossary](GLOSSARY.md#reactive-ui).

The engine stays unaware of all of it. Everything here ends as ordinary engine calls —
`create_box`, `update_style`, `set_text_content`, listeners — so the engine guides still
describe what is on screen. This guide covers what decides which calls happen and when.

## Two layers

The crate is two layers, and only the second knows a `Document` exists.

The **signal runtime** is a reactive graph: values you write, computations that read them,
and side effects that rerun when what they read changes. It is usable and testable with no
document at all.

The **view layer** binds that runtime to engine nodes. A **View** is a description of a
subtree; mounting it creates the nodes and turns each signal read inside it into a
subscription. When a signal changes, only the bindings that read it rerun: one text node's
content, one node's style. Nothing is re-rendered wholesale, and there is no virtual DOM to
diff.

## Signals

A **Signal** holds a value. `state` creates one:

```rust
use tuidom_ui::state;

let count = state(0);
count.set(1);
count.update(|n| *n += 1);
assert_eq!(count.get(), 2);
```

The handle is an index into the runtime's arena, `Copy` and `Send + Sync`, so a closure
captures it with `move` and nothing else. There is no `Arc::clone` before each closure.

`set` does nothing when the new value equals the old one, so writing the same value twice
reruns nothing. `update` mutates in place and always counts as a change, since it never
clones the old value to compare.

`update`'s closure runs with the runtime lock released, so it can read other signals. Since it
mutates the value where it is, it first waits for reads of the signal already running on other
threads to end. While it runs, any other thread that starts a read or write of the same signal
waits until it finishes, so updates from several tasks each apply in turn. Waiting brings the
usual lock-ordering hazard. If two threads each update one signal while they read, or their
closures read, the signal the other is updating, both wait forever. A closure that reads or
writes its own signal on the same thread doesn't wait; it sees the signal as disposed. An
`update` from inside a `with` of the same signal on the same thread can never have the value,
so it logs an error and does nothing.

`get` clones. For a large value, `with` reads through a projection instead:

```rust
let total = tasks.with(|tasks| tasks.len());
```

The projection runs with the runtime lock released, on the value as it was when the read
began, so it can read and write other signals, or this one. A derived read inside it
recomputes if it is stale. A `set` from inside replaces the value for later reads, while the
projection goes on seeing the one it began with.

Two handles are equal when they name the same signal, whatever it holds. That is what lets a
prop hold one, such as an optional `Option<Signal<T>>`, since a prop kept in sync with an
expression compares each new value with the last.

Handles are never reused. A handle to a signal that has been dropped with its scope is inert:
a write does nothing and a read falls back to the default, with a warning. `try_get` and
`try_with` return `None` instead, for code that expects the signal may be gone.

## Derived values and effects

A **Derived** is a memoized computation over signals:

```rust
use tuidom_ui::{derived, state};

let tasks = state(vec![3, 5, 8]);
let total = derived(move || tasks.with(|t| t.iter().sum::<i32>()));
```

Dependencies are found by reading, not declared, and collected again on every run, so a
derived that stops reading a signal behind a branch stops depending on it. It is lazy: a
change marks it stale, and it recomputes on the next read. Anything reading it depends on the
derived itself, so when its inputs change but its value does not, nothing downstream reruns:
a `match flag.get()` in a template keeps its arm, and an effect reading `flag` stays put. That
is why its value type must be `PartialEq`; a recompute equal to the old value keeps the old one.
It is read like a signal, with `get` and `with`, but has no setter. `derived!(expr)` is
shorthand for `derived(move || expr)`.

A write only marks: the signal's readers as stale, everything past them as possibly stale.
Before an effect reruns, it brings the deriveds it read up to date, in the order it read them,
and stops at the first whose value changed; if none did, it does not run. A derived read only
under a condition read before it is never recomputed when the condition has changed too. The
recomputing happens on the event task, when the effects run, even for a write from another
thread.

An **Effect** is a side effect with tracked dependencies. It runs once immediately and again
whenever something it read changes:

```rust
use tuidom_ui::effect;

effect(move || tracing::info!("{} tasks", tasks.with(Vec::len)));
```

Most code never calls `effect` directly; every reactive binding in a view is one. Effects a
write reruns run in the order they were created, so a node's bindings rerun before those of
the nodes mounted inside it, and an effect sees what an ancestor's binding just did. An effect
that writes a signal it reads reschedules itself. The runtime stops such a loop after a fixed
number of passes and logs it, but the effect is still wrong.

### Batching

Each write flushes its effects before returning. `batch` holds the flush until the outermost
batch closes, so a group of writes reruns each affected effect once:

```rust
use tuidom_ui::batch;

batch(|| {
    first.set(a);
    last.set(b);
});
```

Listeners are not batched for you. The screen only paints after a listener returns, so it
never shows a half-done group of writes either way; `batch` saves the effect runs between
them.

## Scopes own everything

A **Scope** owns the signals, deriveds, effects, cleanups and tasks created while it is
entered. Disposing it disposes its child scopes first, runs its cleanups in reverse order, and
aborts its tasks. Every effect in the subtree stops before the first cleanup runs, so a write
that lands during disposal, from a cleanup or another thread, reruns none of them.

You rarely open one. Mounting a view opens a scope, every component body and every `if`,
`match` and `each` branch gets its own, and the free functions `state`, `effect`,
`on_cleanup` and `spawn` attach to whichever scope is current. That is why state created in a
component body disappears when the component unmounts, and why no unmount code needs writing:

```rust
use tuidom_ui::{on_cleanup, spawn};

spawn(async move {
    let data = fetch().await;
    resource.set(Some(data));
});
on_cleanup(move || tracing::info!("closed"));
```

A task from `spawn` is aborted when its scope ends, so an unmounted component stops writing
into state nothing shows. The framework ships no resource type; a task and a signal holding
"loading" or the result are the whole pattern.

A write from the event task, inside a listener or during a mount, flushes in the same frame.
A write from a spawned task or another thread cannot run effects there, so it is handed to the
event task and reaches the screen on the next flush. `App` wires that hand-off; see
[running an app](#running-an-app).

### Which thread runs what

Only effects that belong to an app's session are handed off. An effect belongs to one when it
was created under the app's scope tree: in the root component, or in anything mounted from it.
Any other effect runs right away, on the thread that wrote. That covers effects mounted with a
plain `mount`, created under a scope from `Scope::new`, or created with no scope open, which
is the case inside a `spawn`ed task, since the current scope doesn't follow the task. Inside an
app, the runtime logs a warning the first time a write from off the event task runs one of
these.

A derived recomputes on whichever thread reads it while it is stale, in the middle of that
read.

So a signal write, or a derived read, can run user code on the calling thread. Don't hold a
lock that an effect or derived might take while you write a signal or read a derived. Release
the lock first, or keep the data in a signal instead of behind it. A `std::sync::Mutex` isn't
reentrant, so an effect that locks the mutex its writer holds deadlocks that thread with no
error. Under the single-threaded runtime `#[tokio::test]` uses by default, a task that holds
such a lock across an `.await` hangs the test the same way once the test body flushes an
effect that takes the lock.

## Templates

`view!` is a Rust-like template that lowers to the view layer's builder calls:

```rust
use tuidom_ui::view;

let ui = view! {
    box {
        focusable: true,
        style: frame.get(),
        on_key_press: move |ev| {
            if ev.code == KeyCode::Char('+') {
                count.update(|n| *n += 1);
            }
        },
        text("count: "),
        text(count.get()),
    }
};
```

Inside braces sit attributes (`key: value`) and children, separated by commas. The elements
are `box`, `input`, `canvas` and `image`; `text(..)` is a text node, `frames(..)` cycles text
for a spinner, and `{ expr }` drops in anything that converts to a `View`. `fragment` turns
several views into one with no wrapper node. The macro's rustdoc has the full grammar.

What a value does depends on how it is written. A literal is applied once. Any other
expression becomes its own effect, so it reapplies whenever a signal it read changes. Above,
`text("count: ")` is fixed and `text(count.get())` follows `count`. Style keys always bind
reactively, and event attributes take their closure as the handler. A text node inherits
nothing from its box, so color or bold for text goes on the text: `text(..) { style: s }`.

A `canvas` shows cells the app draws (see [canvas](rendering.md#canvas)). Its `buffer:` is
always bound, so recording the size `on_size_change` reports in a signal the buffer reads
keeps the drawing fitted to the box:

```rust
let size = state((0, 0));
view! {
    canvas {
        style: style! { flex_grow: 1.0 },
        on_size_change: move |ev| size.set((ev.width, ev.height)),
        buffer: draw(size.get()),
    }
}
```

A canvas takes no children, and `buffer:` on any other element is a compile error.

An `image` shows decoded pixels (see [images](rendering.md#images)). Its `source:` is an
`Arc<ImageData>` and its `fit:` an `ImageFit`, both always bound. Returning the `Arc` already
shown changes nothing, so an image kept in a signal is not redrawn or uploaded again when
something else the closure reads changes:

```rust
let photo = state(Arc::new(ImageData::from_bytes(&bytes)?));
view! {
    image {
        style: style! { width: 40 },
        fit: ImageFit::Cover,
        source: photo.get(),
    }
}
```

An image takes no children either, and `source:` or `fit:` on another element is a compile
error.

`text(..)` takes spans too: given a `Vec`, array or slice of `Span`s instead of something
`ToString`, the node is drawn in several styles. A change that only restyles the text patches
the node in place, so a selection in it survives:

```rust
view! {
    box {
        text(highlight(&line.get())),
    }
}
```

Frames take spans the same way, as a list of span lists, and follow the same rule: an array of
string literals is fixed, and any other list binds, setting new frames on the same node when a
signal it read changes. The interval is a `Duration`, never a literal, so it always binds. The
cycle keeps its phase across both:

```rust
view! {
    box {
        frames(snake(width.get()), step.get()),
    }
}
```

Both values are borrowed, as `ToString::to_string(&value)` would borrow them, so a list kept in
a variable is not moved out of the binding. That is also why a frame list has to be a
collection rather than an iterator: `frames((0..8).map(f), d)` needs a `.collect::<Vec<_>>()`,
since an iterator can't be walked through a borrow. The type picks plain text or spans; one that is
neither is a compile error at the value. The builders `spans(...)`, `dyn_spans(...)`,
`span_frames(...)`, `dyn_frames(...)`, `dyn_span_frames(...)` and `dyn_interval(...)` do the same
from code that builds views without the macro.

An attribute key the macro does not know becomes a string attribute on the node, which is
how tests tag nodes (`test_id: "save"`). A misspelled typed key lands there too, silently;
only `on_*` names are checked.

## Structure that changes

Bindings handle values. Three forms let the shape of the tree change too.

`if` and `match` each lower to a **Dynamic Block**: when a signal read by the condition or
scrutinee changes, the block unmounts its content and mounts the new branch in place.

```rust
view! {
    box {
        match tab.get() {
            0 => { tasks_pane() },
            _ => { details_pane() },
        }
    }
}
```

Only reads made while choosing and building the branch are its dependencies. A binding
inside the branch that reads a signal reruns on its own without rebuilding the branch.

Rebuilding has a cost beyond the nodes. Scroll position, focus, selection and running
transitions belong to node identity in the engine ([where state lives](architecture.md#where-state-lives)),
so a branch that is rebuilt loses them. Keep conditions about what is shown, not about
values the branch could bind instead.

`each` lowers to a **Keyed List**, which diffs instead of rebuilding:

```rust
view! {
    box {
        each _, task in tasks.get() key = task.id {
            text(task.title.clone())
        },
    }
}
```

When the collection changes, an item whose key is still present keeps its nodes and is moved
into place; new keys mount and vanished keys unmount. An item's body is built once per key
and never rerun while the key survives, so what it shows only updates through signals it
reads. Above, renaming a task with the same `id` does not change its text; the item has to
read the title from a signal for that. Without `key = …` an `each` keys by position, which
reuses nodes on append but shows stale content when the value at an index changes.

Keys must be unique within the collection. When two items share a key, only the first is
drawn; the later one is dropped with a `tracing` warning, which an app without a subscriber
never sees. Two values that are equal but distinct, such as two blank rows, need something
in the key to tell them apart, often the index.

## Components

A **Component** is a function that builds a subtree, marked `#[component]`:

```rust
use tuidom_ui::{component, state, view, View};

#[component]
fn Counter(start: i32, #[prop(default)] step: i32) -> View {
    let count = state(start.get());
    view! {
        box {
            focusable: true,
            on_click: move || count.update(|n| *n += step.get().max(1)),
            text(count.get()),
        }
    }
}

let ui = view! { Counter { start: 10 } };
```

A PascalCase name in a template instantiates a component; lowercase names are engine
elements. The body runs once, when the component mounts, and is never rerun. That is why
every **Prop** arrives as a signal: `start` is a `Signal<i32>` inside the body, and a prop
change reruns only the bindings that read it.

The call site decides how a prop is fed. A literal (`start: 10`) seeds it once; any other
expression (`start: base.get()`) keeps it synced to the caller's signals, which requires the
type to be `PartialEq`. Such an expression is evaluated again on every change, so it cannot move
a captured value out; build the value in the expression, often with a function call
(`style: frame()`), or clone it. The expression may also be a signal or derived holding the
prop's type (`start: base`), which the prop follows the same way. A prop is required unless `#[prop(default)]`, `#[prop(default = expr)]`
or an `Option<T>` type makes it optional, and leaving out a required prop is a compile error.

### Children and slots

A `children: Children` parameter receives the content written inside the instantiation, and
the body places it with `{ children }`:

```rust
#[component]
fn Card(title: String, children: Children) -> View {
    view! { box { text(title.get()), { children } } }
}

view! { Card { title: "Totals".to_string(), Counter { start: 0 } } }
```

**Children** is a deferred thunk, built where the body places it, so the content mounts under
the component's node and sees the context of the component placing it. It is `Copy`.

More than one piece of caller content needs more `Children` parameters, called slots. The
caller fills each with a view, and `fragment` puts several items in one slot:

```rust
view! {
    StatusBar {
        left: fragment([view! { text("a") }, view! { text("b") }]),
        right: view! { text("c") },
    }
}
```

### Callbacks

A child talks back through a **Callback** prop. The parent passes a closure and the child
calls it:

```rust
#[component]
fn Picker(on_pick: Callback<usize>) -> View {
    view! { box { focusable: true, on_click: move || on_pick.call(3) } }
}

view! { Picker { on_pick: move |n: usize| chosen.set(n) } }
```

A closure written at the call site becomes the callback, and an existing `Callback` passes
through as it is. When the compiler cannot infer the closure's parameter type, annotate it,
as above. `Callback<A, R>` can return a value, which lets a parent hand a child a builder:
a list prop `render: Callback<usize, View>` asks the parent for each row as it needs one.

A callback holds an `Arc`, so it is `Clone` but not `Copy`. A body calling it from several
closures clones it for each, or keeps it in a signal (`state(on_pick)`) that every closure can
copy. `#[prop(default)]` makes a callback optional with a no-op default.

### Bound signals

A parameter declared `Signal<T>` takes the caller's own signal rather than a copy synced from
it, so the component can write back. This is how an input field updates the string its caller
holds:

```rust
#[component]
fn Toggle(on: Signal<bool>) -> View {
    view! { box { focusable: true, on_click: move || on.update(|v| *v = !*v) } }
}

let dark = state(false);
view! { Toggle { on: dark } }
```

### Context

`provide_context` makes a value available to everything below the current scope, and
`use_context` finds the nearest one, keyed by type:

```rust
provide_context(Accent(Color::var("--primary")));
// in any descendant component's body
let accent = use_context::<Accent>();
```

A nearer provider shadows a farther one, and an absent context is `None`. Context is cloned
out with the runtime lock released; a `Copy` signal handle or an `Arc` is the usual payload.

### Props built by hand

`#[component]` generates a `{Name}Props` struct with a `builder()`, which is what `view!` fills.
Code can use it directly: a signal prop's setter takes a signal, a bound `Signal<T>`
parameter's setter takes the caller's signal as a `Bound` (`.on(dark.into())`), and the struct
implements `ComponentProps`, whose `into_view` builds the component:

```rust
let props = CounterProps::builder().start(state(10)).build();
let ui = props.clone().into_view();
// later, while it is mounted
props.assign(CounterProps::builder().start(state(20)).build());
```

A clone shares the props' signals, so `assign` on a clone kept from before mounting updates
the mounted component without its body running again. It moves each of the component's own
signal props across in one batch, skipping a value equal to the current one; callbacks, node
refs, slots and bound signals keep what they mounted with. A component taking `children` also
implements `WithChildren`, whose `set_children` fills that slot. This is what
[routing](routing.md) builds its chains from.

## Reactive bodies

`#[component(reactive)]` lets a body use its signals as plain values:

```rust
#[component(reactive)]
fn Counter(start: i32) -> View {
    let count = state(start);
    let doubled = derived!(count * 2);
    view! {
        box {
            focusable: true,
            on_click: move || count += 1,
            text("{count}, doubled {doubled}"),
        }
    }
}
```

The macro rewrites the body into the explicit form before the compiler sees it. Nothing
changes at runtime, and a line written the explicit way, `count.get()` or
`count.update(..)`, means the same in a reactive body. Plain `#[component]` rewrites nothing.

The macro works from syntax, not types, so it has to be told which names are signals:

- every prop except `children`, callbacks and refs;
- a `let` initialized with `state(..)`, `derived(..)` or `derived!(..)`;
- a `let` with a written `Signal<T>` or `Derived<T>` type, for a signal from anywhere else:
  `let shape: Signal<Shape> = use_shape();`.

Names resolve the way the compiler resolves them. A `let`, a closure parameter, a `match` arm,
an `if let`, a `for` pattern or a nested `fn` that binds the same name hides the signal until
its scope ends. A signal reached through something else, like `app.tab` on a struct of
signals, is not a name, and is read as before with `app.tab.get()`.

A signal name used as a value is read. Inside a closure the read happens when the closure
runs, so `derived(move || count * 2)` tracks `count`, and a handler sees the current value.
A method call or field access reads through `with`: `items.len()` becomes
`items.with(|items| items.len())`, so nothing is cloned. Two things follow from that:

- A mutating method does not compile. `items.push(4)` fails with "cannot borrow `*items` as
  mutable, as it is behind a `&` reference". Mutate with `items.update(|i| i.push(4))`.
- A method returning a borrow does not compile either. `items.first()` fails with "lifetime
  may not live long enough". Copy the value out (`items.first().copied()`) or take a clone
  first (`items.get().iter()`).

The signal's own methods pass through when called with their own number of arguments: `get()`,
`set(v)`, `update(f)`, `with(f)`, `try_get()` and `try_with(f)`. So `items.get(i)` on a
`Signal<Vec<_>>` is `Vec::get`, but a value's own one-argument `set` or `update` is shadowed by
the signal's and is reached through `with` or `update`: `x.update(|x| x.set(v))`.

Writes become `set` and `update`. `count = 5` is `count.set(5)`, and `count += 1`,
`point.x = 3` and `list[0] += 1` each become an `update`.

Inside an `update` closure the signal's value is out of its slot, so a read of the same signal
there sees it as disposed ([signals](#signals)). The macro therefore evaluates a chain's
arguments and indices, and a write's value, into locals ahead of the read or write, so
`count = count + 1` reads `count` before the update begins.

A closure passed along a chain stays where it is, since it would lose its parameter types as a
local, so it runs inside the `with`. It may read signals there, the chain's own included:
`derived!(items.iter().map(|i| i + offset).sum::<i32>())` tracks both `items` and `offset`, since
a `with` runs its closure with the runtime unlocked. Inside a write the same closure would run
inside the `update`, where the signal reads as disposed, so a closure there that reads a signal,
as in `items[|i: &i32| *i == offset] = 0`, is a compile error asking you to read `offset` into a
local first.

Sometimes the handle itself is wanted. A bare signal name passes the handle as a component
prop (`Toggle { on: dark }`) and to an input's `bind_value:`. Anywhere else, `signal!(count)`
passes it: `reset(signal!(count))`. Without that, `reset(count)` reads, and fails with
"expected `Signal<i32>`, found integer".

Templates are rewritten too: attribute values, text, conditions, `each` collections and keys,
and handler closures. A text literal with holes is a reactive format. `"{count} left"`
updates when `count` changes. A hole takes a name and an optional format spec
(`{ratio:.2}`, `{n:>width$}`), `{{` and `}}` are literal braces, and a literal with no holes
stays static.

The standard macros that take expressions have their arguments rewritten: the `format!`
family, `write!`, `writeln!`, the `assert!` family, `dbg!`, `vec!` and `matches!`. An inline
capture of a signal, `format!("{count}")`, reads it. Any other macro, your own included, is
left alone, which is how `signal!` keeps its argument a handle.

## Reaching the document

A component body never sees the `NodeId`s its view creates. Operations that are imperative in
the engine — focusing, scrolling, starting an animation, reading layout — go through a
**NodeRef**:

```rust
use tuidom_ui::{node_ref, on_mount};

let field = node_ref();
on_mount(move || field.focus());
view! { input { ref: field, bind_value: name } }
```

The ref holds the node while that element is mounted and carries the document with it, since
listeners run outside any scope. Read inside an effect, `layout()` and `screen_rect()` rerun it
when the node's geometry changes. They report the frame that just finished, so anything drawn
from them lands a frame later. To place one node beside another, use
[anchored positioning](layout.md#anchored-positioning) instead, which the engine settles in
the same frame.

`on_mount` runs once, after the component's subtree is in the document; the body itself runs
before any of it exists. `use_document` gives a body the document for document-wide calls:
quitting, a root key handler, color variables.

The document's text selection is engine state too. `use_selection()` gives a body the
selection as a `Derived`, which follows every change, and `on_selection_end` runs a handler
each time a drag is released with text selected. Both stop listening when the scope is
disposed. A press on the selected text inside an element reaches its `on_selection_press`:

```rust
use tuidom_ui::{on_selection_end, use_selection};

let selection = use_selection();
on_selection_end(move |_| copied.set(true));
view! {
    box {
        on_selection_press: move |event: &mut SelectionPressEvent| {
            if event.button == MouseButton::Right {
                menu_at.set(Some((event.x, event.y)));
            }
        },
        text(log.get()),
    }
}
```

See [text selection](focus-and-selection.md#acting-on-a-finished-selection) for when each
fires.

`trap_focus: true` on an element traps focus inside it while it is mounted and returns focus to
where it was when it unmounts. The element's style has to make it a
[stacking context](rendering.md#stacking-contexts).

### Portals

`portal { … }` mounts its content as the last children of the document root, so it draws over
everything. A node's `z_index` cannot escape its parent's subtree, so a dropdown or modal has
to live under the root to cover what is around it. The content stays in the scope it was
declared in: it sees that scope's context and unmounts with it.

Color variables follow the node tree, not the scope, so variables declared on an ancestor of
the portal do not reach its content. Content that needs them declares them itself, which is
what the [components](components.md#popups-and-the-palette) do.

## Large collections

`each` materializes every item. For thousands of rows, `virtual_list` materializes only those
in view, through the same keyed differ, and holds open the rest of the scroll range with
spacers:

```rust
use tuidom_ui::{virtual_list, virtual_list_ref};

let list = virtual_list_ref();
let rows = virtual_list(frame(), 1, 2, move || count.get(), move |i| {
    view! { text(format!("row {i}")) }
})
.list_ref(list);
// later, from a key handler
list.scroll_into_view(selected.get());
```

The arguments are the container's style, each item's height, the extra items kept past each
edge, the count (read reactively), and a builder for item `i`. The builder runs when an index
enters the window, so changing data must reach an item through signals it reads. The list
windows over the part of it on screen, so the style only decides whether it scrolls on its
own. That needs a bounded height, as [scrolling](scrolling.md#overflow-does-something-to-layout-not-just-painting)
describes. A list left unbounded is as tall as its content, which suits an outer scroll
container.
`virtual_list_measured` takes an estimated height instead and measures each item once it is
laid out.

Without more, an item is its index. A list that grows at the front, as a transcript paging
older history in at the top does, needs `key`:

```rust
let rows = virtual_list_measured(frame(), 2, 2, move || messages.with(Vec::len), move |i| {
    let message = untracked(|| messages.with(|all| all[i].clone()));
    view! { text(message.body) }
})
.key(move |i| messages.with(|all| all[i].id));
```

Each time the count or a key changes, the list reads every key and finds what moved. A
mounted item whose key survives keeps its node, a measured one its height, and the first item
on screen stays on its row, by moving the offset by whatever went in or came out above it.
Reading every key costs one call per item on each change, not on each scroll; an append,
where the old keys start the new ones, stops there. The rules are those of the engine's
[`scroll_anchor`](scrolling.md#keeping-place-when-content-changes-above): at offset zero
nothing is held, so the inserted items show, and a `scroll_follow_end` list at its end stays
at the end. An app paging in at the top asks for the next page before the view reaches it.

A **VirtualListRef** reaches a mounted list's window math. `scroll_into_view` scrolls the
least distance that shows an item whole. In a measured list, an item not yet laid out is
placed by its estimate, so the scroll can land a little off until the item has been seen.
An item past the end is kept for the list's next count change, which scrolls to it if the new
count reaches it. An app that appends an item and selects it in one batch writes the selection
before the list has the new count, since the count reaches the list through the signals its
closure reads, and this lets the scroll land anyway. The change drops the item either way, and
a later call replaces it.
The [virtualization guide](virtualization.md) covers the window and the measurement cache.

A **virtual grid** windows columns as well as rows, for a collection that is wide as well as
long:

```rust
use tuidom_ui::{virtual_grid, virtual_grid_ref};

let grid = virtual_grid_ref();
let cells = virtual_grid(
    frame(),
    1,
    2,
    move || count.get(),
    move || widths.get(),
    move |row, column| view! { text(format!("{row}:{column}")) },
)
.row(move |i, cells| view! { box { style: row_style(i), { cells } } })
.grid_ref(grid);
```

The arguments are as for `virtual_list`, with a width per column (read reactively) before the
builder, which takes a row and a column. Rows are all one height. Each cell sits in a box of
its column's width that does not shrink, so the columns line up whatever a cell holds. The
overscan counts rows on one axis and columns on the other.

Without `.row`, each row is a plain box. `.row` builds the row box itself, around the row's
cells given as `Children`, so a row can be styled or clicked as a whole. The box has to be
the row height, must not shrink, and must lay its children out as a row.

A **VirtualGridRef** reaches a mounted grid. `scroll_row_into_view` and
`scroll_column_into_view` each scroll one axis the least distance that shows the row or column
whole, `scroll_row_into_view` keeping a row past the last for the next row count change as a
list keeps an item. `column_window()` is the column window, and a binding that reads it reruns when the
window moves, which is how a table's header shows the same columns as its body. The
[virtualization guide](virtualization.md#grids) covers how the two windows combine.

## Running an app

`App` owns the document, mounts the root view, and runs the engine loop:

```rust
use tuidom_ui::App;

#[tokio::main]
async fn main() -> std::io::Result<()> {
    App::new(|| view! { Counter { start: 0 } })
        .on_quit(|| tracing::info!("bye"))
        .run()
        .await
}
```

The root closure runs once, like a component body, and everything it creates belongs to the
root scope, disposed together after the loop returns. `on_quit` runs before that disposal, so
it can still read the app's signals.

`.copy_on_select(true)` turns on the document's
[copy-on-select](focus-and-selection.md#copying-to-the-clipboard): a drag over text copies the
selection to the clipboard on release. It is off by default.

`App` also connects the runtime to the document, so writes from spawned tasks reach the
screen. `mount_on` does that wiring onto a document you provide, without the terminal loop,
and returns an `AppSession` that tears everything down when dropped. That is the piece tests
build on.

## Testing with Harness

`Harness` mounts a view on a headless document through `mount_on`, so a test runs the same
wiring a real app does. It needs the crate's `testing` feature:

```toml
[dev-dependencies]
tuidom-ui = { path = "../tuidom-ui", features = ["testing"] }
```

```rust
use tuidom_ui::testing::Harness;

let mut h = Harness::new(20, 3, || view! { Counter { start: 0 } });
h.click_text("0");
assert_eq!(h.row(0), "1");
```

Every action settles before and after: pending writes flush and frames render until two in a
row match, since a frame can schedule work that only shows on the next one. A virtualized list
learning its viewport is the usual case. So a write from the test body is visible on the next
read with nothing to call.

The screen is read with `row`, `screen` and `cell`. Nodes are found the way a user would, with
`find_text` and `click_text`, or by attribute with `find_attr` for a node tagged in the
template. The clock is frozen and moves only with `advance`, so animations can be checked
partway through. Timers inside spawned tasks use Tokio's clock instead, which
`#[tokio::test(start_paused = true)]` controls.

Unlike the rest of the crate, `Harness` panics on failure, naming the step that failed. It
only runs in tests, where that is a test failure. The headless runtime it drives is covered
in [testing](testing.md).

## Where to go next

- [Components](components.md) — the themed library built on all of this
- [Architecture](architecture.md#where-state-lives) — why node identity matters
- [Virtualization](virtualization.md) — the window math behind `virtual_list`
