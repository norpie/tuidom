# tuidom-charts

Line, scatter and bar charts and sparklines for [`tuidom`](https://docs.rs/tuidom), drawn with
braille and block characters. Use them as [`tuidom-ui`](https://docs.rs/tuidom-ui) components, or
draw into a canvas with the engine alone.

## Adding it

```toml
[dependencies]
tuidom-charts = "0.1"
tuidom-components = "0.1"
tuidom-ui = "0.1"
tokio = { version = "1", features = ["rt-multi-thread", "macros"] }
```

The chart components take their colors from a `tuidom-components` theme. To use the draw functions
without the framework, turn off the default `components` feature:

```toml
[dependencies]
tuidom-charts = { version = "0.1", default-features = false }
tuidom = "0.1"
tokio = { version = "1", features = ["rt-multi-thread", "macros"] }
```

## A first program

```rust,no_run
use tuidom_charts::{ChartSeries, LineChart};
use tuidom_components::{Theme, install_theme};
use tuidom_ui::tuidom::event::KeyCode;
use tuidom_ui::{App, View, component, use_document, view};

#[component]
fn Load() -> View {
    if let Some(doc) = use_document() {
        let d = doc.clone();
        let keys = doc.on_key_press(doc.root(), move |key| {
            if key.code == KeyCode::Char('q') {
                d.quit();
            }
        });
        keys.expect("the root node exists");
    }

    let points = vec![(0.0, 3.0), (1.0, 5.0), (2.0, 4.0), (3.0, 8.0)];
    view! {
        LineChart {
            title: "Load (q to quit)",
            series: vec![ChartSeries::new("cpu", points.clone())],
        }
    }
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    App::new(|| {
        install_theme(Theme::default());
        view! { Load {} }
    })
    .run()
    .await
}
```

## Requirements

Rust 1.88 or later, and a terminal with 24-bit color. tuidom is developed and tested on Linux;
macOS and Windows are untested.

## Documentation

- [Charts](https://github.com/norpie/tuidom/blob/main/docs/charts.md) covers the draw functions,
  scales and ticks, axes, and the components.
- [All guides](https://github.com/norpie/tuidom/blob/main/docs/README.md)

[License](https://github.com/norpie/tuidom/blob/main/LICENSE)
