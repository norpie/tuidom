# Brief: `StatusBar` fits its width by dropping hints and cutting the left side

Role: worker. Branch: `worktree-statusbar-fit` from `main`. Files it may touch: `tuidom-components/src/status_bar/`, `tuidom-components/src/lib.rs` (exports).

Shared files: `docs/components.md`, `docs/GLOSSARY.md`, `docs/FEATURES.md` and `docs/code.md` are the lead's
while several workers run. Don't edit them; write the text you'd add or change into Findings under
"Docs to add", and the lead puts it in on landing. A `pub use` line in `tuidom-components/src/lib.rs` is
fine; the lead resolves those at rebase.

## The symptom

From `.plans/ISSUES.md`, "`StatusBar` content runs past its edge instead of fitting" (found in `claude-tui`, `~/repos/claude`). Read that entry in full.

The user chose (2026-12-08) to fix it: hints get a priority and the lowest are dropped whole while the bar is too narrow, and the left side is cut with `…` before the right loses anything. Decide the exact rule (for example: cut the left down to a minimum first, then drop hints lowest first, then cut the left further) and write it into the component docs. `KeyHint` is public; adding a priority must not break callers that don't give one. The bar's width comes from layout, so it likely needs `on_size_change` (as `Table` now does for its growing column, `tuidom-components/src/table/mod.rs`).

## The evidence

See the issue entry, and the component's sources and tests under the paths above.

## What was ruled out, and how

Nothing yet.

## What a good answer looks like

Tests: a bar of 40 columns with five hints keeps whole hints only, the highest-priority ones; a long left fact is cut with `…` before any hint goes; a wide bar shows everything unchanged. The workspace lint and tests from `CLAUDE.md` pass.

## Steps

## Findings
