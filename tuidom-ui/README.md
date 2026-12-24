# tuidom-ui

A reactive framework for terminal UIs on the [`tuidom`](https://docs.rs/tuidom) engine: signals for
state, a `view!` template, and `#[component]` functions. A change to a signal reruns only the parts
of the view that read it. There is no virtual DOM.

## Adding it

```toml
[dependencies]
tuidom-ui = "0.1"
tokio = { version = "1", features = ["rt-multi-thread", "macros"] }
```

The engine is re-exported as `tuidom_ui::tuidom`, so it needs no line of its own. The `testing`
feature adds `Harness`, which tests a view without a terminal; turn it on in your dev-dependencies.

## A first program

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

## Requirements

Rust 1.88 or later, and a terminal with 24-bit color. tuidom is developed and tested on Linux;
macOS and Windows are untested.

## Documentation

- [Reactive UI](https://github.com/norpie/tuidom/blob/main/docs/reactive-ui.md) is the guide to this
  crate.
- [`tuidom-components`](https://docs.rs/tuidom-components) has ready-made themed components,
  [`tuidom-router`](https://docs.rs/tuidom-router) keeps layouts mounted between screens, and
  [`tuidom-charts`](https://docs.rs/tuidom-charts) draws charts.
- [All guides](https://github.com/norpie/tuidom/blob/main/docs/README.md), including the engine's.

[License](https://github.com/norpie/tuidom/blob/main/LICENSE)
