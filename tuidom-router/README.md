# tuidom-router

Routing for [`tuidom-ui`](https://docs.rs/tuidom-ui) apps. The route is your own enum, and a `match`
over it gives the layouts and the screen to show. Layouts that two routes share stay mounted when
the app moves between them, so a sidebar keeps its scroll position.

## Adding it

```toml
[dependencies]
tuidom-router = "0.1"
tuidom-ui = "0.1"
tokio = { version = "1", features = ["rt-multi-thread", "macros"] }
```

## A first program

```rust,no_run
use tuidom_router::{Chain, routed};
use tuidom_ui::tuidom::event::KeyCode;
use tuidom_ui::{App, Children, Signal, View, component, state, use_document, view};

#[derive(Clone, Copy, Default, PartialEq)]
enum Route {
    #[default]
    Inbox,
    Message(usize),
}

#[component]
fn Shell(children: Children) -> View {
    view! { box { text("1 inbox, 2 message, q quit | "), { children } } }
}

#[component]
fn Inbox() -> View {
    view! { text("Inbox") }
}

#[component]
fn Message(id: usize) -> View {
    view! { box { text("Message "), text(id.get()) } }
}

fn chain(route: Route) -> Chain {
    let shell = Chain::layout(|| Shell::builder().build());
    match route {
        Route::Inbox => shell.leaf(|| Inbox::builder().build()),
        Route::Message(id) => shell.leaf(move || Message::builder().id(state(id)).build()),
    }
}

fn mail(route: Signal<Route>) -> View {
    if let Some(doc) = use_document() {
        let d = doc.clone();
        let keys = doc.on_key_press(doc.root(), move |key| match key.code {
            KeyCode::Char('1') => route.set(Route::Inbox),
            KeyCode::Char('2') => route.set(Route::Message(2)),
            KeyCode::Char('q') => d.quit(),
            _ => {}
        });
        keys.expect("the root node exists");
    }
    routed(move || chain(route.get()))
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    App::new(|| mail(state(Route::default()))).run().await
}
```

## Requirements

Rust 1.88 or later, and a terminal with 24-bit color. tuidom is developed and tested on Linux;
macOS and Windows are untested.

## Documentation

- [Routing](https://github.com/norpie/tuidom/blob/main/docs/routing.md) covers chains, what
  navigation keeps, retained screens and going back.
- [Reactive UI](https://github.com/norpie/tuidom/blob/main/docs/reactive-ui.md) covers components,
  props and `children`, which chains are built from.
- [All guides](https://github.com/norpie/tuidom/blob/main/docs/README.md)

[License](https://github.com/norpie/tuidom/blob/main/LICENSE)
