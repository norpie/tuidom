# Changelog

All seven crates share one version, and this file covers them all. Before 1.0, a release that raises
the middle number can break the API, and its entry lists what changed.

## 0.1.1 (2026-12-30)

A security fix. No API changed. Update if your app shows text it did not write itself, such as
file names, logs or messages.

- **Control characters in text no longer reach the terminal.** In 0.1.0, an escape sequence in the
  content of a text, input or frames node was carried out by the terminal: it could write the
  clipboard, change the title, clear the screen or leave the alternate screen. Each control
  character (C0, DEL and C1) is now drawn as one blank cell. The other characters of a sequence show
  as ordinary text.
- **A tab takes one blank cell**, as it was already measured, instead of moving the terminal's cursor
  and garbling the rest of the row. There are no tab stops: replace tabs with spaces to align text.
- Input values, text offsets and copied selections still hold the characters as given. In a test, a
  `ScreenCell` over a control character now has a space as its text.
- A CRLF in a single-line input takes one cell instead of two, so the cursor and clicks after it land
  on the right character.
- `Table` cells, popup list rows and Markdown code lines that hold tabs or other control characters
  are cut at their width, instead of running past it.

## 0.1.0 (2026-12-24)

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
