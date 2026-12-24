# tuidom

A DOM-based terminal UI library for Rust, built in layers: an engine that owns the node tree,
a reactive framework on top of it, and a component library, a router and charts on top of that.

![A task tracker with a project tree on the left and a table of tasks, three of them marked](docs/images/tracker.png)

This is version 0.1. The API can still change in any 0.x release that raises the middle number;
`"0.1"` in a manifest never picks one up, and the [changelog](CHANGELOG.md) will list what breaks.

**[Documentation](docs/)** — [getting started](docs/getting-started.md),
[architecture](docs/architecture.md) and a guide to each area and crate, the
[design](docs/design.md) and its rejected alternatives, and a [glossary](docs/GLOSSARY.md) of
every concept in the engine and the crates above it.

## Crates

| Crate | What it is | Builds on |
|---|---|---|
| `tuidom` | The engine: node tree, layout, styling, events, focus, scrolling, animation, rendering | — |
| `tuidom-macros` | `style!`, for writing a `Style` as a property list | — |
| `tuidom-ui` | Signals, scopes, the `view!` template, components, and `App` to run them | `tuidom` |
| `tuidom-ui-macros` | `view!` and `#[component]` | — |
| `tuidom-components` | Themed components: buttons, inputs, menus, tables, modals, toasts, and more | `tuidom-ui` |
| `tuidom-router` | Layout chains: frames that stay mounted while the screen inside them changes | `tuidom-ui` |
| `tuidom-charts` | Line, scatter and bar charts and sparklines drawn into a canvas, and themed chart components | `tuidom`; `tuidom-ui` for the components |

```text
tuidom-components   tuidom-router   tuidom-charts
               \          |          /
                      tuidom-ui           (+ tuidom-ui-macros)
                          |
                        tuidom            (+ tuidom-macros)
```

The engine holds every node and does all layout, painting, event dispatch and focus handling.
`tuidom-ui` decides which engine calls happen and when: a signal read inside a view becomes a
subscription, and a change reruns only the bindings that read it, each ending in an ordinary
call such as `update_style` or `set_text_content`. There is no virtual DOM. It uses only the
engine's public API, and the component library and router in turn use `tuidom-ui` and the
engine's style types. `tuidom-charts` draws its charts with the engine alone; the components
built on them come with its default `components` feature.

You can stop at any layer. Drive the engine by hand, use the framework and write your own
components, or build from the component library.

## Installing

Start from the layer you want to work at. For an app on the framework:

```toml
[dependencies]
tuidom-ui = "0.1"
tokio = { version = "1", features = ["rt-multi-thread", "macros"] }

# Add what you use:
tuidom-components = "0.1"
tuidom-router = "0.1"
tuidom-charts = "0.1"
```

For the engine alone, depend on `tuidom = "0.1"` and `tokio` instead. `tuidom-ui` re-exports the
engine as `tuidom_ui::tuidom`, and the two macro crates are re-exported by the crates they serve.

What it needs:

- **Rust 1.88** or later, and a Tokio runtime.
- **A terminal with 24-bit color.** Colors are always sent as 24-bit RGB, with no fallback to 256
  or 16 colors.
- **Linux.** That is where tuidom is developed and tested. macOS and Windows are untested. On
  Windows the terminal is not queried for what it supports, so images are usually drawn with half
  blocks.

## What it looks like

On the engine alone, you create nodes and attach listeners yourself:

```rust,no_run
use tuidom::{Document, event::KeyCode};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let doc = Document::new();

    let hello = doc.create_text("Press q to quit");
    doc.append_child(doc.root(), hello)?;

    let d = doc.clone();
    doc.on_key_press(doc.root(), move |key| {
        if key.code == KeyCode::Char('q') {
            d.quit();
        }
    })?;

    doc.run().await?;
    Ok(())
}
```

With `tuidom-ui`, state lives in signals and the template updates itself from them:

```rust,no_run
use tuidom_ui::tuidom::event::KeyCode;
use tuidom_ui::{App, View, component, node_ref, on_mount, state, use_document, view};

#[component]
fn Counter(start: i32) -> View {
    let count = state(start.get());
    let counter = node_ref();
    on_mount(move || counter.focus());

    view! {
        box {
            ref: counter,
            focusable: true,
            on_key_press: move |key| match key.code {
                KeyCode::Char('+') => count.update(|n| *n += 1),
                KeyCode::Char('q') => {
                    if let Some(doc) = use_document() {
                        doc.quit();
                    }
                }
                _ => {}
            },
            text("+ to count, q to quit: "),
            text(count.get()),
        }
    }
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    App::new(|| view! { Counter { start: 0 } }).run().await
}
```

This needs only `tuidom-ui` and `tokio`.

## Why

A terminal app needs more than drawing: something has to decide which widget gets a key, where Tab
goes next, what a click landed on, and how far a list is scrolled. tuidom puts that in an engine
which keeps the tree of nodes, so that component libraries and frameworks can be built on it.

