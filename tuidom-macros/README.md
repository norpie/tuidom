# tuidom-macros

The `style!` macro of the [`tuidom`](https://docs.rs/tuidom) terminal UI engine. `tuidom` re-exports
it, so depend on that and write `use tuidom::style;`:

```rust
use tuidom::style;

let heading = style! {
    width: 100%,
    padding: 0 1,
    color: --primary.darken(0.1),
    bold: true,
};
```

The syntax is explained in the
[styling guide](https://github.com/norpie/tuidom/blob/main/docs/styling.md#the-style-macro).

[License](https://github.com/norpie/tuidom/blob/main/LICENSE)
