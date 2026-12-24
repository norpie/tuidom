# tuidom-components

Themed terminal UI components for [`tuidom-ui`](https://docs.rs/tuidom-ui): buttons, text inputs,
selects, menus, modals, toasts, tables, trees, a command palette, a Markdown view and more. One
theme sets their colors and shape, and can be switched while the app runs.

## Adding it

```toml
[dependencies]
tuidom-components = "0.1"
tuidom-ui = "0.1"
tokio = { version = "1", features = ["rt-multi-thread", "macros"] }
```

| Feature | Default | Adds |
|---|---|---|
| `markdown` | yes | `MarkdownView` and `markdown_lines` |
| `time` | no | Conversions between `Date` and `time::Date` |
| `chrono` | no | Conversions between `Date` and `chrono::NaiveDate` |

## A first program

```rust,no_run
use tuidom_components::{Button, Theme, Toast, Toaster, install_theme, use_toaster};
use tuidom_ui::tuidom::style;
use tuidom_ui::{App, View, component, use_document, view};

#[component]
fn Screen() -> View {
    let toaster = use_toaster();
    view! {
        box {
            style: style! { align_items: flex_start, gap: 0 1, padding: 1 2 },
            Button {
                label: "Save",
                autofocus: true,
                on_press: move |_| {
                    if let Some(toaster) = &toaster {
                        toaster.show(Toast::new("Saved"));
                    }
                },
            },
            Button {
                label: "Quit",
                on_press: move |_| {
                    if let Some(doc) = use_document() {
                        doc.quit();
                    }
                },
            },
        }
    }
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    App::new(|| {
        install_theme(Theme::default());
        view! { Toaster { Screen {} } }
    })
    .run()
    .await
}
```

## Requirements

Rust 1.88 or later, and a terminal with 24-bit color. tuidom is developed and tested on Linux;
macOS and Windows are untested.

## Documentation

- [Components](https://github.com/norpie/tuidom/blob/main/docs/components.md) covers themes, the
  conventions the components share, and each component.
- [Look and feel](https://github.com/norpie/tuidom/blob/main/docs/look-and-feel.md) is about laying
  out an app in the default theme's style.
- [All guides](https://github.com/norpie/tuidom/blob/main/docs/README.md)

[License](https://github.com/norpie/tuidom/blob/main/LICENSE)
