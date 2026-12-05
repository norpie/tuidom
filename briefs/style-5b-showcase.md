# Brief: remake the showcase example in the native style

Role: worker. Branch: `worktree-<name>` from `main`. Files it may touch:
`tuidom-components/examples/showcase.rs` and this brief. Nothing in `src/` or `docs/`: another worker is remaking
the other example at the same time, and both build on the same components. A component gap or bug is a
finding: message the lead (`main`) with it rather than working around it in the example.

## The symptom

Stage 5b of `plans/style.md`; read it (decisions 6 to 10), then `docs/look-and-feel.md`, which is the spec,
and the end of `briefs/done/style-4-guide.md` ("For stage 5: per example", the `showcase.rs` part). opencode's
screenshots: `/home/norpie/repos/tuidom/.plans/style-refs/{1,2,3}.png` (open with Read).

The user asked for the example to be remade in the style, layout and patterns as well as colors, not
recolored. At the end it follows the guide's patterns, using the stage 5a parts (`accent_bar()`,
`LabelTone::Faint`/`Accent`, `FactLine`, `TextArea` with `max_rows` and `footer`, the new `Tabs`):
- Sections stay, under the new `Tabs` (decision 8) or as a sidebar list if the guide's app shell reads
  better; record which and why.
- A new section for opencode's main screen (decision 10): a short transcript with a user message marked by
  `accent_bar()`, an assistant reply, a `FactLine` under it, and the prompt as a growing `TextArea` with a
  `FactLine` footer.
- The command palette grouped with `MenuItem::heading` ("Sections", "Theme", "App"); shortcuts written as
  typed (`ctrl+p`).
- A fill-less footer of a few hints with the theme name muted at the left.
- Everything the example showed before still shows somewhere, unless the plan's decisions drop it.

## What a good answer looks like

Lint and workspace tests pass (`CLAUDE.md`), including any tests in the example. Never run the TUI or the
example; the user looks at it by eye. Findings record each place the guide didn't say what to do, and what
you chose, so the guide can be corrected.

## Steps

## Findings
