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

Files: `tuidom-components/examples/showcase.rs` and this brief only.

1. **Shell, palette, footer, sections restyled.** Replace the header and `Tabs` strip with the app shell: a
   left sidebar of fixed width on `--card`, padded `1 2`, with the title in bold, the subtitle muted and the
   sections as a `List` bound to the section signal (the bar marks the current one); the page on the base,
   padded `1 2 0 2`; a fill-less `StatusBar` (`padding: 0`) at the page's foot with the theme name muted at
   the left and `tab focus`, `ctrl+p commands`, `? keys`, `q quit` at the right. Command palette grouped with
   `MenuItem::heading` ("Sections", "Theme", "App"), placeholder "Search commands"; key help and module docs
   with keys as typed (`ctrl+p`, `ctrl+a`). `Tabs` moves into Navigation as a demo of its own. Styles written
   with `style!` and palette variables, as the guide's sketches are. Per section: the muted summary lines that
   are lists of facts become `FactLine`s (Inputs, Data); the Text section shows every `LabelTone`
   (`Faint`, `Accent` included) and a `FactLine`; the Containers modal gets the guide's hint footer.
   Check: `cargo build -p tuidom-components --examples`, lint.
2. **Prompt section.** A new first section, "Prompt": a transcript (`Scrollable`, following its end) of a user
   message on `--card` marked with `accent_bar()` and an assistant reply indented three cells (muted
   `+ 1 thought`, the body wrapped, a `FactLine` under it), then the prompt as a `TextArea` with `rows: 1`,
   `max_rows: 6` and a `FactLine` footer. Plain Enter in the prompt sends (a listener on a wrapping box
   prevents the default newline), adding the message and a canned reply; Enter with a modifier still breaks
   a line. Beside it, a narrow context column on `--card` as opencode's sidebar (session title, message
   count). The transcript is kept in `showcase()` so leaving the section keeps it. Check: build, lint,
   workspace tests.
3. **Findings and wrap-up.** Record every place the guide didn't say, and what was chosen, under Findings.
   Check: lint and `cargo test --workspace` pass.

Builder: me. Two steps write code, both in one file whose look is the work, so per the rule (three or more
code steps go to a coder) they stay with me.

## Findings
