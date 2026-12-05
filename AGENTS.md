# tuidom: working notes for agents

@~/.claude/workflow/RULES.md

tuidom is a DOM-based terminal UI library for Rust, built as a Cargo workspace of layers: the engine
(`tuidom`: node tree, layout, styling, events, focus, scrolling, animation, rendering, headless testing), a
reactive framework on it (`tuidom-ui`, with `view!` and `#[component]` from `tuidom-ui-macros`), and on that a
themed component library, a router and charts. `tuidom-macros` provides `style!`. Each layer uses only the
public API of the one below.

Read first, in this order: `STATUS.md` (where things stand), the active milestones' files in `plans/` (their
stages and log), and `docs/code.md` (where things are in the code; the code map). `README.md` is the design.
Briefs and the findings written into them are in `briefs/`: open ones there, finished ones in `briefs/done/`.
Older plans and roadmaps are in `.plans/` (gitignored); an open one moves into `plans/` when it is picked up.

Also read at the start of every session:

- **Glossary of terms**: @docs/GLOSSARY.md
- **Code style conventions**: @docs/STYLE.md

Read on demand, not auto-loaded:

- `docs/FEATURES.md` — what exists yet, as checkboxes. Consult it when the question is
  "is this built", not as background.
- `docs/README.md` — index of the guides, and the rule dividing them from the glossary.
- The guides themselves: `architecture`, `getting-started`, `layout`, `styling`, `colors`,
  `events`, `focus-and-selection`, `scrolling`, `virtualization`, `animation`,
  `rendering`, `testing`, and for the framework crates `reactive-ui`, `components`,
  `routing` and `charts`.

The glossary defines terms and links to the guide that explains each one. Follow the link
when you need the reasoning; the definition alone is usually enough to work from.

## Commands

| What | Command |
| --- | --- |
| Lint (before every commit) | `nix develop -c sh -c 'cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings'` |
| Tests | `nix develop -c cargo test --workspace` |
| Build | `nix develop -c cargo build --workspace` |
| Run (the user only; see Verification) | `nix develop -c cargo run -p <crate> --example <name>` |

The lint and tests are for changes to the crates (`tuidom*/`: sources, examples, benches, trybuild cases and
their `Cargo.toml`), the workspace `Cargo.toml`, `Cargo.lock`, `flake.nix` and `flake.lock`.

The tests pass with no failures; any failure is real. The 14 ignored are doc examples fenced as `ignore`, since
the style guide has no doc tests.

Builds go to each checkout's own `target/`; a worktree's first build is a full one.

## Project rules

Invariants that reading any single file will not teach:

- `Document` is `Arc<DocumentInner>`; every public method takes `&self`. Cloning is cheap
  and expected. Never wrap it in another `Arc`.
- Runtime state — scroll offsets, focus stack, selection, active node, pseudo styles,
  in-flight animations — lives on `DocumentInner` keyed by `NodeId`, **not** on `NodeData`.
  So node identity owns runtime state: rebuilding a subtree loses the user's scroll
  position, focus, and selection. Patch live nodes.
- Computed layout is not on the node either. It is published per frame as one
  `layout_snapshot` map, replaced under a single lock.
- **Never dispatch an event while holding a `nodes.get_mut` guard.** DashMap holds guards
  per key; a handler is downstream code that may touch that very node, and it deadlocks —
  not errors, deadlocks. Clone what the event needs inside the borrow, scope the borrow,
  dispatch after. `document/input.rs:apply_input_default_action_to` is the worked example.
- Default actions run **after** listeners. That is what makes `prevent_default` possible,
  and why observing engine-driven state needs its own event rather than inference.
- The render task never runs user code. Events it produces (post-frame, transition-end,
  animation-end, scroll re-clamps) go through the runtime queue so handlers run on the event
  task.
- The event task holds the frame gate per runtime event, and the render task from layout
  through paint, so no frame shows an event half applied. Anything that runs user code on the
  event task has to go through `process_gated` in `event_loop.rs`.
- `#![warn(missing_docs)]` is on. Public items need doc comments.
- Tests live in-crate next to the code; `tuidom/tests/` is empty on purpose. Tests may
  `unwrap`; `src/` may not.
- One `Terminal` per process, enforced. Headless is how you test.

### Snags

When hitting snags or blockers, discuss them with the user instead of working around them or taking
shortcuts. No silent workarounds or compromises on design; the user needs to know about issues early.

### Verification

- **Never run the TUI to verify your work.** Do not launch the demo, do not drive it in a pty, do not scrape its escape output.
- The test suite is the verification path. It exists for this reason — headless rendering, screen inspection, and simulated input all exist so behavior can be asserted without a terminal.
- `examples/demo.rs` is for humans. Keep it working and update it when a feature warrants a smoke surface, but it is not your feedback loop.
- If something cannot be verified through tests, say so and discuss it with the user instead of reaching for the demo.
