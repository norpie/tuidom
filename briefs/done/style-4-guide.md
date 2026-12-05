# Brief: the guide to the native style

Role: worker. Branch: `worktree-<name>` from `main`. Files it may touch: a new guide in `docs/` (name it,
e.g. `docs/look-and-feel.md`), `docs/README.md` (its index), `docs/components.md` (links to it, and the
status bar's default fill if you change it), `docs/GLOSSARY.md`, `docs/FEATURES.md`, `docs/code.md`;
`tuidom-components/src/status_bar/` only if you make it fill-less by default (see below). This brief. Not the
examples: stage 5 remakes them from this guide.

## The symptom

Stage 4 of `plans/style.md`. Read the plan first, then the three finished briefs in `briefs/done/` named
`style-1-palette.md`, `style-2-bar.md`, `style-3-text.md` (what the components now draw), and
`briefs/style-dataverse.md`. The reference screenshots of opencode are images you can open with Read:
`/home/norpie/repos/tuidom/.plans/style-refs/1.png` (welcome screen: big logo, centered prompt box with the
bar, hints under it), `2.png` (a session: transcript, prompt at the bottom, sidebar on its own fill, footer
hints), `3.png` (the command palette over a dimmed screen). They stay out of git.

At the end, a guide that tells someone building an app on `tuidom-ui` and `tuidom-components` how to make it
look like this. Follow `docs/README.md`'s rules for guides (task-ordered prose with code, link the glossary
rather than redefine). It covers:
- The palette's roles: three surface levels and when each is used, three text levels and what goes in each,
  the one accent and how sparingly to use it, status colors.
- Surfaces without borders: separating regions by fill and space, not lines; when a border is still right.
- The accent bar: focus and selection, and using it by hand on a box that isn't a component (opencode's user
  message in the transcript).
