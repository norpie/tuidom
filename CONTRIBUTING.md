# Contributing

Bug reports and pull requests are welcome. For a new feature or a change to the public API, open an
issue first: [`docs/design.md`](docs/design.md) lists what is left out on purpose.

## Building and testing

You need Rust 1.88 or later. `nix develop` gives a shell with the toolchain the project uses.

```sh
cargo build --workspace
cargo test --workspace --all-features
```

Before sending a change, these have to pass too:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features
```

`scripts/check` runs these and the tests on what your branch has committed since `main`.

The compile-fail tests compare the compiler's messages word for word, so some can fail on a Rust
version other than the one in `flake.lock`, or without the `rust-src` component. Leave those
snapshots alone unless your change affects them; then regenerate them with `TRYBUILD=overwrite` in
the environment.

The tests render without a terminal, through `HeadlessRuntime` and `Harness`. Test a behavior change
that way; [`docs/testing.md`](docs/testing.md) explains how. The examples are for trying things by
hand, and the [README](README.md#running-the-examples) lists them.

## Conventions

- [`docs/STYLE.md`](docs/STYLE.md) has the code style, and [`docs/code.md`](docs/code.md) is a map
  of the code.
- A change to a feature updates its guide and [`docs/FEATURES.md`](docs/FEATURES.md) as well.
  [`docs/README.md`](docs/README.md) explains what goes where.
- Add what users will notice to [`CHANGELOG.md`](CHANGELOG.md).
- Commit messages follow [Conventional Commits](https://www.conventionalcommits.org), such as
  `fix(components): keep the menu open on a resize`, with one logical change per commit.

[`AGENTS.md`](AGENTS.md) is written for coding agents, but the invariants under its project rules
apply to every change.
