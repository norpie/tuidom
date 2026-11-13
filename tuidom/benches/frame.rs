//! Frame-time benchmarks over headless scenarios.
//!
//! Each scenario builds a `HeadlessRuntime` at a fixed grid size with an
//! infinite opacity pulse running, so every `advance_time` + `render` iteration
//! measures the active-render loop — layout, style resolution, and paint —
//! without terminal I/O. A scrolling scenario also scrolls a line per frame.
//! Numbers are per frame; compare runs with `critcmp`.

use std::time::Duration;

use criterion::{Criterion, criterion_group, criterion_main};
use tuidom::animation::{AnimatableProperty, AnimationDirection, Easing, KeyframeAnimation};
use tuidom::headless::HeadlessRuntime;
use tuidom::style::{
    AlignItems, Border, BorderCharset, Color, Display, EdgeInsets, FlexDirection, FlexGap,
    FlexWrap, JustifyContent, Length, Overflow, Position, Style,
};
use tuidom::{Document, NodeId};

const WIDTH: u16 = 200;
const HEIGHT: u16 = 50;

/// The card count every scenario outside the `tree_size` group uses.
///
/// Held fixed so those scenarios stay comparable with every measurement taken
/// before the group existed.
const CARDS: usize = 24;

/// Nodes a scene has before any cards: root, container, header, title, pulse,
/// ten chips, grid. Each card adds three more.
const BASE_NODES: usize = 16;

/// Lines in the text scenarios: enough that nearly all of them are scrolled out of view.
const LOG_LINES: usize = 2000;

type ScenarioBuilder = fn() -> Scene;

/// A scenario's runtime, and the scroller it moves a line per frame, if it has one.
struct Scene {
    runtime: HeadlessRuntime,
    scroller: Option<NodeId>,
    down: bool,
}

impl Scene {
    fn still(runtime: HeadlessRuntime) -> Self {
        Scene {
            runtime,
            scroller: None,
            down: true,
        }
    }

    /// Advance to the next frame's state: a millisecond on, and a line further through the
    /// scroller, turning back at either end.
    fn step(&mut self) {
        self.runtime.advance_time(Duration::from_millis(1));
        let Some(scroller) = self.scroller else {
            return;
        };
        let doc = self.runtime.document().clone();
        let before = doc.scroll_offset(scroller).y;
        for _ in 0..2 {
            doc.scroll_by(scroller, 0, if self.down { 1 } else { -1 })
                .unwrap();
            if doc.scroll_offset(scroller).y != before {
                return;
            }
            self.down = !self.down;
        }
    }
}

/// A busy but ordinary scene: header with a pulsing chip row, then a wrapped
/// grid of bordered cards. The reference point every other scenario is
/// measured against.
fn baseline() -> Scene {
    Scene::still(build_scene(false))
}

/// The baseline scene under the demo's modal: a full-screen translucent
/// stacking context with a centered bordered dialog.
fn modal() -> Scene {
    Scene::still(build_scene(true))
}

/// The baseline scene with its whole background sweeping through colors, so
/// nearly every cell differs from the previous frame.
///
/// The other scenarios change only the few cells under the pulse, which leaves
/// the diff finding almost nothing and the flush encoding almost nothing. This
/// one drives the full-redraw path and the per-cell encoding that goes with it —
/// without it, a change that made flushing slower would not show up anywhere.
fn churn() -> Scene {
    Scene::still(build_scene_with(false, true, CARDS))
}

/// A log viewer standing still: a full screen of ASCII text over a few thousand lines, most of
/// them scrolled out of view, with only a pulsing status label changing.
///
/// The card scenes hold little text and few nodes, so the cost of writing glyphs and of
/// walking nodes that never paint barely shows in them.
fn log_still() -> Scene {
    Scene::still(build_log().0)
}

