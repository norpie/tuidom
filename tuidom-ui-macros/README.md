# tuidom-ui-macros

The `view!` and `#[component]` macros of [`tuidom-ui`](https://docs.rs/tuidom-ui), the reactive
framework on the tuidom terminal UI engine. `tuidom-ui` re-exports both, so depend on that:

```rust
use tuidom_ui::{View, component, state, view};

#[component]
fn Counter(start: i32) -> View {
    let count = state(start.get());
    view! {
        box {
            focusable: true,
            on_click: move || count.update(|n| *n += 1),
            text(count.get()),
        }
    }
}

let ui = view! { Counter { start: 0 } };
```

The [reactive UI guide](https://github.com/norpie/tuidom/blob/main/docs/reactive-ui.md) explains
templates and components.

[License](https://github.com/norpie/tuidom/blob/main/LICENSE)
