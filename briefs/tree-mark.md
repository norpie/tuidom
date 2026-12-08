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

### Results (17:07)

- Step 1, 0c8fcdd: `TreeMark { None, Spans(Vec<Span>) }`, `TreeNode::mark` and `.mark(..)`, `TreeMark::text(text,
  tone)`, exported from `lib.rs`. A `Spans` mark is one text node, its spans plus a trailing plain space, so the
  row reads `▾ ● label`. Test `a_mark_is_drawn_before_the_label_in_its_own_color`: the dot in `--success`, the
  label in `--foreground`; a `Muted` node's `Destructive` dot stays red; selected (unfocused), the dot stays
  `--success` on the `--muted` fill while the label goes `--muted-foreground`. The existing 19 tree tests and
  the file picker's pass unchanged, so unmarked nodes draw as before.
- Step 2, 8b2240a: `TreeMark::Spinner`, drawn by mounting the `Spinner` component with a one-cell right
  padding. Test `a_busy_nodes_spinner_turns_and_survives_new_nodes`: `⠋` then `⠙` after 80ms; new `nodes`
  that rename another node and keep the spinner leave it at `⠙`, and it goes on to `⠹`.
- Each row matches on a `derived(move || row().mark)`, not on `row().mark`, so a new `nodes` with an equal
  mark doesn't rebuild the mark. Checked: matching on `row().mark` directly makes the spinner test fail
  (back at `⠋` after the new `nodes`).
- `TreeNode` dropped `Eq` (keeps `PartialEq`), since `Span` holds `Color` and has no `Eq`. Nothing in the
  workspace used it; an app comparing `TreeNode`s with an `Eq` bound would need changing.
- Limits: a spinner restarts at `⠋` when its row scrolls out of the virtual window and back, since the row is
  unmounted; changing a node's mark (spans to spinner, or new spans) rebuilds only that mark. The spinner is
  `--primary` always, as the `Spinner` component draws it; on the focused selected row that is `--primary` on
  `--accent` (L 0.674 on 0.29, dark palette).
- Lint (fmt and clippy, `-D warnings`) and `cargo test --workspace` pass after each step: no failures.

### Docs to add

- `docs/components.md`, Tree (data section), after the sentence on `detail`: "A node's `mark` is drawn between
  its marker and its label, followed by a space: `TreeMark::text("●", LabelTone::Success)` for a status dot,
  `TreeMark::Spans` for anything in spans, or `TreeMark::Spinner` for a node at work. The mark keeps its own
  colors: the node's `tone` and the selected row's text color don't reach it. A spinner turns while its row
  is in view and isn't restarted by new `nodes` that keep it."
- `docs/FEATURES.md`, under Tree: `- [x] A leading mark per node: a status dot in spans, or a live spinner`.
- `docs/GLOSSARY.md`, Components: "**Tree Mark** — What a `Tree` node draws between its fold marker and its
  label: spans in their own colors, such as a status dot, or a spinner. Kept out of the node's tone and the
  selection's text color. See [data](components.md#data)."
- `docs/code.md`: `tree/mod.rs` now also holds `TreeMark`.
- `.plans/ISSUES.md`: the "A `Tree` row can't carry a status mark or a live spinner" entry can close, fixed by
  0c8fcdd and 8b2240a.
