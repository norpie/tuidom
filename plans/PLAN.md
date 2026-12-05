# Plan

The milestones, each with what it needs first and the check that ends it. `README.md` describes the design they
build; a milestone with stages has its own file here (`<id>.md`), and `../STATUS.md` shows where each stands.

## `style`: the native style

- **For**: a default look for `tuidom-components` taken from opencode and the user's dataverse TUI (near-black
  base, flat fills, one purple accent, a thin accent bar on the left of inputs and selected rows), and a guide
  on making things look good with it.
- **Exit**: `Theme::dark()` is the native style, the components draw with it, `docs/` has the guide, and the
  showcase and tracker examples are remade in it, layout and patterns included.
- **State**: active.
- **Needs**: none.
- **Optional**: none.