- Spacing: padding and gaps in cells, the cells-aren't-square rule, blank rows between groups.
- Layout patterns, each with a short `view!` sketch that compiles in your head against the current API
  (check the API; don't invent props): app shell (main column, sidebar on its own fill, footer of hints),
  the prompt box with a status line under it, a centered welcome screen, the command palette with groups and
  shortcuts, modals over the dimmed screen, a transcript of messages, toasts.
- Key hints and status lines: bright key and muted action, `·` separators in faint.
- What not to do: several accents, borders around everything, color as the only state signal, etc. Keep it
  concrete.
- Decide whether `StatusBar` should be fill-less by default (opencode's footer sits on the background);
  stage 3 says it's one `background` in the style prop for an app. Make it the default if the guide's app
  shell wants it, with its tests, and record why.
- The guide is the spec for stage 5, which remakes `tuidom-components/examples/showcase.rs` and `tracker.rs`
  in the style, layout and patterns included. Read both examples and note in Findings, per example, which
  patterns it would use and what the components lack for it (a gap is a finding, not something to build here).

## What a good answer looks like

The guide reads well top to bottom, its sketches use only API that exists, and the glossary and index link to
it. If you change `StatusBar`, lint and workspace tests pass (`CLAUDE.md`). Never run the TUI or the examples.

## Steps

1. **Fill-less `StatusBar`.** `tuidom-components/src/status_bar/{mod.rs,tests.rs}`: no `background` of its
   own, so it sits on whatever is behind it; doc comment says so. The fill test becomes "the bar has no
   fill: its cells show the background behind it". `tracker.rs`'s status line test counts the progress bar's
   `--success` cells rather than cells off the bar's fill (lead asked 12-05; default taken meanwhile). Check:
   lint and workspace tests.
2. **The guide**, `docs/look-and-feel.md`: palette roles, surfaces without borders, the accent bar (with a
   hand-built bar), spacing, layout patterns with `view!` sketches checked against the current props
   (app shell, prompt box, welcome, palette, modals, transcript, toasts), key hints and status lines, what
   not to do. Check: every component, prop and style key in a sketch found in the source.
3. **Links.** `docs/README.md` index, `docs/components.md` (link, status bar now fill-less),
   `docs/GLOSSARY.md` (entries that name the guide: Accent Bar, Palette, and any new term), `docs/FEATURES.md`
   (the guide, the fill-less bar), `docs/code.md` if it lists docs. Check: read through.
4. **Per-example findings** for stage 5 (showcase, tracker): patterns each would use, and what the
   components lack. Check: written below.

Builder: me. One step writes code and it is small; the rest is writing.

## Findings

### Step 1: fill-less `StatusBar` (e3d0e28)

- Asked the lead and got an OK (12-05): the guide's app shell puts the footer on the base, as both opencode and dataverse
  do, so the bar is fill-less by default and `background` in `style` gives it a fill. Doc comment and
  `components.md` say so.
- Tests: the fill test now checks the bar's cells show the background behind it; new test that a `background`
  in `style` fills the whole bar. `tracker.rs` status line test: its helper counted cells off the bar's fill,
  which with no fill would count the progress bar's `--muted` track too, so it counts `--success` cells instead.
  Nothing else in the example changed.
- Lint clean; workspace 1781 passed, 0 failed, 14 ignored.

### Step 2: the guide

- `docs/look-and-feel.md`: start from the default theme; colors by role (surfaces, text levels, one accent,
  status); surfaces without borders and when a line is still right; the accent bar, by hand; spacing; seven
  layout sketches (shell, prompt box, welcome, palette, modal, transcript, toasts); key hints and status
  lines; what not to do.
- Sketches checked against the source: component props (`StatusBar`, `KeyHint`, `Label`/`LabelTone`,
  `TextArea`, `TextInput`, `Modal`, `CommandPalette`/`MenuItem::heading`/`hint`, `Scrollable`, `Toast`,
  `Tone`, `Button`), `style!` sugar (`padding: 1 2`, `gap: 1 0`, `border: none`, `border: (expr)`,
  `text_wrap: wrap`, `scroll_follow_end: true`, `justify_content: flex_end`), `tuidom::style` as the macro
  import (as `mail.rs`), `tuidom_ui::spans`, `Span::new`/`SpanStyle::default().color`, `BorderCharset` being
  `Copy` with public fields, `Color::var(impl Into<String>)`. Not compiled (the docs run no doc tests).
- The prompt sketch strips the `TextArea`'s own frame with `style: { border: none, padding: 0 }`. That works
  because `style` is merged after the field's `bar_edge` (`text_input/mod.rs` `frame`), but it leans on how the
  field builds its frame; see the gaps below.

### Step 3: links

- `docs/README.md` index entry; `docs/components.md` intro and "Where to go next" link, `StatusBar` paragraph
  (no fill); `docs/GLOSSARY.md` new **Native Style** entry and the Components section header link, Accent Bar
  links the guide's by-hand section; `docs/FEATURES.md` the guide and the fill-less bar. `docs/code.md` lists
  only `docs/` as a directory, so it needs no change.

## For stage 5: per example

### Gaps in the components (findings, not built here)

1. **No public accent bar.** `theme::BAR` and `bar_edge` are `pub(crate)`. An app marking a box by hand (the
   user's message, the prompt box) builds `BorderCharset { left: '▎', ..BorderCharset::single() }` itself, as
   the guide shows. A public `accent_bar() -> Border` (or `Shape::bar`) would keep apps on the theme's glyph.
2. **The prompt box.** `TextArea` can't hold a status line inside its frame, can't turn its own focus bar
   off except by the `style` override above, and has a fixed `rows`; opencode's prompt grows with its text.
   A `footer: Children` slot (drawn inside the fill, under the text) and rows that grow to a `max_rows` would
   make it one component.
3. **No faint text tone.** `LabelTone` has `Default`, `Muted` and the statuses; separators need a styled
   `text`. A `LabelTone::Faint` would cover them.
4. **No status line helper.** A row of facts with faint `·` between them is built from spans by hand each
   time (the guide's `tinted`). Small, but both examples would use it.
5. **Tabs in the native style are undecided.** `Tabs` rings under `FocusMark::Bar`; opencode's only tabs are
   its session tabs at the top (a filled active tab). Neither the guide nor stage 3 settles how a tab strip
   looks; the showcase is built on one.
6. **No empty-state pattern.** The tracker's Details pane shows a muted line at the top-left; dataverse
   centers it. Not in the guide; a sentence would do if stage 5 wants it.

### `showcase.rs`

Now: a bold title and muted subtitle, a `Tabs` strip of seven sections over a padded page, `StatusBar` with six
hints and "dark theme" on the right, `KeyHelp`, `CommandPalette` (sections, then separated theme/modal/quit).

Patterns it would use:
- App shell: the sections as a sidebar on `--card` (a `List` with the bar, or the `Tabs` kept, see gap 5),
  the section's page on the base padded `1 2`, a fill-less footer of three or four hints (`tab`, `ctrl+p`,
  `?`, `q`) with the theme name muted at the left.
- Command palette with headings: "Sections" (`Go to …`), "Theme", "App"; shortcuts as typed (`ctrl+p` not
  `ctrl-p`; the current hint says `ctrl-p`).
- Each section's groups a blank row apart under bold headings (it has `Group` already); controls not
  wrapped in borders.
- Modals and the confirm dialog as now (they draw natively); the Containers section is where a modal with a
  hint footer shows.
- Toasts as now, one per tone.
- A new section or the Text section could show the prompt box and a short transcript, since no example has
  them (gap 2 makes the prompt hand-built).

Lacks: gaps 1 to 5.

### `tracker.rs`

Now: a `MenuBar` at the top; a `Split` of a "Projects" `Panel` with a `Tree` and a `Tabs` of Tasks (a muted
summary label and a `Table` in a `ContextMenu`) and Details (a `Panel` with the form and Save/Delete); a
`StatusLine` (`StatusBar` with five hints, a `ProgressBar` and "n/m done"); a hand-made keys `Modal` of
`Label`s; a new-task `Modal`; `ConfirmDialog`; `CommandPalette` with separators; toasts.

Patterns it would use:
- App shell: projects as a fixed-width sidebar on `--card` with the `Tree` (no `Split`, so no divider line,
  unless resizing is kept on purpose), tasks on the base, a fill-less footer of hints with the progress
  status line at the right.
- The summary line `Engineering · 640 tasks, 210 done` as a status line: the scope in primary, faint `·`,
  counts muted.
- Command palette with headings ("Tasks", "Show", "App") in place of `separated()`.
- `KeyHelp` behind `?` in place of the hand-made modal of `Label`s.
- Details: the form in a `Panel` or straight on the base with bold group headings; a hint footer
  (`enter save`, `esc back`) in the new-task modal.
- Table rows' status by word as well as tone (it has `(blocked)`; `Done` rows could mute by `row_tone`).
- The `MenuBar` has no counterpart in opencode or dataverse; stage 5 decides whether the palette replaces it.

Lacks: gaps 1, 3, 4, 6; gap 5 if it keeps its Tasks/Details tabs.
