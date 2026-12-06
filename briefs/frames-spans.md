# Brief: frames nodes with styled frames, and a snake spinner built on them

Role: worker. Branch: `worktree-frames-spans` from `main`. Files it may touch: `tuidom/src/` (node kind,
document API, paint, headless views of frames), `tuidom-ui/src/view/` (the frames builder),
`tuidom-components/src/snake_spinner/` (new), `tuidom-components/src/lib.rs`, `docs/animation.md`,
`docs/components.md`, `docs/FEATURES.md`, `docs/GLOSSARY.md` if a term changes, `docs/code.md`.

## The symptom

The user wants dataverse's snake spinner (`/home/norpie/repos/dataverse/main/dataverse-tui/src/widgets/spinner.rs`,
read-only) as a parametric component in tuidom-components: track width, snake length, step time, pause at
each end, color. It is a bar of `■` sliding over a `⬝` track with a color gradient from a dim tail to a
`--primary` head, so each cell needs its own color.

A frames node has one style for the whole frame, so it can't draw that. A first port (branch
`worktree-agent-a29c285239a29cdc9`, commit `f5ba984`, not landed, to be dropped) worked around it with a
hidden frames node as a clock and an `on_post_frame` listener copying `current_frame` into a signal that
drove a `dyn_spans` text. The user rejected that: it lags a frame, costs two frames per step, and fixes the
timing props at mount.

## The evidence

- `NodeKind::Frames` holds `frames: Arc<[String]>`, `interval`, `started` (`tuidom/src/node.rs:259`); the
  frame shown is a function of elapsed time (`frames_index`).
- Paint already draws a frame with `paint_text(.., content, (0, 0), &[], ..)`, the same call text nodes use
  with their runs (`tuidom/src/render/paint.rs:312`). Text nodes hold `content: Arc<str>, runs: Arc<[TextRun]>`
  set through `Document::set_text_spans` (`tuidom/src/document/mod.rs:258`, `spans::join`).
- `tuidom-ui/src/view/mod.rs:474` has the `frames(..)` builder.

## What a good answer looks like

The decided design (user approved, 12-06):

1. **Engine.** A frame holds content plus runs, like a text node. Add `Document::create_frames_spans` and
   `set_frames_spans` taking an iterator of frames, each an iterator of `Span`. Plain-string frames are frames
   with no runs; the existing API keeps working. Paint passes the current frame's runs; `NodeKindView::Frames`
   exposes them. Measurement on the largest frame and self-pacing stay as they are. Setting identical frames
   is a no-op, as `set_text_spans` is.
2. **tuidom-ui.** A way to give a frames element span frames, bound reactively like other attributes, so a
   changed frame list calls `set_frames_spans` and a changed interval calls `set_frames_interval`.
3. **`SnakeSpinner`.** Props as in `f5ba984` (track_width 8, snake_len 6, step 60ms, right_pause 1,
   left_pause 20, color `--primary`, style). The component computes the whole cycle as span frames, one per
   step, pauses as repeated frames, and mounts one frames node. No hidden nodes, listeners or signals for
   timing. Changing any prop after mount takes effect. The `snake_at` math and the tests in `f5ba984`
   (`tuidom-components/src/snake_spinner/`) can be reused.

Checks: engine tests for span frames (paint colors per cell, identical set is a no-op, interval and string
frames unaffected); the snake spinner tests driven by `Harness::advance`, plus one that changes a prop after
mount. Lint and the workspace tests from `CLAUDE.md` pass. Docs: frames section of `docs/animation.md`,
`SnakeSpinner` beside `Spinner` in `docs/components.md`, `docs/FEATURES.md`.

## Steps

## Findings
