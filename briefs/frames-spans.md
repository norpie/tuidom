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

Written 18:42. Branch `worktree-agent-a339e6e1598ab06c6`. Each step ends with the lint from `CLAUDE.md` and the named
tests passing, and is one commit.

1. **Engine: span frames.** Files: `tuidom/src/node.rs`, `tuidom/src/document/mod.rs`,
   `tuidom/src/render/paint.rs`, `tuidom/src/headless.rs` (tests; or `tuidom/src/spans.rs` tests).
   - `NodeKind::Frames` gains `runs: Arc<[Vec<TextRun>]>`, one entry per frame, an empty `Vec` for a plain
     frame. `frames: Arc<[String]>` stays the joined text of each frame, so layout's `MeasureContext::Frames`
     and `frames_index` are untouched. `NodeData::frames` takes the runs too.
   - `NodeKindView::Frames` gains a documented `runs: Arc<[Vec<TextRun>]>` (same indexing as `frames`).
   - `Document::create_frames_spans(frames: impl IntoIterator<Item = impl IntoIterator<Item = Span>>,
     interval) -> Result<NodeId>` and `set_frames_spans(node, frames) -> Result<()>`, each frame joined with
     `spans::join`. `create_frames`/`set_frames` keep their signatures and share the code (plain frames =
     empty runs).
   - `set_frames` and `set_frames_spans`: identical text and runs is a no-op (no frame requested); same text
     with different runs replaces the runs and only requests a frame (no relayout, no schedule change); else
     the current full update. `set_frames_interval` with the interval it has is a no-op.
   - Paint: the Frames arm builds `paint_runs(node, runs[current], ..)` and passes them to `paint_text`, as
     the Text arm does.
   - Tests: a span frame paints each cell in its run's color and the next frame's colors after `advance_time`;
     `set_frames_spans` with identical frames leaves `inner.frame_requests` unchanged (and `set_frames` too);
     restyle-only `set_frames_spans` leaves layout not needing compute; string frames report empty runs per
     frame; `set_frames_interval` still repaces; `set_frames_spans` on a text node is `NodeNotFrames`.
   - Check: lint, `nix develop -c cargo test -p tuidom`.
2. **tuidom-ui: span frames builders.** Files: `tuidom-ui/src/view/mod.rs`, `tuidom-ui/src/view/tests.rs`,
   `tuidom-ui/src/lib.rs` (the `pub use view::{..}` line only; outside the brief's list but needed to export).
   - `FramesView { content: Source<FramesContent>, interval: Source<Duration>, style }`, with
     `enum FramesContent { Plain(Vec<String>), Spans(Vec<Vec<Span>>) }`.
   - Builders: `frames(list, interval)` unchanged; `span_frames(frames: impl IntoIterator<Item = impl
     IntoIterator<Item = Span>>, interval)`; `dyn_frames(f: Fn() -> Vec<String>, interval)`;
     `dyn_span_frames(f: Fn() -> Vec<Vec<Span>>, interval)`; `Frames::dyn_interval(f: Fn() -> Duration)`,
     replacing the interval with a reactive one. Docs say the frame list and interval follow their signals and
     the cycle keeps its phase.
   - Mount: create the node with no frames and a zero interval, then `bind` the content (`set_frames` /
     `set_frames_spans`) and the interval (`set_frames_interval`), logging failures like the text binding.
   - Tests (through `Harness`): a `span_frames` node paints its run colors and flips on `advance`; a
     `dyn_span_frames` whose signal changes shows the new frames on the same node (no remount: node id
     unchanged); `dyn_interval` changing makes the node flip at the new pace.
   - Check: lint, `nix develop -c cargo test -p tuidom-ui`.
3. **tuidom-components: `SnakeSpinner`.** Files: `tuidom-components/src/snake_spinner/mod.rs`,
   `tuidom-components/src/snake_spinner/tests.rs`, `tuidom-components/src/lib.rs`.
   - Props as in `f5ba984`. Reuse `pass_len`, `step_count`, `snake_at`. A pure `cycle(track_width, snake_len,
     right_pause, left_pause, color: &Color) -> Vec<Vec<Span>>`: one frame per step, `■` cells with the
     gradient (`color.darken(TAIL_DARKEN * (1 - t))`) and `⬝` track cells (`color.darken(TRACK_DARKEN)`);
     the pauses are the empty-track frame repeated.
   - View: `box { style: style.get(), { dyn_span_frames(move || cycle(..props..), step default)
     .dyn_interval(move || step.get()) } }` (the hole's closure must read no signal itself). No node refs,
     listeners, post-frame hooks or state.
   - Tests: the five from `f5ba984` (driven by `Harness::advance`), plus: changing `track_width` and `step`
     through signals after mount takes effect on the next frames; the spinner's box holds exactly one child, a
     frames node.
   - Check: lint, `nix develop -c cargo test -p tuidom-components`, then the workspace tests.
4. **Docs.** Files: `docs/animation.md` (frames section: span frames, the no-op rule), `docs/components.md`
   (`SnakeSpinner` beside `Spinner`), `docs/FEATURES.md`, `docs/GLOSSARY.md` (Frames Node: plain or span
   frames), `docs/reactive-ui.md` if it lists the frames builder. Check: none (docs only).

Who builds: steps 1-3 write code, so they go to a `coder`, resumed step by step; step 4 (docs) I write myself.

## Findings
- 18:50: step 1 sent to a coder. Docs for step 4 drafted in the worktree meanwhile (animation, components,
  FEATURES, GLOSSARY, reactive-ui), held uncommitted until the API they name lands.
- 19:05: step 1 landed as d3aa58f (engine: `create_frames_spans`, `set_frames_spans`, `NodeKindView::Frames::runs`,
  no-op on identical frames or interval; `cargo test -p tuidom` 937 passed). Step 2 landed as 7b26c1f (ui:
  `span_frames`, `dyn_frames`, `dyn_span_frames`, `Frames::dyn_interval`; mount creates an empty node and binds
  content and interval; `cargo test -p tuidom-ui` 286 passed). Note: `Harness::new(.., || span_frames(..))`
  can't take `.into()` there, it is ambiguous; returning the `Frames` works. Step 3 sent.
- 19:20: step 3 landed as 892ec4f. Deviation: the spinner is built with `boxed().child(dyn_span_frames(..)
  .dyn_interval(..))`, not a `view!` hole, because a hole mounts a marker node beside its content and the
  spinner's box should hold the frames node alone. All prop reads are inside the frames and interval closures,
  so a prop change sets new frames on the same node (tested: track_width and step changed after mount, same
  node id, new width and pace). Docs landed as ba6f98c (animation, components, FEATURES, GLOSSARY,
  reactive-ui; code.md needs no line). Lint clean; `cargo test --workspace` 1826 passed, 0 failed, 14 ignored.
- Open: the `view!` macro's `frames(..)` still takes plain frames only; span frames are reached through
  `span_frames`/`dyn_span_frames` in a hole or the builder API. Not asked for.