/// The log viewer scrolling a line per frame, so every text row is repainted and changes.
fn log_scroll() -> Scene {
    let (runtime, scroller) = build_log();
    Scene {
        runtime,
        scroller: Some(scroller),
        down: true,
    }
}

fn build_log() -> (HeadlessRuntime, NodeId) {
    let doc = Document::new().unwrap();

    let mut scroller_style = Style::new();
    scroller_style.width(Length::Percent(100.0));
    scroller_style.height(Length::Percent(100.0));
    scroller_style.flex_direction(FlexDirection::Column);
    scroller_style.overflow_y(Overflow::Scroll);
    scroller_style.background(Color::oklch(0.2, 0.03, 260.0));

    let scroller = doc.create_box().unwrap();
    doc.set_style(scroller, &scroller_style).unwrap();
    doc.append_child(doc.root(), scroller).unwrap();

    let words = "lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod tempor ";
    for line in 0..LOG_LINES {
        let text: String = format!("{line:05} {}", words.repeat(3))
            .chars()
            .take(usize::from(WIDTH) - 2)
            .collect();
        let mut line_style = Style::new();
        line_style.color(Color::oklch(0.85, 0.02, (line % 12) as f64 * 30.0));

        let node = doc.create_text(text).unwrap();
        doc.set_style(node, &line_style).unwrap();
        doc.append_child(scroller, node).unwrap();
    }

    let mut status_style = Style::new();
    status_style.position(Position::Absolute { x: 0, y: 0 });
    status_style.color(Color::white());
    status_style.background(Color::oklch(0.55, 0.18, 300.0));

    let status = doc.create_text(" status ").unwrap();
    doc.set_style(status, &status_style).unwrap();
    doc.append_child(doc.root(), status).unwrap();
    doc.animate(
        status,
        KeyframeAnimation::from_to(
            Duration::from_millis(900),
            [AnimatableProperty::Opacity(1.0)],
            [AnimatableProperty::Opacity(0.35)],
        )
        .easing(Easing::EaseInOut)
        .direction(AnimationDirection::Alternate)
        .infinite(),
    )
    .unwrap();

    (HeadlessRuntime::new(doc, WIDTH, HEIGHT), scroller)
}

fn build_scene(with_modal: bool) -> HeadlessRuntime {
    build_scene_with(with_modal, false, CARDS)
}

