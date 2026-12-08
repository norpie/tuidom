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

Choice: a plain-data field, `TreeNode::mark: TreeMark`, not a `render` callback. `TreeMark` is an enum:
`None` (the default), `Spans(Vec<Span>)`, and `Spinner`. The tree draws it, so `TreeNode` stays data held
in signals and compared with `PartialEq`; a `Spinner` mark is drawn by mounting the `Spinner` component in
the row, so it animates on the engine clock while its row is in view. A callback would make `TreeNode` (or
the props) carry a closure, would have to repeat the indent, fold marker and selection drawing the tree owns,
and gives up the equality check that keeps unchanged rows from rebuilding. Cost: `Span` is `PartialEq` but
not `Eq`, so `TreeNode` drops its `Eq` derive (nothing in the workspace relies on it).
`TreeMark::text(text, tone)` builds a one-span mark in a `LabelTone`'s variable, the common case (a `●`
in `Success`, `Warning`, `Destructive` or `Muted`).

The row reads: fold marker, mark, one space, label. The mark is a separate text node in its own colours, so
the node's `tone` (which sets the row's `--foreground`) never reaches it unless the mark itself uses
`--foreground`. On the selected row the mark keeps its own colour, since the status is what it is for; the
selected fills (`--accent`, `--muted`, L 0.29 and 0.25 in the dark palette) sit far enough below
`--success`, `--warning`, `--destructive`, `--primary` and `--muted-foreground` (L 0.66 to 0.8) to read.

1. `TreeMark`, the `mark` field and builder, drawing a `Spans` mark, and the export from `lib.rs`. Files:
   `tuidom-components/src/tree/mod.rs`, `tree/tests.rs`, `src/lib.rs`. Tests: a node with a `Success` mark
   draws `● ` between the marker and the label, the dot in `--success` and the label in `--foreground`; on
   the selected row the dot is still `--success` while the label takes the selection's text colour; a node
   without a mark draws as before (the existing row tests stay unchanged). Ends with the workspace lint and
   tests passing.
2. The `Spinner` mark. Files: `tree/mod.rs`, `tree/tests.rs`. Test: a busy node's row shows `⠋` before its
   label, then `⠙` after 80ms. Ends with the workspace lint and tests passing.

Who builds: I do. Two small code steps in one file, under the three that go to a coder.

## Findings
