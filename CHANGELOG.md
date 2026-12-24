# Changelog

All seven crates share one version, and this file covers them all. Before 1.0, a release that raises
the middle number can break the API, and its entry lists what changed.

## 0.1.0 (unreleased)

The first release.

- **`tuidom`**: the engine. A tree of box, text, input, frames, canvas and image nodes, with flexbox
  layout, OKLCH colors and color variables, events, focus, scrolling, text selection, transitions
  and keyframe animations, and a headless runtime for tests.
- **`tuidom-macros`**: `style!`, re-exported by `tuidom`.
- **`tuidom-ui`**: signals, scopes, the `view!` template, `#[component]`, virtual lists and grids,
  `App`, and `Harness` for tests.
- **`tuidom-ui-macros`**: `view!` and `#[component]`, re-exported by `tuidom-ui`.
- **`tuidom-components`**: themed controls, containers, menus, feedback, and virtualized lists,
  tables and trees.
- **`tuidom-router`**: layouts that stay mounted while the screen inside them changes.
- **`tuidom-charts`**: line, scatter and bar charts and sparklines, as draw functions and as themed
  components.

Developed and tested on Linux. macOS and Windows are untested. Needs Rust 1.88.
