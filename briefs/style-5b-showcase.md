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

Steps 1 and 2 were built together in one commit of the one file; step 3 is these findings.

## Findings

Checked headlessly only (never ran the example): screens of every section, the palette, the modal and key
help dumped at 120x36 through `Harness` from a throwaway test, then replaced by three kept tests in
`showcase.rs` (prompt sends on Enter and breaks a line on alt+enter, shrinking back to one row; sidebar and
palette switch sections; sidebar and the user's message on `--card` with the bar in `--primary`). The
lead approved `test = true` on the showcase's `[[example]]` in `tuidom-components/Cargo.toml` (`markdown`
is a default feature, so `required-features` stays and the workspace run builds it). Lint clean; workspace
tests 1798 passed, 0 failed, 14 ignored (1795 before, plus the three). `TextArea` `on_submit` goes to the
follow-up stage with form submit (lead).

Choices where the guide didn't say:

1. **Sidebar, not tabs.** Eight sections with the new Prompt one, over the guide's "five or six". A `List` on
   `--card`, width 26, bound straight to the section signal, so moving the highlight switches the section (no
   Enter). `Tabs` moved into Navigation as a demo of its own. The guide's shell puts its sidebar on the
   right (opencode's context sidebar); a navigation sidebar went on the left. The guide doesn't say which
   side either kind goes.
2. **Title in the sidebar.** The old bold title and muted subtitle sit at the sidebar's top; the page has no
   title of its own, since the sidebar's bar names the section.
3. **Footer** in the main column only (as opencode's), fill-less, `padding: 0`: theme name muted at the left,
   `tab focus`, `ctrl+p commands`, `? keys`, `q quit` at the right. `t theme` and the arrows were dropped from
   it; both are in key help and the palette.
4. **Sending from the prompt.** The guide's prompt sketch doesn't say how it sends, and `TextArea`'s Enter
   breaks a line. A wrapping box's `on_key_press` prevents the default on plain Enter and sends; Enter with
   any modifier still breaks a line (the engine inserts `\n` for Enter whatever the modifiers). A `TextArea`
   `on_submit` would make this one component (lead told).
5. **Prompt section** has a context column on `--card` beside the transcript (title, message and character
   counts), as opencode's session sidebar; the reply's status line is `Build · Echo · N words`, since nothing
   is timed. Replies echo the message.
6. **Narrow screens.** The sidebar takes 26 columns, so rows of groups overflowed at 120 columns. `groups()`
   now wraps (`flex_wrap: wrap`, `gap: 1 4`), and `Group` sets `flex_shrink: 0`: without it a wrapped row
   squeezed the `SegmentedControl` until it clipped to `Da`. The guide says nothing about wrapping. Possibly
   worth a look: the segmented control clips rather than holding its content width when shrunk.
7. **Data section** drops its three `Panel`s for bold `Group` headings on the base (the guide's "a screen of
   `--card` boxes"); Containers keeps `Panel` in the `Split`, which is where it is shown.
8. **Fact lists.** The Inputs summary and the Data footer were muted strings joined by `·`; both are
   `FactLine`s now (the name in primary in Inputs). The Text section shows all seven `LabelTone`s, a
   `FactLine` and the status bar laid out as the footer is.
9. **Modal and drawer** end in the guide's hint footer: `KeyHint`s at the left, the close button at the right.
   "Confirm dialog" button shortened to "Confirm" so the Details row fits at 120 columns.
10. **Palette** groups "Sections", "Theme", "App" (Open modal, List keys `?`, Quit `q`), placeholder "Search
   commands". At 36 rows the eight sections fill the first screen, so Theme and App are below the fold.