fn build_scene_with(with_modal: bool, with_churn: bool, cards: usize) -> HeadlessRuntime {
    let doc = Document::new().unwrap();

    let mut container_style = Style::new();
    container_style.width(Length::Percent(100.0));
    container_style.height(Length::Percent(100.0));
    container_style.flex_direction(FlexDirection::Column);
    container_style.padding(EdgeInsets::all(1));
    container_style.gap(FlexGap::new(1, 0));
    container_style.background(Color::oklch(0.2, 0.03, 260.0));

    let container = doc.create_box().unwrap();
    doc.set_style(container, &container_style).unwrap();
    doc.append_child(doc.root(), container).unwrap();

    if with_churn {
        // Linear over a wide lightness range at 1ms steps, so consecutive frames
        // land on different 8-bit channel values instead of rounding together.
        doc.animate(
            container,
            KeyframeAnimation::from_to(
                Duration::from_millis(255),
                [AnimatableProperty::Background(Color::oklch(
                    0.15, 0.03, 260.0,
                ))],
                [AnimatableProperty::Background(Color::oklch(
                    0.85, 0.03, 260.0,
                ))],
            )
            .direction(AnimationDirection::Alternate)
            .infinite(),
        )
        .unwrap();
    }

    let mut header_style = Style::new();
    header_style.flex_direction(FlexDirection::Row);
    header_style.align_items(AlignItems::Center);
    header_style.gap(FlexGap::new(0, 2));

    let header = doc.create_box().unwrap();
    doc.set_style(header, &header_style).unwrap();
    doc.append_child(container, header).unwrap();

    let mut title_style = Style::new();
    title_style.color(Color::white());
    title_style.background(Color::oklch(0.35, 0.12, 250.0));

    let title = doc.create_text(" frame bench ").unwrap();
    doc.set_style(title, &title_style).unwrap();
    doc.append_child(header, title).unwrap();

    // The infinite pulse that keeps the scenario an active-render scene: its
    // resolved style changes every advanced millisecond, like the demo's.
    let mut pulse_style = Style::new();
    pulse_style.color(Color::white());
    pulse_style.background(Color::oklch(0.55, 0.18, 300.0));

    let pulse = doc.create_text("  pulse  ").unwrap();
    doc.set_style(pulse, &pulse_style).unwrap();
    doc.append_child(header, pulse).unwrap();
    doc.animate(
        pulse,
        KeyframeAnimation::from_to(
            Duration::from_millis(900),
            [AnimatableProperty::Opacity(1.0)],
            [AnimatableProperty::Opacity(0.35)],
        )
        .easing(Easing::EaseInOut)
        .direction(AnimationDirection::Alternate)
        .infinite(),
    )
    .unwrap();

    for chip in 0..10 {
        let mut chip_style = Style::new();
        chip_style.color(Color::white());
        chip_style.background(Color::oklch(0.4, 0.1, chip as f64 * 36.0));

        let node = doc.create_text(" chip ").unwrap();
        doc.set_style(node, &chip_style).unwrap();
        doc.append_child(header, node).unwrap();
    }

    let mut grid_style = Style::new();
    grid_style.flex_grow(1.0);
    grid_style.flex_direction(FlexDirection::Row);
    grid_style.flex_wrap(FlexWrap::Wrap);
    grid_style.gap(FlexGap::new(1, 2));

    let grid = doc.create_box().unwrap();
    doc.set_style(grid, &grid_style).unwrap();
    doc.append_child(container, grid).unwrap();

    for card in 0..cards {
        let mut card_style = Style::new();
        card_style.flex_direction(FlexDirection::Column);
        card_style.padding(EdgeInsets::symmetric(0, 1));
        card_style.background(Color::oklch(0.28, 0.05, card as f64 * 15.0));
        card_style.border(Border::new(BorderCharset::rounded()));
        card_style.border_color(Color::oklch(0.7, 0.08, card as f64 * 15.0));

        let node = doc.create_box().unwrap();
        doc.set_style(node, &card_style).unwrap();
        doc.append_child(grid, node).unwrap();

        let mut label_style = Style::new();
        label_style.color(Color::oklch(0.92, 0.04, 260.0));

        let label = doc.create_text("card title").unwrap();
        doc.set_style(label, &label_style).unwrap();
        doc.append_child(node, label).unwrap();

        let mut body_style = Style::new();
        body_style.color(Color::oklch(0.7, 0.02, 260.0));

        let body = doc.create_text("some body text here").unwrap();
        doc.set_style(body, &body_style).unwrap();
        doc.append_child(node, body).unwrap();
    }

    if with_modal {
        let mut modal_layer_style = Style::new();
        modal_layer_style.stacking_context(true);
        modal_layer_style.z_index(10);
        modal_layer_style.display(Display::Flex);
        modal_layer_style.position(Position::Absolute { x: 0, y: 0 });
        modal_layer_style.width(Length::Percent(100.0));
        modal_layer_style.height(Length::Percent(100.0));
        modal_layer_style.background(Color::oklcha(0.15, 0.03, 260.0, 0.6));
        modal_layer_style.justify_content(JustifyContent::Center);
        modal_layer_style.align_items(AlignItems::Center);

        let modal_layer = doc.create_box().unwrap();
        doc.set_style(modal_layer, &modal_layer_style).unwrap();
        doc.append_child(container, modal_layer).unwrap();

        let mut dialog_style = Style::new();
        dialog_style.flex_direction(FlexDirection::Column);
        dialog_style.align_items(AlignItems::Center);
        dialog_style.gap(FlexGap::new(1, 0));
        dialog_style.padding(EdgeInsets::all(1));
        dialog_style.background(Color::oklch(0.28, 0.06, 280.0));
        dialog_style.border(Border::new(BorderCharset::rounded()));
        dialog_style.border_color(Color::oklch(0.8, 0.1, 280.0));

        let dialog = doc.create_box().unwrap();
        doc.set_style(dialog, &dialog_style).unwrap();
        doc.append_child(modal_layer, dialog).unwrap();

        let mut dialog_text_style = Style::new();
        dialog_text_style.color(Color::white());

        for line in [" a modal dialog ", "sitting on a translucent layer"] {
            let text = doc.create_text(line).unwrap();
            doc.set_style(text, &dialog_text_style).unwrap();
            doc.append_child(dialog, text).unwrap();
        }
    }

    HeadlessRuntime::new(doc, WIDTH, HEIGHT)
}