Think of the relationship between a browser engine (Chromium, WebKit) and the frameworks built
on top of it (React, Vue, Svelte). `tuidom` is the engine. `tuidom-ui` is one framework on it,
kept in this repository but in its own crate.

That boundary is deliberate. The `tuidom` crate has no signals, no subscriptions, and no
component model: it exposes the primitives a framework needs and stays out of the way of how
you drive them. Because `tuidom-ui` reaches the engine only through its public API, a
different framework could be built the same way.

### Compared with ratatui

[Ratatui](https://ratatui.rs) is the usual choice for terminal apps in Rust. The main difference is
who keeps the interface between frames.

- **Ratatui is immediate mode.** Your code draws the whole interface from its own state for each
  frame, and no widget outlives the draw. Your app runs the loop, reads input through the
  backend's library, and keeps state such as a list's selection and scroll offset.
- **tuidom is retained.** Your code builds a tree once and then changes the nodes that differ. The
  engine runs the loop and sends events to nodes. It also keeps focus, scroll offsets, the text
  selection and running animations, and draws a frame only when something changed.

Both compare a frame with the one before and write only the cells that differ.

Ratatui is the better choice if you want a library with years of use behind it (it continues
`tui-rs`, which it was forked from in 2023), its many
[third-party widgets and apps](https://github.com/ratatui/awesome-ratatui), a choice of terminal
backends, or full control of the loop without an async runtime. tuidom is new, has few users, always
draws through crossterm and needs Tokio. It suits apps with a lot of interaction, such as forms,
menus, dialogs, mouse use and nested scrolling, where you would otherwise write that handling
yourself.

## Essentials

### Engine (`tuidom`)

**Core Primitives:**
- Box, Text, Input, and Frames node types
- Canvas nodes showing cells the app draws, for charts and custom graphics
- Image nodes, drawn with kitty Unicode placeholders, sixel, iTerm2 inline images or half-block
  cells
- Arena-based DOM with `NodeId` handles
- Permanent document root node as the layout and rendering entry point
- Async-first with Tokio runtime
- Thread-safe `Document` with interior mutability

**Rendering:**
- Virtual screen buffer with cell-by-cell diffing
- Completely passive when idle, active during animations
- Crossterm backend
- Wide-character (CJK, emoji) aware text measurement and rendering
- Terminal detection: name, multiplexer, color depth, image protocols, default colors, pixel size

**Stacking & Focus:**
- Every subtree paints as an isolated unit, so `z_index` cannot bleed across siblings
- Spatial arrow navigation and focus trapping
- Screen-wide text selection with boundary respect

**Advanced Features:**
- Color variables and derivations (`current_bg().darken(0.1)`)
- Alpha blending at render time
- Built-in scrollbars, plus primitives for building virtualized collections
- Headless mode for testing with simulated input

### Framework (`tuidom-ui`)

- `Copy`, `Send + Sync` signals, derived values, effects, and batching
- Scopes that own what is created in them, with cleanup and spawned tasks
- `view!` templates with `if`, `match`, keyed `each`, and portals
- `#[component]` functions with typed props, children, slots, and callbacks
- Context, node refs, and virtual lists and grids for large collections
- `App` to run it, and `Harness` to test it headless

### Components (`tuidom-components`)

- One theme, a palette plus a shape, switchable at runtime and scoped per subtree
- Controls, containers, feedback, menus, and virtualized tables, lists, and trees

### Routing (`tuidom-router`)

- The route is your own enum; a `match` over it builds the chain of layouts and leaf
- Layouts kept by navigation stay mounted, and their props update in place
- Opt-in retention, so returning to a screen finds it as it was left

### Charts (`tuidom-charts`)

- Line and scatter charts in braille, bar charts and sparklines in eighth blocks
- Round ticks, compact labels, and axes laid out to fit the space they get
- Chart components colored from the theme, redrawn when their data, size or theme changes

## Running the examples

Tests are the verification path for every crate; the examples are for trying it by hand.

```sh
cargo run -p tuidom --example demo                  # most of the engine in one file
cargo run -p tuidom --example term_info             # what was detected about your terminal
cargo run -p tuidom --example canvas                # a canvas redrawn to whatever size it gets
cargo run -p tuidom --example image                 # an image in each fit and protocol
cargo run -p tuidom-components --example showcase   # each component on its own
cargo run -p tuidom-components --example tracker    # an app built from the components
cargo run -p tuidom-router --example mail           # a routed app
cargo run -p tuidom-charts --release --example dashboard   # charts over live data
```

The picture at the top is `tracker`. This is its command palette:

![The tracker dimmed behind a command palette](docs/images/tracker-palette.png)

The inputs in `showcase`:

![Text fields, toggles, a radio group, selects, a slider and a segmented control](docs/images/showcase.png)

And `dashboard`:

![A line chart of two series above a bar chart and a sparkline](docs/images/dashboard.png)

## License

Apache-2.0. See [LICENSE](LICENSE).
