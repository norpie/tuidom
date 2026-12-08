# Code map

Where things are in the repository. Keep it current when a module moves or a crate is added.

```
tuidom/src/
  document/     public API surface — one `impl Document` block per file, split by concern
  event/        event types, key codes, dispatch metadata
  style/        Style, StyleValue, ResolvedStyle, color, border, scrollbar
  layout/       taffy bridge, measurement, rounding, scroll anchoring
  render/       grid, paint, diff, terminal backend
  animation/    driver, keyframes, interpolable values
  virtualize/   window math, measurement cache, Virtualizer
  inner.rs      DocumentInner — all runtime state, keyed by NodeId
  headless.rs   headless runtime + simulated input (the verification path)
  paint_order.rs, geometry.rs, performance.rs, panic.rs, lock.rs, error.rs, id.rs
tuidom/
  examples/demo.rs    human-facing smoke test
  benches/frame.rs    criterion frame benchmark
  tests/              empty on purpose — tests live in-crate
tuidom-macros/  proc macros usable against the engine alone — today, `style!`
  src/style/          property table, value sugar, expansion
  tests/ui/           trybuild compile-fail cases for the macro's own diagnostics
tuidom-ui/      reactive layer on the engine — signal runtime + view layer
  src/runtime/        arena, Signal/Derived/effect, push-pull flush (a derived's readers rerun only when its value changes), scopes; DOM-free
  src/view/           View/mount, reactive bindings, dynamic blocks, Children; binds the runtime to the DOM;
                      virtual_keys.rs follows a keyed virtual list's items through insertions
  src/app/            App and AppSession: owns the document, wires off-task writes to the event task
  src/testing/        Harness, behind the `testing` feature
tuidom-ui-macros/  `view!` and `#[component]`
tuidom-components/ themed component library on tuidom-ui
  src/theme/          palette, shape, install_theme, ThemeScope
  src/<component>/    one module per component, its tests beside it
  examples/           showcase.rs (each component alone) and tracker.rs (an app built from them)
tuidom-router/  layout chains on tuidom-ui's public API alone; examples/mail.rs is a routed app
tuidom-charts/  charts drawn into canvas buffers, on the engine alone
  src/                scale, dots, fill, axes, plot, bars, sparkline: the draw functions
  src/components/     chart components on tuidom-components, behind the default `components` feature
  examples/           dashboard.rs, charts over live data
docs/           guides, glossary, features, style, this map
plans/          milestones (PLAN.md) and their stage files, tracked
briefs/         briefs handed to agents; finished ones in briefs/done/
STATUS.md       where the work stands
.plans/         older plans and roadmaps (gitignored), the archive
```
