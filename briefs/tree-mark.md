# Brief: a `Tree` row can carry a leading status mark or a live spinner

Role: worker. Branch: `worktree-tree-mark` from `main`. Files it may touch: `tuidom-components/src/tree/`,
`tuidom-components/src/lib.rs` (exports).

Shared files: `docs/components.md`, `docs/GLOSSARY.md`, `docs/FEATURES.md` and `docs/code.md` are the
lead's while several workers run. Don't edit them; write the text you'd add into Findings under
"Docs to add".

## The symptom

From `.plans/ISSUES.md`, "A `Tree` row can't carry a status mark or a live spinner" (found in `claude-tui`,
`~/repos/claude`). Read that entry in full. An agent tree wants a coloured dot before each agent (green
done, yellow waiting, red failed, muted idle) and a braille `Spinner` for a busy one, with the label in the
normal text colour; a session list grouped by project wants the same. `TreeNode` has one `label` in one
`LabelTone`, plus (since 2026-12-08, `briefs/done/picker-api.md`) a muted `detail` after the label.

## The evidence

- `tuidom-components/src/tree/mod.rs` and `tests.rs`; `TreeNode::detail` is the newest field and shows how
  a row's parts are drawn.
- `claude-tui`'s stopgap is a `List` with its own `render`: `~/repos/claude/briefs/tui-s8-session.md`
  (Steps, "Stopgap for marks in rows"), read only.
- `TreeNode` derives `PartialEq` and is held in signals and deriveds (which need `T: PartialEq`), so a
  `View` field on it needs care; a mark as spans (plain data) fits that, a live spinner may not.

## What was ruled out, and how

Nothing yet.

## What a good answer looks like

The user chose a leading mark (2026-12-08): either a `TreeNode` field for a mark (spans, or a small view such
as a `Spinner`) drawn between the fold marker and the label and kept out of the label's tone, or a `render`
callback for a node's label part as `List` has for its rows. Pick one and say why in Steps; a spinner must
animate. Tests: a node with a coloured mark draws it before the label in its own colour while the label
keeps the normal text colour; a busy node's spinner advances over frames; the selected row's mark stays
readable (say what it does there); nodes without a mark draw as before. The workspace lint and tests from
`CLAUDE.md` pass.

## Steps

## Findings