const SCENARIOS: [(&str, ScenarioBuilder); 5] = [
    ("baseline", baseline as ScenarioBuilder),
    ("modal", modal),
    ("churn", churn),
    ("log_still", log_still),
    ("log_scroll", log_scroll),
];

fn bench_frame(c: &mut Criterion) {
    let mut group = c.benchmark_group("frame");
    for (name, build) in SCENARIOS {
        let mut scene = build();
        scene.runtime.render().unwrap();
        group.bench_function(name, |b| {
            b.iter(|| {
                scene.step();
                scene.runtime.render().unwrap();
            });
        });
    }
    group.finish();
}

/// The same scenes through the full frame the terminal renderer runs: paint,
/// diff against the previous frame, and encode the changes as terminal output.
///
/// `frame/*` stops after painting, so the diff and flush stages are invisible to
/// it. Anything touching the cell representation shows up on both sides — a
/// paint win that costs more to encode is a wash, and only running both makes
/// that visible.
fn bench_flushed_frame(c: &mut Criterion) {
    let mut group = c.benchmark_group("flushed_frame");
    for (name, build) in SCENARIOS {
        let mut scene = build();
        // Two renders first: the second is the one with a previous frame to diff
        // against, which is the steady state every measured iteration is in.
        scene.runtime.render_flushed().unwrap();
        scene.runtime.render_flushed().unwrap();
        group.bench_function(name, |b| {
            b.iter(|| {
                scene.step();
                scene.runtime.render_flushed().unwrap();
            });
        });
    }
    group.finish();
}

/// The baseline scene at growing tree sizes, viewport and damage held fixed.
///
/// The card scenarios are 88 nodes, one point on the size curve, and size is the
/// variable that tells per-node costs from per-cell ones. Per-cell costs (grid
/// clear, diff, flush) scale with the 200×50 viewport and are constant across this
/// group; per-node costs (layout, style resolution, the paint-order walk) scale with
/// the tree.
/// Whatever grows here is per-node by construction.
///
/// Cards past the viewport still lay out and still resolve their styles, but are
/// culled before painting — so paint stays roughly flat while the walk does not.
/// That is not an artifact to correct for: a large tree against a small terminal
/// is the real workload, and it is exactly the case where the engine's cost stops
/// tracking what the user can see.
fn bench_tree_size(c: &mut Criterion) {
    let mut group = c.benchmark_group("tree_size");
    for cards in [CARDS, 200, 600] {
        let name = format!("{}n", BASE_NODES + cards * 3);
        let mut runtime = build_scene_with(false, false, cards);
        runtime.render_flushed().unwrap();
        runtime.render_flushed().unwrap();
        group.bench_function(name, |b| {
            b.iter(|| {
                runtime.advance_time(Duration::from_millis(1));
                runtime.render_flushed().unwrap();
            });
        });
    }
    group.finish();
}

criterion_group!(benches, bench_frame, bench_flushed_frame, bench_tree_size);
criterion_main!(benches);
