# Brief: remake the tracker example in the native style

Role: worker. Branch: `worktree-<name>` from `main`. Files it may touch:
`tuidom-components/examples/tracker.rs` and this brief. Nothing in `src/` or `docs/`: another worker is remaking
the other example at the same time, and both build on the same components. A component gap or bug is a
finding: message the lead (`main`) with it rather than working around it in the example.

## The symptom

Stage 5b of `plans/style.md`; read it (decisions 6 to 10), then `docs/look-and-feel.md`, which is the spec,
and the end of `briefs/done/style-4-guide.md` ("For stage 5: per example", the `tracker.rs` part). opencode's
screenshots: `/home/norpie/repos/tuidom/.plans/style-refs/{1,2,3}.png` (open with Read).

The user asked for the example to be remade in the style, layout and patterns as well as colors, not
recolored. At the end it follows the guide's patterns, using the stage 5a parts (`accent_bar()`,
`LabelTone::Faint`/`Accent`, `FactLine`, `TextArea` with `max_rows` and `footer`, the new `Tabs`):
- No `MenuBar` (decision 9): the grouped command palette replaces it, and the footer hints point to it.
- Projects as a sidebar on `--card` with the `Tree`; tasks on the base. Keep `Split` only if resizing is worth
  its divider; record which.
- The summary line as a `FactLine` (scope bright, counts muted). The keys modal becomes `KeyHelp`.
- The command palette grouped with `MenuItem::heading` ("Tasks", "Show", "App") instead of `separated()`.
- The new-task modal with a hint footer; the empty Details pane as the guide's empty state.
- Its tests keep passing, adjusted where they read the old layout; the behaviour they check stays.
- Everything the example showed before still shows somewhere, unless the plan's decisions drop it.

## What a good answer looks like

Lint and workspace tests pass (`CLAUDE.md`), including any tests in the example. Never run the TUI or the
example; the user looks at it by eye. Findings record each place the guide didn't say what to do, and what
you chose, so the guide can be corrected.

## Steps

Both steps touch only `tuidom-components/examples/tracker.rs`.

1. **Shell.** Drop the `MenuBar` (its File/Task/Help items are all in the palette) and the `Split`: the screen
   is a row of a fixed-width sidebar (28 columns, `--card`, padded `1 2`, a bold "Projects" heading over the
   `Tree`) and the main column on the base (padded `1 2 0 2`, `gap: 1 0`) holding the `Tabs` and a fill-less
   footer: the progress bar and `n/m done` at the left, three hints at the right (`n new`, `? keys`,
   `ctrl+p commands`). Styles written with `style!`. Check: the example builds; the status line test is
   rewritten for the new footer text and still checks that the fill follows the progress.
2. **Panes and overlays.** The summary line as a `FactLine` (scope in primary, counts muted); task rows
   `Done` muted and blocked in warning through `row_tone` (the word `(blocked)` stays); Details straight on
   the base: a bold `T-n` heading with the project muted beside it, the form, Save/Delete with their
   tooltips; with no task open, the guide's empty state (one muted line centered, a hint under it). The
   new-task modal ends in a row of hints (`tab next`, `esc cancel`) and the buttons at the right. The keys
   modal becomes `KeyHelp` in groups (Move, Tasks, App), carrying every key the old modal and footer named.
   The palette grouped with `MenuItem::heading` ("Tasks", "Show", "App"), shortcuts as typed. Check: lint,
   `cargo test -p tuidom-components --example tracker`, then the workspace tests.

Built by me: two code steps in one file, under the three that go to a coder.

## Findings

Both steps built together in one commit: the shell and the panes share the style helpers, and a commit with
only the shell would have mixed the old and new look. Read headlessly with a throwaway test printing
`Harness::screen()` at 120x30 (main, empty Details, open Details, new-task modal, keys, palette), removed
before the commit.

### What changed (`tuidom-components/examples/tracker.rs`)

- **Shell.** `MenuBar` gone; its File, Task and Help items were already palette commands. `Split` gone too:
  the sidebar is 28 columns fixed, on `--card`, padded `1 2`, a bold "Projects" over the `Tree`. The longest
  row, "Infrastructure" under its group, fits, so resizing bought a divider line and nothing else. The "drag
  the divider" key went with it.
- **Main column** on the base, padded `1 2 0 2`, `gap: 1 0`: the `Tabs` (Tasks, Details; kept, the guide's
  tabs section uses exactly this pair) and the footer.
- **Footer** (`StatusLine`, `padding: 0` since the column pads): the progress bar and `n/m done` muted at
  the left, `n new  ? keys  ctrl+p commands` at the right. The old `tab focus`, `enter open` and `q quit`
  hints are in `KeyHelp` now (the guide says two to four hints).
- **Summary** a `FactLine`: scope in primary, `n tasks` and `n done` muted.
- **Rows** through `row_tone`: `Done` muted, blocked in `--warning` (the `(blocked)` word stays). The
  selected row stays bright whatever its tone, by the component's design.
- **Details** straight on the base: a bold `T-n` with the project muted beside it, the form, Save and Delete
  with their tooltips, a blank row apart. No task open: "No task open" muted, centered, with the hint
  `enter on a task opens it here` under it.
- **New-task modal** ends in a row: hints `tab next  esc cancel` at the left, Cancel then Create at the right.
- **Keys** a `KeyHelp` in three groups, Move, Tasks, App, holding every key the old modal, the footer and
  the file's doc comment named.
- **Palette** grouped with `heading`: "Tasks" (New, Save, Delete task), "Show" (each scope), "App" (Keys,
  Quit); placeholder "Search commands" as opencode's. Shortcuts as typed.
- Styles written with `style!`. Tests: the status line test reads the new footer (it still checks the fill
  follows the progress); a new test checks the row tones. The other eight are unchanged.

### Where the guide didn't say, and what I chose

1. **Enter in a modal form.** The guide's modal sketch shows `enter save`, but neither `TextInput` nor
   `Modal` has a submit, so Enter in the title field does nothing. The tracker's hints say `tab next` and
   `esc cancel` instead of promising Enter. Either the sketch should drop `enter save` or the components
   need a submit (sent to the lead).
2. **A path inside a `FactLine`.** The scope reads `Engineering › Engine · 105 tasks · 30 done`; the `›` is
   part of the first fact, so it is drawn in primary, not faint as the guide asks of `›`. `Fact` has one tone
   for its whole text (sent to the lead).
3. **Footer left side.** The guide puts where the user is at the left; the scope already heads the tasks
   pane, so the left holds the progress, which is about the whole screen. The guide could say what goes
   there when the location is shown elsewhere.
4. **Button order** in a modal's action row: the guide says the actions go at the end but not in which order.
   Cancel then Create, so the primary is last and rightmost.
5. **Empty-state hint for a key that acts elsewhere.** The guide's `n new task` acts on the pane; here the
   key acts on the Tasks tab, hence `enter on a task opens it here`. Wording for the user's eye.
6. **Sidebar heading alignment.** The `Tree` keeps a column for the bar, so its rows' text starts one column
   right of the bold "Projects". Left as is; the guide doesn't say whether a heading should line up with the
   rows' text or their bar.
