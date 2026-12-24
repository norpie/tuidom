# Reactive UI

`tuidom-ui` is a framework on top of the engine: signals for state, a `view!` template for
building node trees from them, and components for reusing those trees. Terms in **bold** are
defined in the [glossary](GLOSSARY.md#reactive-ui).

The engine stays unaware of all of it. Everything here ends as ordinary engine calls —
`create_box`, `update_style`, `set_text_content`, listeners — so the engine guides still
describe what is on screen. This guide covers what decides which calls happen and when.

## Setup

An app on the framework needs `tuidom-ui` and Tokio:

```toml
[dependencies]
tuidom-ui = "0.1"
tokio = { version = "1", features = ["rt-multi-thread", "macros"] }
```

The engine is re-exported as `tuidom_ui::tuidom`, so its types come from there, `style!`
included: `use tuidom_ui::tuidom::style;`. `view!`, `#[component]` and `style!` follow your
manifest, so they also work when a dependency is renamed.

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

That fallback is why `get` and `with` need a value type that is `Default`. A signal holding any
other type is read with `try_get` and `try_with`.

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
A `PartialEq` for a value kept in a signal or derived must not itself read or write signals,
because a signal's `set` compares while it holds the runtime's lock, and touching a signal there
deadlocks. A derived is read like a signal, with `get` and `with`, but has no setter.
`derived!(expr)` is shorthand for `derived(move || expr)`.

A write only marks: the signal's readers as stale, everything past them as possibly stale.
Before an effect reruns, it brings the deriveds it read up to date, in the order it read them,
and stops at the first whose value changed; if none did, it does not run. A derived read only
under a condition read before it is never recomputed when the condition has changed too. The
recomputing happens on the event task, when the effects run, even for a write from another
thread.

There is one exception. If writes from other threads make those deriveds stale again each time
they are brought up to date, the effect reruns after eight rounds even if no value changed, so
that endless writes can't hold up the event task. For a dynamic block that means new nodes,
without the focus and scroll position of the old ones. It takes a thread writing almost without
pause: have such a thread collect its changes and write them at intervals.

An **Effect** is a side effect with tracked dependencies. It runs once immediately and again
whenever something it read changes:

```rust
use tuidom_ui::effect;

effect(move || tracing::info!("{} tasks", tasks.with(Vec::len)));
```

Most code never calls `effect` directly; every reactive binding in a view is one. Effects a
write reruns run in the order they were created, so a node's bindings rerun before those of
the nodes mounted inside it, and an effect sees what an ancestor's binding just did. An effect
that writes a signal it reads runs again once the current run has ended, never inside it. One
that keeps doing so is stopped after a fixed number of passes and logged, but the effect is
still wrong.

### Reading without subscribing

`get_untracked` and `with_untracked` read a signal or derived without the running derived or
effect subscribing to it. Only that handle is left out: what a `with_untracked` closure reads
of other signals subscribes as usual. To cover a whole expression, wrap it in `untracked`:

```rust
use tuidom_ui::{effect, untracked};

effect(move || tracing::info!("{} of {}", done.get(), total.get_untracked()));
effect(move || tracing::info!("{} left", untracked(|| total.get() - done.get())));
```

A read in a listener subscribes nothing, so plain `get` and `with` are enough there.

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

The same holds off the event task: a batch in a spawned task hands its effects to the event
task only once it has closed, so they never run between two of its writes. The values change at
once, though, so an effect that runs meanwhile for another reason sees the writes made so far.
State that has to be seen together belongs in one signal. An effect the batch has woken waits for
it to close, even when a listener writes something it reads, so slow work goes before the batch
rather than inside it.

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

### What runs in which scope

Code that runs again later has a scope too, so context, cleanups, state and tasks work there as
they do in a component body:

- **Each run of an effect** has its own scope, disposed before the next run and with the effect.
  A cleanup made in a run undoes that run, and a nested effect, signal or task made in it is gone
  when the next one starts. An `if` or `match` is an effect underneath, so the old branch's
  content is disposed before the new branch is built.
- **An item of an `each`** has a scope that lasts while its key does. What the collection
  expression itself creates lasts only until the list is evaluated again, so an item's own state
  belongs in its body.
- **A derived's computation** runs in the scope the derived was made in, whoever reads it. What it
  creates lasts as long as the derived's owner, and adds up with each recompute.
- **A listener** runs in the scope its element is mounted in.
- **A cleanup** runs with no scope open, since the one it belongs to is ending.

A listener doesn't get a scope per call, since a task it spawned would then be aborted by the next
click. State, effects and cleanups made in a listener therefore add up until the element's scope
ends; only finished tasks are let go sooner. A listener that runs often should write to signals
made in the body instead of making new ones.

The element's scope can also end sooner than the work a listener starts. A dialog's save button
that spawns the save and then closes the dialog aborts it, because closing unmounts the dialog and
its tasks with it. In the same way, a signal made in the dialog's listener and pushed onto a list
the app keeps is gone once the dialog closes. Work that has to outlive the element goes in a scope
opened by a body that lives longer, with `Scope::nested`:

```rust
use std::sync::Arc;
use tuidom_ui::Scope;

// in the body of the component that holds the dialog
let saves = Arc::new(Scope::nested());
let on_save = move |_| {
    saves.spawn(save());
    open.set(false);
};
```

`Scope::nested` opens a child of the current scope, so the saves here still end with the component
that opened it. For anything other than a task, `run` calls a closure with the scope open. Once a
listener has unmounted its own element, what it goes on to create has no owner: a task spawned
then runs detached, to its end.

### Which thread runs what

Only effects that belong to an app's session are handed off. An effect belongs to one when it
was created under the app's scope tree: in the root component, or in anything mounted from it.
Any other effect runs right away, on the thread that wrote. That covers effects mounted with a
plain `mount`, created under a scope from `Scope::new`, or created with no scope open, which
is the case inside a `spawn`ed task, since the current scope doesn't follow the task. Inside an
app, the runtime logs a warning the first time a write from off the event task runs one of
these.

A derived recomputes on whichever thread reads it while it is stale, in the middle of that
read. One thread computes it at a time, and a read on another thread waits for the result. As
with `update`, two threads that each compute a derived whose closure reads what the other is
computing or updating wait forever.

So a signal write, or a derived read, can run user code on the calling thread. Don't hold a
lock that an effect or derived might take while you write a signal or read a derived. Release
the lock first, or keep the data in a signal instead of behind it. A `std::sync::Mutex` isn't
reentrant, so an effect that locks the mutex its writer holds deadlocks that thread with no
error. Under the single-threaded runtime `#[tokio::test]` uses by default, a task that holds
such a lock across an `.await` hangs the test the same way once the test body flushes an
effect that takes the lock.

### When your code panics

A panic in code the runtime calls is caught and logged through `tracing`, as the engine does for
[listeners](events.md#panics-and-terminal-restore), and the app goes on:

- An effect that panics runs again when something it read before the panic changes. A dynamic
  block that panics is empty until then.
- A derived keeps its last value, and tries again when something it read changes. One that never
  had a value tries again on each read. Until it has one, `get` falls back to the default with a
  warning and `try_get` returns `None`.
- A cleanup or `on_mount` callback that panics doesn't stop the others.
- An `each` item that panics while mounting is left out, and the other items stay.

A component body outside any such block that panics while its view is first mounted undoes that
mount, and the panic goes on to the caller of `mount`, which is the only place that can report
it.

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

A quoted attribute key puts a string attribute on the node, which is how tests tag nodes
(`"test_id": "save"`). A bare key the element does not know is a compile error, so a misspelled
one is caught.

## Structure that changes

Bindings handle values. Three forms let the shape of the tree change too.

`if` and `match` each lower to a **Dynamic Block**: when a signal read by the condition or
scrutinee changes, the block unmounts its content and mounts the new branch in place.

```rust
view! {
    box {
        match tab.get() {
            0 => { { tasks_pane() } },
            _ => { { details_pane() } },
        }
    }
}
```

A `match` arm's braces hold children as an `if`'s do, so `{}` renders nothing and a Rust
expression there is `{ { expr } }`.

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

The call site decides how a prop is fed. A literal (`start: 10`) seeds it once, and a string
literal fills a `String` prop as well as a `&'static str` one; any other
expression (`start: base.get()`) keeps it synced to the caller's signals, which requires the
type to be `PartialEq`. Such an expression is evaluated again on every change, so it cannot move
a captured value out; build the value in the expression, often with a function call
(`style: frame()`), or clone it. The expression may also be a signal or derived holding the
prop's type (`start: base`), which the prop follows the same way. A prop is required unless `#[prop(default)]`, `#[prop(default = expr)]`
or an `Option<T>` type makes it optional, and leaving out a required prop is a compile error.
A component cannot be generic yet, and its function cannot be `async`, `const`, `unsafe`,
`extern` or variadic, or have a `where` clause.

A parameter's doc comment documents its setter and its line in the `# Props` list that
`#[component]` adds at the end of a documented component's docs. `#[cfg]` on a parameter removes
the prop along with its setter, and lint levels such as `#[allow(..)]` apply to the body's
binding. Other attributes are compile errors.

### Children and slots

A `children: Children` parameter receives the content written inside the instantiation, and
the body places it with `{ children }`:

```rust
#[component]
fn Card(title: String, children: Children) -> View {
    view! { box { text(title.get()), { children } } }
}

view! { Card { title: "Totals", Counter { start: 0 } } }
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

A component that does something else when it has no handler declares `Option<Callback<A>>`
instead. It takes a closure, a `Callback`, an `Option` of one or `None`, and is `None` when the
call site leaves it out.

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

A parameter declared `Derived<T>` takes the caller's derived in the same way, passed by name,
and the body reads it like any other signal prop.

The refs the component binds are passed as they are too: a `NodeRef`
([reaching the document](#reaching-the-document)), or a `VirtualListRef` or `VirtualGridRef`
([large collections](#large-collections)).

### Context

`provide_context` makes a value available to everything below the current scope, and
`use_context` finds the nearest one, keyed by type:

```rust
provide_context(Accent(Color::var("--primary")));
// in any descendant component's body
let accent = use_context::<Accent>();
```

A nearer provider shadows a farther one, and an absent context is `None`. Listeners, effects and
rebuilt branches find it too, on every run; a spawned task doesn't, so read it before the task
starts. Context is cloned out with the runtime lock released; a `Copy` signal handle or an `Arc`
is the usual payload.

### Props built by hand

`#[component]` turns the function into a struct of the same name holding the props, with a
`builder()`, which is what `view!` fills. That name is all another module has to import, and the
function itself cannot be called. Code can use the builder directly: a signal prop's setter
takes a signal, a bound `Signal<T>` parameter's setter takes the caller's signal as a `Bound`
(`.on(dark.into())`), and the struct implements `ComponentProps`, whose `into_view` builds the
component:

```rust
let props = Counter::builder().start(state(10)).build();
let ui = props.clone().into_view();
// later, while it is mounted
props.assign(Counter::builder().start(state(20)).build());
```

A clone shares the props' signals, so `assign` on a clone kept from before mounting updates
the mounted component without its body running again. It moves each of the component's own
signal props across in one batch, skipping a value equal to the current one; callbacks, refs,
slots, deriveds and bound signals keep what they mounted with. A component taking `children` also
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

- every prop except `children`, callbacks (optional ones included) and refs;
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
`set(v)`, `update(f)`, `with(f)`, `try_get()`, `try_with(f)`, `get_untracked()` and
`with_untracked(f)`. So `items.get(i)` on a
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

The ref holds the node while that element is mounted and carries the document with it, so it also
works in a spawned task, which has no scope to find the document in.

What a ref reads is engine state, not signals. Read inside an effect, `is_focused()`,
`scroll_offset()`, `cursor()`, `selection()`, `layout()`, `screen_rect()` and `visible_rect()`
rerun it when the value changes, so a binding in a template can follow focus:

```rust
let field = node_ref();
view! { box { input { ref: field }, text(if field.is_focused() { "*" } else { " " }) } }
```

They report the frame that just finished, so anything drawn from them lands a frame later, and
inside an effect a read right after a command still gives the last frame's value.
[`untracked`](#reading-without-subscribing) asks the engine at once. It is also what an effect
wants for a value it acts on: one that scrolls to the highlighted row from the current
`scroll_offset()` would otherwise rerun on every wheel tick and snap back.

To place one node beside another, use [anchored positioning](layout.md#anchored-positioning)
instead of `screen_rect()`, which the engine settles in the same frame. An effect that resizes
the node it measures can rerun every frame without settling.

`on_mount` runs once, after the subtree of the component, block or `each` item it is called in
is in the document; the body itself runs before any of it exists. Called when nothing is
mounting, as from a listener, it logs at debug level and does nothing. `use_document` gives a
body or a listener the document for document-wide calls: quitting, a root key handler, color
variables.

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
let rows = virtual_list(move || count.get(), move |i| {
    view! { text(format!("row {i}")) }
})
.style(frame())
.overscan(2)
.list_ref(list);
// later, from a key handler
list.scroll_into_view(selected.get());
```

The arguments are the count (read reactively) and a builder for item `i`. The builder runs
when an index enters the window, so changing data must reach an item through signals it reads.
The rest is set on the list:

- `stride` is each item's height in cells, one unless set.
- `overscan` is the extra items kept past each edge, none unless set.
- `estimate`, in place of `stride`, is for items of varying height: each is taken to be that
  tall until it has been laid out and measured. The later of the two calls wins.
- `style`, `dyn_style` and the `on_*` listeners are the scroll container's, as on an element.
  The list forces its column direction and vertical scrolling over the style, and turns
  `scroll_anchor` off. A restyle keeps the offset and the mounted items, and the list's own
  scroll listener runs before the caller's.

The list windows over the part of it on screen, so the style only decides whether it scrolls
on its own. That needs a bounded height, as
[scrolling](scrolling.md#overflow-does-something-to-layout-not-just-painting) describes. A list
left unbounded is as tall as its content, which suits an outer scroll container.

A list or grid can be placed once. A `{ … }` hole reruns, so it cannot take one by move from
outside it: build it in the hole.

Without more, an item is its index. A list that grows at the front, as a transcript paging
older history in at the top does, needs `key`:

```rust
let rows = virtual_list(move || messages.with(Vec::len), move |i| {
    let message = untracked(|| messages.with(|all| all[i].clone()));
    view! { text(message.body) }
})
.style(frame())
.estimate(2)
.overscan(2)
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
    move || count.get(),
    move || widths.get(),
    move |row, column| view! { text(format!("{row}:{column}")) },
)
.style(frame())
.overscan(2)
.row(move |i, cells| view! { box { style: row_style(i), { cells } } })
.grid_ref(grid);
```

The arguments are the row count, a width per column (both read reactively), and a builder that
takes a row and a column. Rows are all one height, `row_height`, one cell unless set. Each cell
sits in a box of its column's width that does not shrink, so the columns line up whatever a
cell holds. `overscan` counts rows on one axis and columns on the other. `style`, `dyn_style`
and the `on_*` listeners are the scroll container's, as for a list; the grid forces its column
direction and scrolling on both axes.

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
