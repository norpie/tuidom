# tuidom

A DOM-based terminal UI engine for Rust. A `Document` keeps a tree of nodes, and the engine does
the layout, styling, painting, event dispatch, focus, scrolling, text selection and animation for
it. It runs on Tokio.

This is the lowest layer of the [tuidom](https://github.com/norpie/tuidom) crates. For signals, a
template and components on top of it, start with
[`tuidom-ui`](https://docs.rs/tuidom-ui) instead.

## Adding it

```toml
[dependencies]
tuidom = "0.1"
tokio = { version = "1", features = ["rt-multi-thread", "macros"] }
```

The default `decode` feature reads PNG, JPEG, GIF and WebP images.

## A first program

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

Add a way to quit first: the engine reserves no keys, Ctrl+C included.

## Requirements

Rust 1.88 or later, and a terminal with 24-bit color. tuidom is developed and tested on Linux;
macOS and Windows are untested.

## Documentation

- [Getting started](https://github.com/norpie/tuidom/blob/main/docs/getting-started.md) builds a
  first application.
- [Architecture](https://github.com/norpie/tuidom/blob/main/docs/architecture.md) explains the
  document and how a frame happens.
- [All guides](https://github.com/norpie/tuidom/blob/main/docs/README.md), with one for each area
  of the engine.

[License](https://github.com/norpie/tuidom/blob/main/LICENSE)
