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
