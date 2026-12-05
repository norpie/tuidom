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
